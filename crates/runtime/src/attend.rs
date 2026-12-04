//! The server's doors stay attended while one request does long work (ADR 0013).
//!
//! **The fault.** Madrasa's servers run on a few threads that share all the work. Exactly
//! one of them at a time waits at the doors: for new connections, for requests on open
//! ones, for answers from the database. When something arrives, that thread goes and does
//! the work itself, and nobody takes its place at the doors unless there is more work to
//! share out. If the work is long (building the "Export everything" workbook, compressing
//! a backup, typesetting a hundred vouchers), the other threads sleep on, and for that long
//! the server accepts no connection and answers nobody, with all but one of its threads
//! idle. Measured on a busy test server: one new connection in a hundred waited over a
//! second; a client PC gives a connection three seconds before it says the school server
//! cannot be reached.
//!
//! **The fix.** [`keep_attended`] starts a small thread outside the runtime that taps it on
//! the shoulder every [`EVERY`]: a sleeping thread wakes, finds nothing to do, and takes the
//! empty place at the doors on its way back to sleep. A long piece of work then holds up
//! its own request and nothing else.
//!
//! This is a guard for all long work at once, known and not yet known. It does not make a
//! piece of work shorter, and it does not help when every thread is busy with long work at
//! the same moment.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::mpsc::{self, error::TrySendError};

/// How often the runtime is tapped: the longest the doors can stand unattended.
pub const EVERY: Duration = Duration::from_millis(20);

/// Keeps the tapping going; it stops when this is dropped or the runtime ends.
#[derive(Debug)]
pub struct Attended {
    stop: Arc<AtomicBool>,
}

impl Drop for Attended {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Start keeping this runtime's doors attended. Call it once, inside the runtime, and keep
/// what it returns for as long as the server runs.
///
/// On a runtime with a single thread there is nobody to take the place at the doors, and
/// nothing is started.
pub fn keep_attended() -> Attended {
    let stop = Arc::new(AtomicBool::new(false));
    let handle = Handle::current();
    if matches!(handle.runtime_flavor(), RuntimeFlavor::MultiThread) {
        // A message from outside the runtime is work nobody inside is holding: the
        // runtime wakes a sleeping thread for it. The thread that takes it has nothing else
        // to do and goes back to waiting, at the doors if nobody is there.
        let (tap, mut taps) = mpsc::channel::<()>(1);
        handle.spawn(async move { while taps.recv().await.is_some() {} });
        let stopped = stop.clone();
        let started = std::thread::Builder::new()
            .name("madrasa-attend".into())
            .spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    std::thread::sleep(EVERY);
                    // Full: the last tap has not been taken yet, which is as good. Closed:
                    // the runtime is gone.
                    if let Err(TrySendError::Closed(())) = tap.try_send(()) {
                        break;
                    }
                }
            });
        if started.is_err() {
            // No thread to be had: the server runs as it did before, said once.
            eprintln!("madrasa: could not start the thread that keeps the server's doors attended");
        }
    }
    Attended { stop }
}
