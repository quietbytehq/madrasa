//! The bounds on the allocator really hold (ADR 0012).
//!
//! They must be set before any other thread exists, and the usual test harness starts
//! threads before a test runs. So this test is a program of its own: run plainly, it starts
//! itself three more times, each a fresh process that does one thing first in `main`, then
//! takes and frees a block the size of a password check twice, and then makes many threads
//! allocate at once:
//!
//! - **capped**: calls `madrasa_runtime::memory::bound()` first, as the servers do. At most
//!   2 arenas, and the second large block is again taken from the system (so it goes back
//!   when freed).
//! - **uncapped**: does not. The same threads get an arena each, far more than 2, and the
//!   second large block is taken from an arena, where it stays after it is freed: this is
//!   what shows that the first results are the bounds' doing and not the test's.
//! - **environment**: started with `MALLOC_ARENA_MAX=4` and `MALLOC_MMAP_THRESHOLD_` at
//!   1 MB; `bound()` must leave both alone.

use madrasa_runtime::memory::{
    arenas, bound, held_outside_arenas, Bound, Setting, ARENAS, LARGE_BLOCK,
};
use std::process::Command;
use std::sync::{Arc, Barrier};

const PROBE: &str = "MADRASA_ARENA_PROBE";
const THREADS: usize = 16;
/// What Argon2 takes for one password check (crates/core/src/password.rs).
const PASSWORD_CHECK: usize = 19 * 1024 * 1024;

/// Take and free a block the size of a password check, then take another: how many bytes
/// of the second came straight from the system, outside the arenas.
fn second_large_block_outside_arenas() -> usize {
    let first = vec![1u8; PASSWORD_CHECK];
    assert_eq!(std::hint::black_box(&first)[PASSWORD_CHECK - 1], 1);
    drop(first);
    let before = held_outside_arenas().unwrap_or(0);
    let second = vec![1u8; PASSWORD_CHECK];
    assert_eq!(std::hint::black_box(&second)[PASSWORD_CHECK - 1], 1);
    let outside = held_outside_arenas().unwrap_or(0).saturating_sub(before);
    drop(second);
    outside
}

/// Many threads that all hold memory at the same moment: each needs an arena to take it from.
fn allocate_on_many_threads() {
    let together = Arc::new(Barrier::new(THREADS));
    let handles: Vec<_> = (0..THREADS)
        .map(|i| {
            let together = together.clone();
            std::thread::spawn(move || {
                let mut held: Vec<Vec<u8>> = Vec::new();
                for n in 0..64 {
                    held.push(vec![i as u8; 512 + n * 64]);
                }
                together.wait();
                held.iter().map(|v| v[0] as usize).sum::<usize>()
            })
        })
        .collect();
    for h in handles {
        h.join().expect("thread");
    }
}

/// One of the three fresh processes: says what `bound` did, how many arenas there are and
/// how much of the second large block came from outside them.
fn probe(kind: &str) {
    let did = if kind == "uncapped" {
        None
    } else {
        Some(bound())
    };
    let outside = second_large_block_outside_arenas();
    allocate_on_many_threads();
    println!(
        "{}|{}|{outside}",
        did.map(|d| format!("{d:?}")).unwrap_or_default(),
        arenas().map(|n| n.to_string()).unwrap_or_default()
    );
}

/// What a probe found.
struct Found {
    /// What `bound` said it did (its debug text; empty when it was not called).
    did: String,
    arenas: usize,
    /// Bytes of the second large block that came straight from the system.
    outside: usize,
}

/// Run this program again as a probe, with these settings in its environment and no others.
fn run_probe(kind: &str, environment: &[(&str, &str)]) -> Found {
    let mut cmd = Command::new(std::env::current_exe().expect("own path"));
    cmd.env(PROBE, kind)
        .env_remove("MALLOC_ARENA_MAX")
        .env_remove("MALLOC_MMAP_THRESHOLD_")
        .env_remove("MALLOC_TRIM_THRESHOLD_")
        .env_remove("GLIBC_TUNABLES");
    for (name, value) in environment {
        cmd.env(name, value);
    }
    let out = cmd.output().expect("start the probe");
    assert!(out.status.success(), "probe {kind} failed: {out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    let mut parts = text.lines().last().unwrap_or_default().split('|');
    let mut next = || parts.next().expect("probe output");
    Found {
        did: next().to_string(),
        arenas: next().parse().expect("an arena count from the probe"),
        outside: next().parse().expect("a byte count from the probe"),
    }
}

fn main() {
    if let Ok(kind) = std::env::var(PROBE) {
        probe(&kind);
        return;
    }
    if arenas().is_none() {
        assert_eq!(bound().arenas, Setting::NotNeeded);
        assert_eq!(bound().large_blocks, Setting::NotNeeded);
        println!("arenas: nothing to bound in this system's allocator, nothing to check ... ok");
        return;
    }

    let capped = run_probe("capped", &[]);
    let as_the_servers = Bound {
        arenas: Setting::Set(ARENAS),
        large_blocks: Setting::Set(LARGE_BLOCK),
    };
    assert_eq!(capped.did, format!("{as_the_servers:?}"));
    assert!(
        (1..=ARENAS).contains(&capped.arenas),
        "{THREADS} threads allocating at once made {} arenas with the cap at {ARENAS}",
        capped.arenas
    );
    assert!(
        capped.outside >= PASSWORD_CHECK,
        "the second block of a password check's size was taken from an arena \
         ({} bytes from the system): it would stay there after it is freed",
        capped.outside
    );

    let uncapped = run_probe("uncapped", &[]);
    assert!(
        uncapped.arenas > ARENAS,
        "without the cap the same threads made only {} arenas: this test shows nothing",
        uncapped.arenas
    );
    assert_eq!(
        uncapped.outside, 0,
        "without the setting the second large block still came from the system: \
         this test shows nothing"
    );

    let chosen = run_probe(
        "environment",
        &[
            ("MALLOC_ARENA_MAX", "4"),
            ("MALLOC_MMAP_THRESHOLD_", "1048576"),
        ],
    );
    let left_alone = Bound {
        arenas: Setting::FromEnvironment("4".into()),
        large_blocks: Setting::FromEnvironment("1048576".into()),
    };
    assert_eq!(chosen.did, format!("{left_alone:?}"));
    assert!(
        chosen.arenas > ARENAS && chosen.arenas <= 4,
        "MALLOC_ARENA_MAX=4 was not left alone: {} arenas",
        chosen.arenas
    );
    assert!(chosen.outside >= PASSWORD_CHECK);

    println!(
        "arenas: capped {}, uncapped {}, MALLOC_ARENA_MAX=4 {}; second large block from the \
         system: bounded {} MB, unbounded {} MB ... ok",
        capped.arenas,
        uncapped.arenas,
        chosen.arenas,
        capped.outside / (1024 * 1024),
        uncapped.outside / (1024 * 1024),
    );
}
