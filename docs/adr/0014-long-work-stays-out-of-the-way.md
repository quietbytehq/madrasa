# ADR 0014: Long work stays out of the way of the people at the screens

- Status: accepted
- Date: 2026-12-25

## Context

The second 24-hour long-run test (v0.6.1 with ADR 0012 and 0013, a real machine) passed on
memory (+3.6 MB an hour, flat), open files and data. Five requests were not answered within
the test's two minutes ("operation was aborted"): two `POST /auth/login`, a
`POST /auth/logout`, `GET /fees/defaulters` and `GET /attendance/sheet`, all between 18:09
and 18:11 UTC. The server's log shows slow statements in exactly those minutes, the test
restore of a backup among them (the foreign-key lookup, `DROP DATABASE`), and smaller bursts
of slow statements every hour at 18 minutes past.

ADR 0013 ended with "it does not help when every thread is busy with long work at the same
moment. Moving the long work itself off those threads is the further step; it was not taken
here." This is that moment. What was found, with the build that was tested:

1. **Every "Export everything" that a person left was carried out to its end for nobody.**
   A request is carried out whether or not its client is still there (ADR 0011), and the
   whole-school workbook was no exception. The long-run test's visitors ask for it and
   close the window 5 to 155 ms later, many times a minute; in a half-hour run here the
   audit log recorded 632 completed exports. Each one held a database connection of the
   eight the requests have, for its whole length, and built its workbook on a thread that
   answers requests. The work grows with the school: after a day of the test an export
   takes many seconds, they overlap, and at some point every such thread is building a
   workbook and every connection is taken.
2. **A backup compressed its file, and a password was checked, on those same threads**, a
   sign-in holding a connection while it computed (a third of a second, on purpose).
3. **The check of a backup took its connections from the requests' pool** and ran flat
   out, at the same time as whatever else was going on.
4. Reproduced (development build, four processors, a database the size the test's has
   after a day: 310,000 audit rows, 135 MB; six visitors, exports asked for and left, one
   backup with its check, two minutes): 37 of 68 sign-ins took over 2 s, the slowest
   29 s; signing out up to 21 s; the fee defaulters' list up to 30 s; `/health`, which
   asks the database nothing, up to 20 s; 77 slow statements in the server's log, the
   slowest 19 s. A backup and its check alone, on a small school, did not reproduce it
   (sign-ins stayed under half a second): the check was the last straw in the log, not the
   cause by itself.
5. **Nothing in Madrasa runs on an hourly timer** (the timers are: backup, once a minute
   to see if one is due; late fees, daily; the Nexus link, five minutes; and the long-run
   test's own backup and export every quarter of an hour). What does come round, found in
   PostgreSQL's connection log during a run: the pool closed a connection after thirty
   minutes of life, and since all eight are opened in the server's first seconds, **all
   eight were replaced within the same half minute, every thirty minutes from the
   server's start** (measured: started 15:22:16, eight new connections 15:52:17 to
   15:52:55, eight again 16:22:17 to 16:22:55). Each new connection prepares every
   statement afresh. On a server started at 18 minutes past, that falls at :18 and :48.
6. The foreign-key lookup named in the log (the order in which tables are restored) asked
   three views of `information_schema`: 408 ms here, four times per backup and check.

## Decision

1. **Background work has database connections of its own** (`madrasa_api::background`,
   three of them, opened when first needed and given back after a minute of rest).
   Backups, their checks, "Export everything" and every timer (the nightly backup, late
   fees, the Nexus link) take theirs from there (`AppState::for_background`). The eight
   connections of the request pool are for requests only.
2. **One long job at a time** (`Background::turn`): a backup, the check of a backup and an
   "Export everything" never work at the same moment. The next waits for its turn, in the
   order of asking. The person who pressed "Back up now" or "Export everything" waits a
   little longer when another is running; nobody else waits at all.
3. **The check of a backup is the least urgent of them.** One check at a time. Between
   the pieces of its work (every megabyte restored, and each of its stages) it gives the
   turn to a backup or an export that is waiting, and it rests for as long as the piece
   took, two seconds at most: half of the time, at most, is the check's. A check caught in
   the middle by a backup or an export stops where it is until that job is over. A backup
   that a newer one overtook before its check's turn came is not restored for nothing: it
   is recorded as `skipped` with the reason, and the newest is the one checked.
4. **Its session in the temporary database asks for less**: `synchronous_commit = off`
   (nothing there needs to survive a power cut) and no parallel workers. The lookup of
   point 6 reads `pg_constraint` instead (1.4 ms, the same 250 pairs).
5. **Long jobs compute on a thread of their own, at low priority**
   (`madrasa_runtime::apart`): `madrasa-backup`, `madrasa-check`, `madrasa-export`. On
   Linux the thread is niced by 10, on Windows it runs below normal; elsewhere it is only
   a thread apart. The threads that answer requests do none of this work.
6. **"Export everything" stops when the person who asked has gone**
   (`ABANDONED_WHEN_LEFT`). It changes nothing in the school's records, so there is
   nothing to leave half done; its line in the audit log is written when the workbook was
   delivered to someone. Every other request is carried out to its end as before.
7. **A password is checked on a thread of its own with no database connection held**, as
   many at one time as the computer has processors (each takes a processor and 19 MB).
8. **Pooled connections are replaced one at a time** (`madrasa_db::retire_one_at_a_time`):
   still after thirty minutes of life, but at most one every two minutes, when it comes
   back from a request.

## What "low priority" means here, and what was left out on purpose

- PostgreSQL has no priority for a session. Lowering the operating-system priority of the
  database's process for the check was considered and not done: the server may be on
  another computer or in a container (its process number means nothing here), and a
  low-priority process that holds a lock everybody needs makes things worse, not better.
  The check is slowed where Madrasa is in charge: it feeds the restore in pieces and rests
  between them, so the database, the disk and the processor are free for at least half
  of the time, and all of the time that a backup or an export wants.
- Disk priority (`ionice`) only counts with some disk schedulers and not at all for the
  writes PostgreSQL does on the check's behalf. The rest between pieces is the throttle.
- The check takes about twice as long as before (it rests as long as it works). Nobody
  waits for it: "Back up now" answers when the file is written, and the nightly backup
  runs when the school is closed.

## Consequences

- The same two minutes as in point 4 of the context, same machine, same database, with
  this change: 923 sign-ins, the slowest 0.87 s (median 0.54 s with six people signing in
  at once, 0.35 s alone); signing out at most 58 ms; the defaulters' list at most 31 ms;
  `/health` at most 35 ms; no slow statement in the log; 230 exports asked for and left,
  none carried out; the backup written in 28 s (63 s before) and verified 56 s after it
  was asked for (before: not within the two minutes).
- `crates/api/tests/signin_during_check.rs` holds it: a server with two request threads, a
  backup being checked, exports asked for and left, one export waited for, and people
  signing in one after the other. It fails if any sign-in takes over 2 s. With this
  change: 61 sign-ins, the slowest 0.56 s. On the code before it, the same test: the
  slowest 8.9 s, four of seven over 2 s.
- `crates/api/tests/background.rs` holds the rest: a backup and its check run to "verified"
  while every request connection is taken; requests are answered while every background
  connection is taken; a backup and an export wait for their turn; a check does nothing
  while another job has the turn; an overtaken backup is `skipped`; an export that was
  left stops and writes no audit line. `crates/db/tests/pool_lifetime.rs` holds decision 8.
- The server may hold eleven database connections instead of eight, and one more for the
  temporary database while a check runs. PostgreSQL's default allows 100.
- A school on its own PostgreSQL where another program loads the same database is outside
  all of this: Madrasa orders only its own work.
- **Not proven:**
  - That the five requests of 18:09 to 18:11 were this and nothing else. It is the fault
    that was reproduced, at many times that size, and it is gone; the next 24-hour run on
    the same machine says whether anything is left. The long-run test now also reports
    how many answers took over 2 s, signing in and out among them, and the slowest.
  - **"Every hour at :18."** What was found comes every *half* hour (:18 and :48 for a
    server started at :18). If the bursts are really hourly and only at :18, their cause
    is not in this record. Nothing in Madrasa is hourly; on the computer itself the usual
    hourly timer is `cron.hourly`, which Debian and Ubuntu run at 17 minutes past
    (`/etc/crontab`), and `systemctl list-timers` shows the rest. That computer could not
    be looked at from here.
  - Windows: the low priority is set there by the same test that checks it on Linux, in
    CI; the whole scenario has been measured on Linux only.
