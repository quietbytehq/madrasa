//! Keeps the memory of Madrasa's long-running servers bounded (ADR 0012).
//!
//! **The fault.** On Linux the C library's allocator (glibc malloc) gives every thread that
//! allocates its own pool, an *arena*, up to eight per CPU core. A server whose worker
//! threads take turns at the work fills each of those pools a little differently, and
//! memory freed in one pool is not reused from another. Nothing is leaked, yet the process
//! grows for as long as the pools still have room to spread: 22 MB an hour over a 24-hour
//! run of the school server (long-run test, December 2026).
//!
//! **The fix.** [`bound`] caps the number of arenas at [`ARENAS`] as the first thing the
//! program does. The same 24-hour run with that cap: +4.7 MB an hour, flat between 152 and
//! 184 MB.
//!
//! **Large blocks.** That run still moved between 152 and 184 MB, and half-hour runs of the
//! capped server sat anywhere between 145 and 250 MB, in steps of 19 MB. The steps are
//! password checks: Argon2 takes a 19 MB block for each (a backup's key takes 64 MB). The
//! allocator takes a block that large straight from the system and hands it back when it is
//! freed, but only the first time: after that it "learns" the size, takes the next ones
//! from an arena instead and keeps them there, as many as were ever in use at once and
//! wherever they happened to land. So [`bound`] also fixes the size from which a block is
//! taken from the system and handed back the moment it is freed, at [`LARGE_BLOCK`]. With
//! it the same half-hour runs each rest at one level (ADR 0012).
//!
//! **Why this and not another allocator** (mimalloc, jemalloc):
//! - it is the setting that was measured for 24 hours; another allocator would be a guess
//!   until it had its own run;
//! - it adds no code to what Madrasa ships: one call into the C library that is already
//!   there, where another allocator is a C library compiled into every build;
//! - it changes nothing on Windows, where the system allocator has no such pools and no
//!   growth has been seen or measured; another allocator would replace the allocator of the
//!   whole desktop app there too, unmeasured.
//!
//! What it costs: threads share two pools, so under heavy allocation by many threads at once
//! they wait for each other more. A school's server is not that: with sixteen clients at
//! once the release build answered as many requests a second, as fast, with the cap as
//! without (ADR 0012 has the numbers).
//!
//! An operator can still choose: when `MALLOC_ARENA_MAX` or `MALLOC_MMAP_THRESHOLD_` (the
//! C library's own names) is set in the environment, the C library has already read it and
//! [`bound`] leaves that setting alone.

/// How many arenas the allocator may use: the value the 24-hour run was made with.
pub const ARENAS: usize = 2;

/// A block of at least this many bytes is taken from the system and handed back as soon as
/// it is freed. Far below a password check's 19 MB, far above what an ordinary request
/// allocates in one piece, so ordinary work is served from the arenas as before.
pub const LARGE_BLOCK: usize = 4 * 1024 * 1024;

/// What [`bound`] did, for one line in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    /// The cap on arenas ([`ARENAS`]).
    pub arenas: Setting,
    /// The size from which a block is handed back to the system when freed ([`LARGE_BLOCK`]).
    pub large_blocks: Setting,
}

/// What became of one of the allocator's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    /// Set to this value.
    Set(usize),
    /// Set in the environment by whoever started the program, to this; left as it is.
    FromEnvironment(String),
    /// Refused by the C library (it never is; said rather than hidden).
    Refused,
    /// Not Linux with glibc: this allocator has no such setting and no such growth.
    NotNeeded,
}

impl std::fmt::Display for Bound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.arenas == Setting::NotNeeded && self.large_blocks == Setting::NotNeeded {
            return f.write_str("nothing to bound in this system's allocator");
        }
        match &self.arenas {
            Setting::Set(n) => write!(f, "allocator arenas capped at {n}")?,
            Setting::FromEnvironment(v) => write!(
                f,
                "allocator arenas left to MALLOC_ARENA_MAX={v} from the environment"
            )?,
            Setting::Refused => f.write_str("the C library refused the cap on allocator arenas")?,
            Setting::NotNeeded => f.write_str("no allocator arenas to cap")?,
        }
        f.write_str("; ")?;
        match &self.large_blocks {
            Setting::Set(bytes) => write!(
                f,
                "blocks of {} MB or more go back to the system when freed",
                bytes / (1024 * 1024)
            ),
            Setting::FromEnvironment(v) => write!(
                f,
                "large blocks left to MALLOC_MMAP_THRESHOLD_={v} from the environment"
            ),
            Setting::Refused => {
                f.write_str("the C library refused the size for handing large blocks back")
            }
            Setting::NotNeeded => f.write_str("no setting for large blocks"),
        }
    }
}

/// Cap the allocator's arenas and fix the size of a large block. **Call it first in `main`,
/// before any thread is started** (so before a tokio runtime is built): a thread that has
/// already allocated keeps the arena it was given, and arenas that exist are never taken
/// away.
pub fn bound() -> Bound {
    imp::bound()
}

/// How many arenas the allocator has made so far; `None` where there are none to count.
pub fn arenas() -> Option<usize> {
    imp::arenas()
}

/// How many bytes the program holds right now in blocks taken straight from the system,
/// outside the arenas; `None` where the allocator does not say.
pub fn held_outside_arenas() -> Option<usize> {
    imp::held_outside_arenas()
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod imp {
    use super::{Bound, Setting, ARENAS, LARGE_BLOCK};

    pub fn bound() -> Bound {
        Bound {
            arenas: set("MALLOC_ARENA_MAX", libc::M_ARENA_MAX, ARENAS),
            // Setting this size also stops the allocator from raising it by itself, which
            // is the "learning" that kept the password checks' blocks (see the top).
            large_blocks: set(
                "MALLOC_MMAP_THRESHOLD_",
                libc::M_MMAP_THRESHOLD,
                LARGE_BLOCK,
            ),
        }
    }

    /// One setting: left alone when the environment names it, else set to `value`.
    fn set(variable: &str, option: libc::c_int, value: usize) -> Setting {
        if let Some(v) = std::env::var_os(variable) {
            if !v.is_empty() {
                return Setting::FromEnvironment(v.to_string_lossy().into_owned());
            }
        }
        // SAFETY: mallopt only sets a number inside the allocator; it is called before any
        // other thread exists, as its documentation asks of the caller.
        let accepted = unsafe { libc::mallopt(option, value as libc::c_int) };
        if accepted == 1 {
            Setting::Set(value)
        } else {
            Setting::Refused
        }
    }

    /// From the same report: `<total type="mmap" count="…" size="…"/>`.
    pub fn held_outside_arenas() -> Option<usize> {
        let report = report()?;
        let line = report.split("<total type=\"mmap\"").nth(1)?;
        let size = line.split("size=\"").nth(1)?;
        size.split('"').next()?.parse().ok()
    }

    /// Counted from the allocator's own report: one `<heap nr="…">` each.
    pub fn arenas() -> Option<usize> {
        Some(report()?.matches("<heap nr=").count())
    }

    /// The allocator's own report of what it holds (`malloc_info`, a short XML text).
    fn report() -> Option<String> {
        let mut text: *mut libc::c_char = std::ptr::null_mut();
        let mut len: libc::size_t = 0;
        // SAFETY: open_memstream gives a stream that writes into memory it allocates;
        // after fclose, `text` points at `len` bytes that are ours to read and free.
        unsafe {
            let stream = libc::open_memstream(&mut text, &mut len);
            if stream.is_null() {
                return None;
            }
            let reported = libc::malloc_info(0, stream);
            libc::fclose(stream);
            if text.is_null() {
                return None;
            }
            let report = std::slice::from_raw_parts(text as *const u8, len).to_vec();
            libc::free(text as *mut libc::c_void);
            if reported != 0 {
                return None;
            }
            Some(String::from_utf8_lossy(&report).into_owned())
        }
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
mod imp {
    use super::Bound;

    use super::Setting;

    pub fn bound() -> Bound {
        Bound {
            arenas: Setting::NotNeeded,
            large_blocks: Setting::NotNeeded,
        }
    }

    pub fn arenas() -> Option<usize> {
        None
    }

    pub fn held_outside_arenas() -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_it_did_in_plain_words() {
        let set = Bound {
            arenas: Setting::Set(ARENAS),
            large_blocks: Setting::Set(LARGE_BLOCK),
        };
        assert_eq!(
            set.to_string(),
            "allocator arenas capped at 2; blocks of 4 MB or more go back to the system when freed"
        );
        let chosen = Bound {
            arenas: Setting::FromEnvironment("8".into()),
            large_blocks: Setting::FromEnvironment("1048576".into()),
        };
        assert_eq!(
            chosen.to_string(),
            "allocator arenas left to MALLOC_ARENA_MAX=8 from the environment; \
             large blocks left to MALLOC_MMAP_THRESHOLD_=1048576 from the environment"
        );
        let nothing = Bound {
            arenas: Setting::NotNeeded,
            large_blocks: Setting::NotNeeded,
        };
        assert_eq!(
            nothing.to_string(),
            "nothing to bound in this system's allocator"
        );
    }
}
