# ADR 0016: A backup is checked in temporary tables, not in a database of its own

- Status: accepted
- Date: 2027-01-01
- Changes: ADR 0010 (how the test restore is done; what it proves is the same but for one
  point, said below), ADR 0014 point 4 (what the check's connection asks for)

## Context

The third 24-hour long-run test (v0.6.2, the owner's machine) had no failed request, the
first time. But people waited: 1,180 answers took over 2 s while every machine was up, 186
of them signing in or out, the slowest 29.6 s (`GET /fees/vouchers`). The routes most often
slow were `/auth/login`, `/fees/vouchers`, `/attendance/sheet`, `/students` and
`/dashboard`: the ordinary screens, not the long jobs.

ADR 0014 had moved the long jobs (a backup, its check, "Export everything") off the
threads and the database connections that answer requests, one at a time and at low
priority. That is why nothing failed. It could not help with what the long jobs and the
requests still share: **the disk, through PostgreSQL**.

### What was measured

On the development machine (4 processors, a disk on which a sync costs next to nothing) a
release build on a school aged by 720,000 steps of the long-run test (271,000 audit lines,
80,000 sessions, a database of 169 MB) shows nothing: 24 minutes, 20,950 requests, only the
exports themselves over 2 s.

With the database's disk writes limited (40 MB/s and 120 writes a second, a blkio limit on
the PostgreSQL processes: roughly an ordinary hard disk) the pattern of the 24-hour run
appears, on the same build and the same school, in 16 minutes:

- 26 answers over 2 s, 9 of them signing in or out, the slowest 4.2 s (saving an
  attendance sheet). All of them in the seconds in which a backup was being **checked**;
  none while the backup was written or the export was built.
- What PostgreSQL was doing in those seconds (its list of activity, sampled twice a
  second): the connections of the requests waited to write to the write-ahead log
  (`LWLock:WALWrite`) behind one that was syncing it (`IO:WALSync`), while the check's
  connection was syncing data files (`IO:DataFileImmediateSync`: every index that a
  migration builds in the new database is synced at once), syncing the log for its own
  commits, and copying the audit log and the sessions.
- Each check wrote about 225 MB to the write-ahead log for a school of 169 MB, and ended
  with a checkpoint that PostgreSQL does not spread out (dropping a database forces one).
- Timed by hand through the same limit: the restore took 9.4 s and wrote 209 MB of log;
  dropping the temporary database took 1.5 to 3.4 s, with another connection's commit
  waiting up to 0.47 s behind it.

So: a sign-in (it writes a session and an audit line) and every save must have their
commit on the disk before they are answered. The check wrote the whole school to the same
disk a second time, through the same log, with syncs of its own in between. ADR 0014's
pauses did not help, because what the check had put into the log and the files still had
to be synced when the next commit came.

The size of what the check writes grows with the school: most of it is the audit log and
the sessions, which only ever grow. That fits a run that gets slower over 24 hours.

**What was not examined: the machine of the 24-hour run.** Its slowest answer was 29.6 s;
the slowest reproduced here was 4.2 s. The pattern is the same (sign-ins and saves, the
same routes, no failures), the size is not, and a disk slower than the one imitated here
would explain it, but that is a reading, not a measurement. The next 24-hour run decides.

### What was tried first and thrown away

Keeping the database of its own and making its tables `UNLOGGED` before loading. Worse:
sign-ins waited up to 16 s and saves 5 to 10 s. Changing 94 tables is itself a transaction
whose commit sat 10 s in the log's sync, the migrations' index syncs stayed, and the data
was still written to the disk. The cost is in having a second database at all.

## Decision

**The check loads the backup into temporary tables on a connection of its own to the
school's database, counts, and throws them away** (`madrasa_db::backup::test_restore`).

1. For every table of the school: `CREATE TEMPORARY TABLE pg_temp.t (LIKE public.t
   INCLUDING ALL)`: the same columns, defaults, checks, keys and indexes. The foreign keys
   (which `LIKE` leaves out) are made again between the copies. One short transaction,
   committed before anything is loaded, so that the reading locks it took on the school's
   tables are gone: a real restore, which must lock every table, never waits behind a
   check.
2. The dump is loaded with `COPY` exactly as a restore loads it, in pieces, resting between
   them as before (ADR 0014). Whatever a real restore would refuse is refused here: a
   file that does not read, an unknown table or column, a value that does not fit, a
   broken check, a key twice, a row whose parent is missing.
3. The rows are counted as `COPY` reports them, per table, and compared with the counts
   taken in the dump's own snapshot, as before.
4. A table that no other table refers to (the audit log, the sessions, attendance
   entries, marks: the long ones) is emptied every 4 MB, cut at the end of a row. However
   long the audit log is, the check holds a few megabytes of it. A table that others
   refer to stays until the end, so that their rows find their parents.
5. At the end, whatever happened: roll back, `DISCARD TEMP`, close the connection.

Why this costs the people at the screens nothing: PostgreSQL does not write temporary
tables to the write-ahead log, does not keep them in the memory its connections share,
leaves them out of every checkpoint and never syncs them. What remains in the log is the
making of the tables (rows in PostgreSQL's own catalogue): 4.6 to 6.2 MB in the test
below, and the same whatever the size of the school.

**It cannot change the school's records.** Every statement of the check that writes names
its table as `pg_temp.<table>`, which PostgreSQL resolves to the temporary tables of that
one connection and to nothing else. (A read-only transaction as a second guard was
considered; PostgreSQL refuses to make temporary tables in one.) The tests compare every
table's count, a hash of the audit log and the list of tables and indexes before and after.

The connection asks for less, as before: `synchronous_commit = off`, no parallel workers,
and now `temp_buffers = 32MB`, the memory its temporary tables may use before PostgreSQL
puts them in files of their own (unlogged, unsynced, deleted with the connection).

The account needs the right to make temporary tables in its own database (every account
has it unless it was taken away) and no longer the right to create databases. Without it
the check is recorded `skipped`, in words, as before.

A database that a check of 0.6.2 or earlier left behind (`<database>_check_<id>`, after a
power cut in the middle of a check) is still removed at the start of every check.

## What the check proves, and what it no longer does

As before: the file is the one that was written (read back, SHA-256), it can be read to
its end, and every record of every table goes into tables laid out exactly like the
school's, with every constraint in force, and is counted.

Given up:

- **The primary key of a table nothing refers to is checked within each 4 MB**, not across
  the whole table. A dump is one consistent snapshot of a table whose key PostgreSQL
  already enforces, so a key twice in a dump means a damaged file, which the SHA-256
  comparison catches first.
- **The migrations are no longer run from empty on every check.** They were never what the
  check was for; they are tested on every change (CI) and by the upgrade test.
- A real restore also empties the tables and switches the audit log's guard off and on.
  Those steps are not part of the backup and are covered by the restore's own tests.

## Consequences

- The same limited disk, the same school, the same 16 minutes, with the new check: 14,293
  requests, 10 answers over 2 s, all of them the 10 exports themselves; no sign-in over
  1 s (785 sign-ins: half within 0.03 s, 99 in 100 within 0.13 s, the slowest 0.46 s);
  10 checks, all `verified`, each done 12 s after its backup was written. PostgreSQL was
  made to checkpoint at once a single time in the whole run (by me, before it started)
  instead of once per check.
- A disk limited twice as hard (20 MB/s, 60 writes a second), the server and PostgreSQL
  held to two processors, 12 minutes each:

  | | v0.6.2 | new check |
  | --- | --- | --- |
  | Requests | 9,701 | 10,774 |
  | Sign-ins: 99 in 100 within, slowest | 3.1 s, 8.2 s | 0.29 s, 0.41 s |
  | Sign-ins over 1 s | 17 of 509 | 0 of 596 |
  | Sign-ins and sign-outs over 2 s | 12 | 0 |
  | Screens over 2 s | 21 (saving attendance, up to 7.0 s) | 0 |
  | "Back up now" answered after | 10 to 24 s after the first (it waits for the check before it) | 1.2 to 1.5 s |
  | A check done after | never within 45 s of its backup (the test looked no longer) | 18 to 22 s |

  The long-run test's new judgement fails the first column and passes the second.
- Two processors alone do not make people wait, on either build (fast disk, 12 minutes):
  v0.6.2 had no sign-in over 0.48 s and nothing over 2 s but the exports; the new check
  no sign-in over 0.11 s. With the first disk limit as well, the new check had no sign-in
  over 0.21 s. What was found is about the disk.
- A big school (the load test's: 5,040 students, three years, 4.2 million records, a
  database of 1.2 GB, fast disk, nobody else at work): the old check took 91 s and put
  2,162 MB into the write-ahead log. The new one takes 127 s, puts 17 MB into the log
  (the backup's own bookkeeping included) and at its peak holds 178 MB in temporary
  files. So it is slower by a third when it has the machine to itself, and it is not
  free for a big school: tables that other tables refer to (vouchers, attendance sheets)
  must stay until the end, and what does not fit in 32 MB of memory goes to files.
  PostgreSQL writes those without logging and without waiting for the disk, and deletes
  them at the end; nobody waits behind them for a commit. How that feels on a slow disk
  with a school of that size was not measured.
- A test (`crates/api/tests/check_writes_little.rs`) checks a backup of 120,000 audit lines
  (40 MB of records) and fails if the write-ahead log grew by more than 24 MB. Measured:
  4.6 to 6.2 MB. The same test on the old check: 87.9 MB, and it fails.
- The check needs far less free disk space than the size of the database (178 MB at the
  peak for a database of 1.2 GB; nothing to speak of for a school of Lite's size), and a
  check cut short by a power cut leaves nothing behind: temporary tables go with their
  connection.
- Every check adds and removes a few thousand rows in PostgreSQL's own catalogue (the
  temporary tables). After ten checks in a row the catalogue's largest table had grown
  from 1.4 to 1.8 MB; autovacuum clears what is dead.
- The long-run test now **fails** on waiting, which it only reported before: no sign-in or
  sign-out and no screen over 2 s, no typeset document over 10 s, while every machine
  involved is up. It says how many sign-ins took over 1 s (the aim), and writes every
  answer over half a second to `slow.csv` with the long job going on at that moment. CI
  runs it for 6 and for 30 minutes on every change.
- The wording on the Backup page and in the guides changes from "a temporary database" to
  "a temporary copy".
- Still shared between the long jobs and the requests, and not changed here: the backup
  itself reads every table (reading only), and "Export everything" does the same. Neither
  showed in the measurements above. If the next 24-hour run still shows waiting, its
  `slow.csv` says during which long job.
