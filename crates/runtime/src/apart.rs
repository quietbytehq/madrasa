//! Long work goes on a thread of its own, at low priority (ADR 0014).
//!
//! **The fault.** A server's few threads share all the work (see [`crate::attend`]). A piece
//! of work that computes for seconds without a pause (building the "Export everything"
//! workbook, compressing a backup) keeps the thread it runs on for that long. One such
//! piece holds up nobody since ADR 0013; as many of them as the server has threads hold up
//! everybody: no request is answered, signing in included, until one of them ends. In a
//! 24-hour long-run test that is what five requests ran into, for two minutes.
//!
//! **The fix.** [`apart`] gives such work a thread of its own, outside the ones that answer
//! requests, and lowers that thread's priority: when the computer is short of processor
//! time, the people at the screens go first.

use std::future::Future;
use tokio::runtime::Handle;

/// The work was lost: its thread could not be started, or it panicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lost;

impl std::fmt::Display for Lost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the background work was lost")
    }
}

impl std::error::Error for Lost {}

/// Run the work that `start` begins to its end on a new low-priority thread named `name`,
/// and hand back what it made. Call it inside the runtime; the work may use everything of
/// the runtime (the database, timers, spawning). It is begun and done on that one thread,
/// so only what `start` carries over has to be `Send`.
///
/// Dropping the returned future abandons the work: it stops at its next `.await`.
pub async fn apart<S, F, T>(name: &str, start: S) -> Result<T, Lost>
where
    S: FnOnce() -> F + Send + 'static,
    F: Future<Output = T>,
    T: Send + 'static,
{
    let runtime = Handle::current();
    let (mut done, result) = tokio::sync::oneshot::channel::<T>();
    std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            lower_this_thread();
            let made = runtime.block_on(async {
                let work = start();
                tokio::pin!(work);
                tokio::select! {
                    biased;
                    _ = done.closed() => None,
                    made = &mut work => Some(made),
                }
            });
            if let Some(made) = made {
                let _ = done.send(made);
            }
        })
        .map_err(|_| Lost)?;
    result.await.map_err(|_| Lost)
}

/// How far a background thread steps back on Linux (0 is normal, 19 the lowest): with every
/// processor busy it gets about a tenth of the time a request's thread gets, and all the
/// time there is when they are idle.
pub const NICE: i32 = 10;

/// Lower the priority of the thread this is called on, for good. Says whether it did.
///
/// Only for threads made for one piece of work: a thread cannot raise itself again.
pub fn lower_this_thread() -> bool {
    imp::lower()
}

/// The priority of the thread this is called on, in the system's own numbers (Linux: its
/// nice value; Windows: its thread priority, 0 normal and -1 below normal). `None` where
/// this module does nothing.
pub fn priority_of_this_thread() -> Option<i32> {
    imp::current()
}

#[cfg(target_os = "linux")]
mod imp {
    /// On Linux a nice value belongs to a thread, not to the whole process (unlike what
    /// POSIX says), which is what is wanted here. The thread is named by its own id so that
    /// this stays true whatever "0" comes to mean.
    fn tid() -> libc::id_t {
        // SAFETY: `gettid` takes no arguments and cannot fail.
        (unsafe { libc::syscall(libc::SYS_gettid) }) as libc::id_t
    }

    pub fn lower() -> bool {
        // SAFETY: plain system call on this thread's own id.
        unsafe { libc::setpriority(libc::PRIO_PROCESS as _, tid(), super::NICE) == 0 }
    }

    pub fn current() -> Option<i32> {
        // SAFETY: plain system call on this thread's own id. (-1 is also a valid answer;
        // a thread of this program is never at -1, it cannot raise itself.)
        Some(unsafe { libc::getpriority(libc::PRIO_PROCESS as _, tid()) })
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
    const THREAD_PRIORITY_ERROR_RETURN: i32 = 0x7fff_ffff;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(thread: *mut c_void, priority: i32) -> i32;
        fn GetThreadPriority(thread: *mut c_void) -> i32;
    }

    pub fn lower() -> bool {
        // SAFETY: `GetCurrentThread` returns a pseudo-handle for this thread that needs no
        // closing; `SetThreadPriority` only reads it.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) != 0 }
    }

    pub fn current() -> Option<i32> {
        // SAFETY: as above.
        let p = unsafe { GetThreadPriority(GetCurrentThread()) };
        (p != THREAD_PRIORITY_ERROR_RETURN).then_some(p)
    }
}

/// Elsewhere (macOS: a nice value there belongs to the whole process, and lowering it
/// would slow the requests too) the work still gets its own thread, at normal priority.
#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn lower() -> bool {
        false
    }

    pub fn current() -> Option<i32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn the_work_runs_on_its_own_named_thread_and_its_answer_comes_back() {
        let here = std::thread::current().id();
        let (name, there, answer) = apart("madrasa-test-apart", move || async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let t = std::thread::current();
            (t.name().map(str::to_owned), t.id(), 6 * 7)
        })
        .await
        .unwrap();
        assert_eq!(name.as_deref(), Some("madrasa-test-apart"));
        assert_ne!(there, here);
        assert_eq!(answer, 42);
    }

    /// The point of it all: with the server's only thread free, a quick request is answered
    /// at once although the long work computes without a pause.
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn long_work_apart_holds_up_nobody_even_on_a_server_with_one_thread() {
        let long = tokio::spawn(apart("madrasa-test-long", || async {
            // Computes without ever reaching an `.await`, like a workbook being zipped.
            std::thread::sleep(Duration::from_millis(600));
        }));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let asked = std::time::Instant::now();
        tokio::spawn(async {}).await.unwrap();
        let waited = asked.elapsed();
        assert!(
            waited < Duration::from_millis(200),
            "a quick task waited {waited:?} behind work that should be on its own thread"
        );
        long.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn abandoned_work_stops_at_its_next_pause() {
        let (reached, mut seen) = tokio::sync::mpsc::unbounded_channel::<u32>();
        let work = apart("madrasa-test-abandoned", move || async move {
            let mut step = 0;
            loop {
                let _ = reached.send(step);
                step += 1;
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        // Dropped after 60 ms: the caller went away.
        let _ = tokio::time::timeout(Duration::from_millis(60), work).await;
        // The sender is dropped with the work; the channel then ends.
        let mut last = 0;
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(step) = seen.recv().await {
                last = step;
            }
        })
        .await;
        assert!(ended.is_ok(), "the abandoned work never stopped");
        assert!(last < 100, "it ran on for {last} steps");
    }

    #[tokio::test]
    async fn work_that_panics_is_reported_lost() {
        let lost = apart("madrasa-test-panic", || async {
            if std::thread::current().name().is_some() {
                panic!("on purpose, in a test");
            }
        })
        .await;
        assert_eq!(lost, Err(Lost));
    }

    #[cfg(any(target_os = "linux", windows))]
    #[tokio::test]
    async fn the_thread_is_lowered_and_the_one_that_asked_is_not() {
        let before = priority_of_this_thread().unwrap();
        let there = apart("madrasa-test-priority", || async {
            priority_of_this_thread()
        })
        .await
        .unwrap()
        .unwrap();
        #[cfg(target_os = "linux")]
        assert_eq!(
            there,
            NICE.max(before),
            "nice value of the background thread"
        );
        #[cfg(windows)]
        assert_eq!(there, -1, "thread priority of the background thread");
        assert_eq!(priority_of_this_thread().unwrap(), before);
        assert_ne!(there, 0);
    }
}
