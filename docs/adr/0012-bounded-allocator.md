# ADR 0012: The servers bound the C allocator: two arenas, large blocks handed back

- Status: accepted
- Date: 2026-12-04

## Context

Left running, the school server's memory rose. The eight-hour run of 26 November was cut
short with memory still climbing (PROGRESS.md), and a look inside the process showed where
it was: 247 of 290 MB in twelve of the C library's per-thread memory pools ("arenas"), 3 MB
in the main heap. The 24-hour run on a real machine in December settled what it was:

| 24 hours of the long-run test | Memory of the school server |
| --- | --- |
| as built | +22 MB an hour, still rising at the end |
| the same build started with `MALLOC_ARENA_MAX=2` | +4.7 MB an hour, flat between 152 and 184 MB |

So it is not a leak. On Linux, glibc's allocator gives each thread that allocates its own
arena, up to eight per CPU core. A server whose threads take turns at the work fills each
arena a little differently, and memory freed in one is not reused from another: the process
grows for as long as the arenas have room to spread.

**A second thing, found while measuring the first.** With the arenas capped, half-hour runs
of the same server still sat anywhere between 145 and 250 MB, moving in steps of 19 MB: one
run stayed at 245 MB throughout, another at 163 MB for twenty minutes and then climbed to
240. The steps are password checks. Argon2 takes one block of 19 MB for each (a backup's key
takes 64 MB). glibc takes a block that large straight from the system and hands it back
when it is freed, but only the first time: it then raises its own threshold to that size,
takes the next such blocks from an arena, and keeps them there once freed, as many as were
ever in use at the same moment and wherever in the arena they happened to land. That is the
"between 152 and 184 MB" of the 24-hour run too. It is bounded (by how many people sign in
at the same moment), but it is tens of MB held for nothing, and it makes the memory of a
short run say nothing: the same server measured +4.8 and +133.7 MB an hour in two half
hours side by side.

## Decision

`madrasa-server`, the desktop app (the school server runs inside it) and `madrasa-nexus`
call `madrasa_runtime::memory::bound()` as the first thing in `main`, before any other
thread exists. On Linux with glibc it sets two things; elsewhere it does nothing. Each
program writes one line to its log saying what was done.

1. **At most two arenas** (`mallopt(M_ARENA_MAX, 2)`).
2. **A block of 4 MB or more is taken from the system and handed back as soon as it is
   freed** (`mallopt(M_MMAP_THRESHOLD, 4 MB)`; setting it also stops glibc from raising the
   threshold by itself). 4 MB is far below a password check's 19 MB and far above what an
   ordinary request allocates in one piece, so ordinary work is served from the arenas as
   before.

When `MALLOC_ARENA_MAX` or `MALLOC_MMAP_THRESHOLD_` (glibc's own names) is set in the
environment, the C library has already read it and `bound()` leaves that setting alone:
whoever runs the server can still choose.

**Why this and not another allocator** (mimalloc or jemalloc as the program's allocator):

| | Bound glibc's allocator | Another allocator |
| --- | --- | --- |
| Measured for 24 hours | the cap on arenas: yes, this exact setting. The large blocks: no, half-hour runs only | no: it would be a guess until it had its own run |
| Added to what Madrasa ships | two calls into a library that is already there | a C library compiled into every build, on every platform |
| Windows | nothing changes (its allocator has no such arenas; no growth has been seen or measured there) | the whole desktop app's allocator is replaced there too, unmeasured |
| What it costs | threads share two arenas, so heavy allocation by many threads at once waits more; a large block is asked of the system each time | its own behaviour to learn; jemalloc does not build for Windows with MSVC |
| Undone by | an environment variable | a rebuild |

Two arenas, not one or four: two is what was measured.

## Consequences

Everything below was measured on one machine of four cores, the development build of the
school server under the long-run test without restarts, PostgreSQL outside the test.

- **The cap on arenas**, two half-hour runs side by side, one with the cap and one started
  with `MALLOC_ARENA_MAX=32` (the default for four cores):

  | | With the cap | Without |
  | --- | --- | --- |
  | Memory, median after warm-up | 199 MB | 272 MB |
  | Requests served in the half hour | 21,165 | 21,629 |
  | Allocator heaps in the process (ten-minute runs) | 3 | 17 |

- **Large blocks handed back**, half-hour runs, the arenas capped in all of them:

  | | Memory, median after warm-up | Lowest to highest sample after warm-up | Trend after warm-up |
  | --- | --- | --- | --- |
  | Before, run 1 | 246 MB | 208 to 265 MB | +4.8 MB an hour |
  | Before, run 2 | 183 MB | 143 to 241 MB | +133.7 MB an hour |
  | After, run 1 (set through the environment) | 167 MB | 161 to 204 MB | +7.9 MB an hour |
  | After, run 2 (set through the environment) | 163 MB | 161 to 208 MB | +6.3 MB an hour |
  | After, run 3 (the build that sets it itself) | 190 MB | 183 to 227 MB | +3.5 MB an hour |

  After the change each run rests at one level; the samples above it caught one or two
  password checks in progress, 19 MB each, gone again a sample or two later. The level
  itself differed between runs (run 3 rested about 25 MB above the other two; it was the
  one started while the machine was busy compiling). Where that level comes from was not
  looked into; it did not move during a run.
- **Speed: no difference that can be measured**, for either setting. The release build on a
  small demo school, sixteen clients at once reading the screens' data for thirty seconds,
  three rounds each, the two settings taking turns.
  The cap on arenas: with it 2,611, 2,605 and 2,353 requests a second (median answer 5.7 to
  6.4 ms, 95th percentile 10.3 to 11.5 ms); without it 2,689, 2,310 and 2,446 (5.6 to
  6.5 ms; 10.1 to 11.9 ms).
  Large blocks handed back, the arenas capped in both: with it 2,349, 2,681 and 2,635
  requests a second, without it 2,662, 2,602 and 2,680; and four clients signing in over
  and over for fifteen seconds, which is the work that asks for the large block: with it
  151, 161 and 146 sign-ins a second (median 22.9 to 25.5 ms), without it 149, 165 and 167
  (23.0 to 25.8 ms). The rounds differ more among themselves than the settings do.
  Not measured: the load test's school of 5,040 students.
- **What a half-hour run can show.** Not the slow rise of the 24-hour run: 22 MB an hour is
  9 MB in the 24 minutes that are judged, and a healthy server's own settling is of that
  size (+6 to +8 MB an hour above). What it shows is whether the two settings are in force
  (the number of heaps; the level) and a gross leak.
- Guarded three ways. A test starts fresh processes
  (`crates/runtime/tests/arenas.rs`): sixteen threads allocating at once make 2 arenas with
  the bound, 17 without, 4 with `MALLOC_ARENA_MAX=4` in the environment; and of two blocks
  of a password check's size taken one after the other, the second comes from the system
  again with the bound and from an arena without it. In CI the long-run test counts the
  server's allocator heaps from outside and fails above 8, which is what tells that the cap
  is in force in the real server; and a half-hour run (job *Memory*) fails if memory rises
  by more than 40 MB an hour after its warm-up, five times what a healthy run showed here.
  On CI's machines the first eight runs of that job measured -5.3, +1.3, +4.5, +7.9, +9.2,
  +16.8, +22.8 and +24.5 MB an hour, with 2 heaps (1 in one run): more scatter than here. In the one
  run looked at closely, 19 of 30 samples caught one or two password checks in progress
  (19 MB each), against one in five to two in five here; most likely the unoptimised
  build's checks take longer on those machines.
  The trend is the median of the slopes between all pairs of samples, so that a sample that
  caught a password check or a backup in progress does not move it.
- Not measured: Windows; the hub under load; a 24-hour run of the build that sets the
  bounds itself (the 24 hours were run with `MALLOC_ARENA_MAX=2` in the environment, which
  does the same as the first setting by another door, and without the second).
