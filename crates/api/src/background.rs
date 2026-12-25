//! Long work and work nobody is waiting for: where it runs and what it may take (ADR 0014).
//!
//! A school's server answers the people at its screens first. Three things stand behind
//! that, and this module is where they are kept:
//!
//! 1. **Its own database connections.** Backups, their checks, "Export everything" and the
//!    timers (the nightly backup, late fees, the Nexus link) take connections from a small
//!    pool of their own ([`CONNECTIONS`]). The pool that answers requests is for requests
//!    only: no amount of background work can leave a sign-in waiting for a connection.
//! 2. **One long job at a time** ([`Background::turn`]). A backup, the check of a backup
//!    and an "Export everything" never run at the same moment; the next one waits. The
//!    check is the least urgent: it lets a waiting backup or export go first and rests
//!    between the pieces of its work ([`Turn::give_way`]).
//! 3. **Its own thread** ([`apart`]). The long jobs compute for seconds at a stretch
//!    (compressing, building a workbook). They do that on a low-priority thread of their
//!    own, never on the threads that answer requests.

use madrasa_db::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, OwnedMutexGuard};

use crate::ApiError;

/// Connections kept for background work: one for the long job that has the turn, one for
/// the book-keeping of a check that is resting, one for a timer.
pub const CONNECTIONS: u32 = 3;

/// A check rests for as long as its last piece of work took, so it uses the database half
/// of the time at most; but never longer than this in one go.
pub const LONGEST_REST: Duration = Duration::from_secs(2);

/// What background work shares. One per server, inside [`crate::AppState`].
pub struct Background {
    /// The connections of background work. [`crate::AppState::for_background`] puts them
    /// in the place of the request pool for everything a background task then does.
    pub pool: PgPool,
    turn: Arc<Mutex<()>>,
    checks: Arc<Mutex<()>>,
}

impl Background {
    /// Background connections to the same database as `requests`. None is opened until
    /// the first piece of background work asks for one.
    pub fn beside(requests: &PgPool) -> Self {
        let pool = PgPoolOptions::new()
            .max_connections(CONNECTIONS)
            // A waiting background task has time; a person never waits on this pool except
            // for "Back up now" and "Export everything", which wait for their turn first.
            .acquire_timeout(Duration::from_secs(120))
            // Between two pieces of background work the connections are given back.
            .idle_timeout(Duration::from_secs(60))
            .connect_lazy_with((*requests.connect_options()).clone());
        Self {
            pool,
            turn: Arc::new(Mutex::new(())),
            checks: Arc::new(Mutex::new(())),
        }
    }

    /// Wait for the turn to do a long job. Whoever asked first goes first.
    pub async fn turn(&self) -> Turn {
        Turn {
            held: Some(self.turn.clone().lock_owned().await),
            lock: self.turn.clone(),
            since: Instant::now(),
        }
    }

    /// One check of a backup at a time, from its first step to its last: a check clears
    /// away the temporary databases of checks that were cut short, and must never take a
    /// running one for such.
    pub(crate) async fn one_check(&self) -> OwnedMutexGuard<()> {
        self.checks.clone().lock_owned().await
    }

    /// Is a long job running (or waiting between two pieces of its work)?
    pub fn busy(&self) -> bool {
        self.turn.try_lock().is_err()
    }

    /// Give the background connections back (when the server stops).
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

/// The turn to do a long job; the next one starts when this is dropped.
pub struct Turn {
    lock: Arc<Mutex<()>>,
    held: Option<OwnedMutexGuard<()>>,
    since: Instant,
}

impl Turn {
    /// Between two pieces of work nobody is waiting for: whoever waits for the turn (a
    /// backup, an export) goes first, and the database gets a rest as long as the piece
    /// just done took. Comes back holding the turn again.
    pub async fn give_way(&mut self) {
        let worked = self.since.elapsed();
        self.held = None;
        tokio::time::sleep(rest_after(worked)).await;
        self.held = Some(self.lock.clone().lock_owned().await);
        self.since = Instant::now();
    }
}

/// How long to rest after a piece of work that took `worked`.
fn rest_after(worked: Duration) -> Duration {
    worked.min(LONGEST_REST)
}

impl madrasa_db::backup::Between for Turn {
    fn piece_done(&mut self) -> futures_util::future::BoxFuture<'_, ()> {
        Box::pin(self.give_way())
    }
}

/// Run a long job on a low-priority thread of its own and wait for what it makes.
/// Abandoned (the request that asked is gone), it stops at its next pause.
pub async fn apart<S, F, T>(name: &str, start: S) -> Result<T, ApiError>
where
    S: FnOnce() -> F + Send + 'static,
    F: Future<Output = T>,
    T: Send + 'static,
{
    madrasa_runtime::apart(name, start).await.map_err(|lost| {
        tracing::error!(job = name, "{lost}");
        ApiError::internal()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// No connection is ever opened by these tests: the pool is lazy.
    fn background() -> Arc<Background> {
        let nowhere = PgPoolOptions::new()
            .connect_lazy("postgres://nobody@127.0.0.1:1/nothing")
            .unwrap();
        Arc::new(Background::beside(&nowhere))
    }

    #[tokio::test]
    async fn one_long_job_at_a_time_in_the_order_they_asked() {
        let b = background();
        let first = b.turn().await;
        assert!(b.busy());
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut waiting = Vec::new();
        for n in 1..=3 {
            let (b, order) = (b.clone(), order.clone());
            waiting.push(tokio::spawn(async move {
                let _turn = b.turn().await;
                order.lock().unwrap().push(n);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }));
            // Each has asked before the next one does.
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            order.lock().unwrap().is_empty(),
            "somebody ran beside the first job"
        );
        drop(first);
        for w in waiting {
            w.await.unwrap();
        }
        assert_eq!(*order.lock().unwrap(), vec![1, 2, 3]);
        assert!(!b.busy());
    }

    /// The check's manners: whoever waits goes first, and the check does nothing until that
    /// job is over.
    #[tokio::test]
    async fn giving_way_lets_the_waiting_job_run_to_its_end_first() {
        let b = background();
        let mut check = b.turn().await;
        let backup_running = Arc::new(AtomicBool::new(false));
        let backup = {
            let (b, running) = (b.clone(), backup_running.clone());
            tokio::spawn(async move {
                let _turn = b.turn().await;
                running.store(true, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(300)).await;
                running.store(false, Ordering::SeqCst);
            })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(
            !backup_running.load(Ordering::SeqCst),
            "the backup ran beside the check"
        );
        let asked = Instant::now();
        check.give_way().await;
        // Back with the turn: the backup has had all of its 300 ms and is over.
        assert!(
            asked.elapsed() >= Duration::from_millis(290),
            "{:?}",
            asked.elapsed()
        );
        assert!(!backup_running.load(Ordering::SeqCst));
        backup.await.unwrap();
        assert!(b.busy(), "the check holds the turn again");
        drop(check);
        assert!(!b.busy());
    }

    /// With nobody waiting, a check still rests as long as it worked: half the time at most
    /// is the check's.
    #[tokio::test]
    async fn a_check_rests_as_long_as_it_worked() {
        let b = background();
        let mut check = b.turn().await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        let before = Instant::now();
        check.give_way().await;
        let rested = before.elapsed();
        assert!(
            rested >= Duration::from_millis(150) && rested < Duration::from_millis(400),
            "rested {rested:?} after 150 ms of work"
        );
        // Straight after a rest there is next to nothing to rest from.
        let before = Instant::now();
        check.give_way().await;
        assert!(before.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn a_rest_is_never_longer_than_the_longest_rest() {
        assert_eq!(
            rest_after(Duration::from_millis(7)),
            Duration::from_millis(7)
        );
        assert_eq!(rest_after(LONGEST_REST), LONGEST_REST);
        assert_eq!(rest_after(Duration::from_secs(90)), LONGEST_REST);
    }
}
