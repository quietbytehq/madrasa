//! One request doing long work must not hold up every other (ADR 0013).
//!
//! A tiny server on a runtime of four threads: every connection is answered "ok"; a
//! connection that says "work" first keeps its thread busy for a while, the way building a
//! large workbook or compressing a backup does. While that work goes on, a second
//! connection is made and its answer timed.

use madrasa_runtime::keep_attended;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const WORK: Duration = Duration::from_millis(1200);

/// Start the server (attended or not); returns its address and the runtime that runs it.
fn server(attended: bool) -> (SocketAddr, tokio::runtime::Runtime) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let addr = runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            // Kept for as long as the server runs.
            let _attended = attended.then(keep_attended);
            loop {
                let Ok((mut conn, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut said = [0u8; 4];
                    let n = conn.read(&mut said).await.unwrap_or(0);
                    if &said[..n] == b"work" {
                        // Long work in the middle of a request: the thread is taken.
                        std::thread::sleep(WORK);
                    }
                    let _ = conn.write_all(b"ok").await;
                });
            }
        });
        addr
    });
    (addr, runtime)
}

/// Say something to the server and wait for its "ok": how long that took.
fn ask(addr: SocketAddr, what: &[u8]) -> Duration {
    let started = Instant::now();
    let mut conn = std::net::TcpStream::connect(addr).unwrap();
    conn.write_all(what).unwrap();
    let mut answer = [0u8; 2];
    conn.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"ok");
    started.elapsed()
}

/// How long a quick request waits when it arrives while another is in its long work.
/// The worst of a few rounds: the fault needs the long work to land on the thread that was
/// at the doors, which is the usual case and not every case.
fn quick_request_during_long_work(attended: bool) -> Duration {
    let (addr, runtime) = server(attended);
    let mut worst = Duration::ZERO;
    for _ in 0..3 {
        // Everything idle first, so one thread is at the doors and the others asleep.
        std::thread::sleep(Duration::from_millis(150));
        let working = std::thread::spawn(move || ask(addr, b"work"));
        std::thread::sleep(Duration::from_millis(200));
        worst = worst.max(ask(addr, b"quik"));
        working.join().unwrap();
    }
    runtime.shutdown_background();
    worst
}

#[test]
fn a_quick_request_is_answered_while_another_does_long_work() {
    let waited = quick_request_during_long_work(true);
    println!("with the guard, a quick request waited {waited:?}");
    assert!(
        waited < Duration::from_millis(500),
        "a quick request waited {waited:?} behind another request's long work"
    );
}

/// The fault itself, without the guard: the reason the guard exists. The quick request
/// waits for the other one's work to end although three of four threads are idle. If this
/// test fails, the runtime (tokio) has changed and may no longer need `keep_attended`:
/// read ADR 0013 before removing either.
#[cfg(target_os = "linux")]
#[test]
fn without_the_guard_one_long_request_holds_up_every_other() {
    let waited = quick_request_during_long_work(false);
    println!("without the guard, a quick request waited {waited:?}");
    assert!(
        waited > Duration::from_millis(600),
        "a quick request waited only {waited:?} with nobody keeping the doors: tokio may no longer need keep_attended"
    );
}

#[test]
fn nothing_is_started_on_a_runtime_of_one_thread_and_dropping_stops_it() {
    let single = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    single.block_on(async {
        let attended = keep_attended();
        drop(attended);
    });
    let many = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    many.block_on(async {
        let attended = keep_attended();
        tokio::time::sleep(Duration::from_millis(60)).await;
        drop(attended);
    });
    // The runtime ends with the tapping thread still around for a moment: it must notice
    // and go, not hold anything up (this test would hang otherwise).
    drop(many);
}
