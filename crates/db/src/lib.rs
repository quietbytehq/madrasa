//! Madrasa database layer: migrations, models and repositories.
//!
//! All mutations go through repository functions that write the audit log inside the same
//! transaction. Queries use runtime-checked SQL (no compile-time `DATABASE_URL`).

pub mod academics;
pub mod admissions;
pub mod allocation;
pub mod api_keys;
pub mod attendance;
pub mod audit;
pub mod backup;
pub mod boards;
pub mod consents;
pub mod custom_fields;
pub mod directory;
pub mod exams;
pub mod fees;
pub mod guard;
pub mod guardians;
pub mod hostel;
pub mod imports;
pub mod inventory;
pub mod leave;
pub mod library;
pub mod models;
pub mod nexus_link;
pub mod parent_app;
pub mod report_definitions;
pub mod reports;
pub mod results;
pub mod ro;
pub mod roles;
pub mod rollover;
pub mod schools;
pub mod sessions;
pub mod settings;
pub mod staff;
pub mod students;
pub mod subjects;
pub mod sync;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod timetable;
pub mod transport;
pub mod users;

use sqlx::postgres::PgPoolOptions;
pub use sqlx::PgPool;
use std::time::Duration;

/// Embedded migrations (`crates/db/migrations`).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    #[error(transparent)]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    NotFound(String),
    /// The request cannot be carried out as asked (a rule of the data, not a clash).
    #[error("{0}")]
    Invalid(String),
}

pub type DbResult<T> = Result<T, DbError>;

/// Open a pool. Secrets stay in the URL; never log it.
///
/// A plain sqlx pool. Until sqlx 0.9.1 every Madrasa pool also cleared each connection as it
/// came back (`BEGIN; ROLLBACK`), because sqlx 0.9.0 left a connection inside a transaction
/// when the work that started it was dropped at that very moment (ADR 0011,
/// docs/upstream/sqlx-abandoned-begin.md). sqlx 0.9.1 fixed that and the guard was removed;
/// `tests/pool.rs` fails if the fault ever comes back.
///
/// **One connection is replaced at a time.** The pool library retires every connection
/// when it is thirty minutes old. A server opens all of its connections in its first
/// seconds, so all of them came of age in the same second: every half hour, on the minute
/// the server had started, eight requests in a row each waited for a new connection, and
/// every statement was then prepared from nothing eight times over. In the server's log
/// that showed as a burst of slow statements at the same minute past the hour. A connection
/// is still retired at that age (a database process that lives for ever keeps growing its
/// caches), but only one every [`RETIRE_GAP`]: see [`retire_one_at_a_time`].
pub async fn connect(database_url: &str) -> DbResult<PgPool> {
    let pool = retire_one_at_a_time(
        PgPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(Duration::from_secs(30)),
        CONNECTION_LIFETIME,
        RETIRE_GAP,
    )
    .connect(database_url)
    .await?;
    Ok(pool)
}

/// The age at which a connection is due to be replaced.
pub const CONNECTION_LIFETIME: Duration = Duration::from_secs(30 * 60);

/// The shortest time between two replacements: a pool of eight is renewed over a quarter of
/// an hour, never in one second.
pub const RETIRE_GAP: Duration = Duration::from_secs(2 * 60);

/// Retire connections older than `lifetime` as they come back to the pool, at most one
/// every `gap`, instead of all at once when their common birthday comes round.
pub fn retire_one_at_a_time(
    options: PgPoolOptions,
    lifetime: Duration,
    gap: Duration,
) -> PgPoolOptions {
    let last_retired = std::sync::Arc::new(std::sync::Mutex::new(None::<std::time::Instant>));
    options
        // Not the library's own rule, which knows no "one at a time".
        .max_lifetime(None)
        .after_release(move |_conn, meta| {
            let keep = meta.age < lifetime || {
                let mut last = last_retired.lock().unwrap_or_else(|e| e.into_inner());
                if last.is_some_and(|at| at.elapsed() < gap) {
                    true
                } else {
                    *last = Some(std::time::Instant::now());
                    false
                }
            };
            Box::pin(std::future::ready(Ok(keep)))
        })
}

/// Apply pending migrations. Safe to call on every start.
pub async fn migrate(pool: &PgPool) -> DbResult<()> {
    MIGRATOR.run(pool).await?;
    Ok(())
}

/// Who is performing a change, for audit and `updated_by`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Actor {
    pub user_id: Option<uuid::Uuid>,
    pub school_id: Option<uuid::Uuid>,
}

impl Actor {
    pub const SYSTEM: Actor = Actor {
        user_id: None,
        school_id: None,
    };

    pub fn user(user_id: uuid::Uuid, school_id: uuid::Uuid) -> Self {
        Self {
            user_id: Some(user_id),
            school_id: Some(school_id),
        }
    }

    pub fn system_for(school_id: uuid::Uuid) -> Self {
        Self {
            user_id: None,
            school_id: Some(school_id),
        }
    }
}

/// Map a unique-violation into a friendly conflict error.
pub(crate) fn map_unique(err: sqlx::Error, what: &str) -> DbError {
    if let sqlx::Error::Database(db) = &err {
        if db.is_unique_violation() {
            return DbError::Conflict(format!("{what} already exists"));
        }
    }
    DbError::Sqlx(err)
}
