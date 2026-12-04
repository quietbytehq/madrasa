# ADR 0013: A long request must not freeze the server, and a client lets go of a connection before the server does

- Status: accepted
- Date: 2026-12-04

## Context

In a 24-hour long-run test on a real machine, 16 of about 1.8 million requests failed
while the school server was up: `POST /auth/login` and `POST /auth/logout` through a client
PC, answered `503 server_unreachable`, "error sending request". Signing in and out are the
requests that cannot be queued, so they are the ones that show it; the same failure on any
other request is hidden by the kept copy of a read or by the queue (and flips the client to
"Reconnecting" for nothing).

The suspicion was a stale connection: one the server had closed on its keep-alive timeout
while the client still held it. Looking for it found four things.

1. **The school server had no keep-alive timeout at all.** Its TLS listener gave the HTTP
   library no timer, and without one the library keeps no such time. Measured on the
   running server: a connection left idle for 100 seconds was still answered, on the TLS
   listener and on the loopback one. So that exact cause is ruled out for the build that
   was tested. It also means a connection whose client vanished without a goodbye (a client
   PC that lost power, a pulled cable) stayed open on the server for good.
2. **The client kept an unused connection for 90 seconds** (the HTTP client's default) and
   would use it again whatever had happened to it meanwhile. A connection that died unseen
   (the server PC lost power, a switch forgot it) is then picked up, the request goes
   nowhere, and the person waits two minutes to be told the server cannot be reached.
   Reproduced in a test.
3. **The server froze for as long as one request did long work.** This is the most likely
   story behind the 16 failures. The server runs on a few threads that share the work, and
   exactly one of them at a time waits at the doors (for connections, requests, answers
   from the database). When something arrives, that thread goes and does the work itself
   and nobody takes its place unless there is more work to share out. While it built the
   "Export everything" workbook or compressed a backup, the other threads slept and the
   server accepted no connection and answered nobody. Measured on a test server under the
   long-run test's load (development build, where such work is slower): one new connection
   in a hundred took 1.1 to 1.8 seconds, and during every such moment exactly one thread
   was busy and all others asleep. A client PC gives a connection three seconds; a backup
   or export of a school that has grown for a day takes longer than that.
4. **"error sending request" was all the refusal said.** The cause behind it (refused,
   reset, timed out, closed) was dropped, so the 16 failures cannot be told apart from what
   was recorded.

The 16 failures were not reproduced as such. What follows removes the freeze that was
measured, closes the two holes in how connections are kept, and makes the next occurrence
say what it was.

## Decision

1. **The doors stay attended** (`madrasa_runtime::keep_attended`, started by the school
   server, the desktop app's server and client proxy, and the hub). A small thread outside
   the runtime taps it every 20 ms; a sleeping thread wakes, finds nothing to do, and takes
   the empty place at the doors on its way back to sleep. A long piece of work then holds
   up its own request and nothing else.
2. **The server closes a connection on which nothing has been asked for 120 seconds**
   (`lan::KEEP_ALIVE`).
3. **The client stops reusing a connection it has not used for 20 seconds**
   (`lan::POOL_IDLE`) and opens a new one. The client always lets go long before the server
   does (checked at compile time), so a request is never written into a connection the
   server is closing at that moment. 120 is also above the 90 seconds of clients up to
   v0.6.1: a school that upgrades its server first gets no new failures from old clients.
4. **A request that failed before it left the client is sent once more, at once.** Three
   failures are certain to come before the request: no connection could be made, a
   connection took too long to make, and a connection was found closed when the request was
   handed to it. Nothing was sent, so this is safe for every kind of request, signing in
   included. Never repeated: anything that broke after the request went out (the server may
   have acted on it; changes go to the queue under their key as before, ADR 0009).
5. **A refusal's details carry the whole chain of causes**, and the long-run test keeps 700
   characters of a failed answer instead of 200.

## Consequences

- Measured with the guard of decision 1, same server, same load, two minutes each: answers
  slower than 0.3 s fell from 45 to 2 (and in those two all four threads were truly busy);
  new connections, 99th percentile 1,172 ms to 150 ms, slowest 1,759 ms to 379 ms. In a
  test of its own, a quick request arriving during another's long work waited 700 ms
  without the guard and under a millisecond with it.
- The guard is one wake-up of one thread every 20 ms: nothing a server notices. It does not
  make long work shorter, and it does not help when every thread is busy with long work at
  the same moment. Moving the long work itself off those threads (the export, the backup's
  compression, large PDFs) is the further step; it was not taken here.
- A test holds the fault without the guard (`without_the_guard_one_long_request_holds_up_every_other`).
  If it fails after an upgrade of the runtime library, that library may no longer need the
  guard.
- One more connection is made after 20 quiet seconds: milliseconds on a school network.
  The client's heartbeat (every 2 s) keeps one connection warm in any case.
- When the server is gone, the requests of that moment wait for a connection twice (three
  seconds become six) before a change is queued or a person is told; after that the
  heartbeat knows and changes go straight to the queue.
- The loopback listener (the app on the server PC talking to itself) and the hub keep no
  keep-alive time: the first has one well-behaved client, the second sits behind a reverse
  proxy that does.
- Not proven: that the 16 failures are gone. That needs another long run on the same
  machine; if any come back, `failures.txt` will now say what happened underneath.
