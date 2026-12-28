//! Migrations that can be taken back (ADR 0015 §3).
//!
//! A new version of the program changes the layout of the database at its first start. If
//! that goes wrong half-way, the school must find its records exactly as they were, under
//! the program it had. So a start that has migrations to run on a database with a school in
//! it first makes a copy of the whole database inside PostgreSQL
//! (`CREATE DATABASE … TEMPLATE`: no password, no file, the exact old layout), then
//! migrates, and only when the caller says the service is ready is the copy let go.
//!
//! The copy's name is the whole state, kept by PostgreSQL itself:
//!
//! - `<database>_before_update` exists: a start made the copy and never said "ready". Nothing
//!   was served since (the caller says "ready" before it serves), so the copy is the truth:
//!   the database is dropped and the copy takes its name. This is what a failed migration
//!   does at once, and what the next start does after a power cut.
//! - `<database>_update_done` exists: "ready" was said and only the clean-up was cut short.
//!   It is dropped; nothing is put back.
//!
//! "Ready" is a rename of the copy from the first name to the second: one change in
//! PostgreSQL's catalogue, done or not done. If it cannot be made the start fails, and the
//! next start puts the copy back, which loses nothing because nothing was served.

use crate::DbError;
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, Connection, PgConnection, PgPool};
use std::str::FromStr;

const BEFORE: &str = "_before_update";
const DONE: &str = "_update_done";
/// PostgreSQL cuts longer names short without saying so; a cut name would be another name.
const LONGEST_NAME: usize = 63;

/// The database a URL names, and the way to the server's own database beside it, which is
/// where one stands to copy, drop or rename another.
#[derive(Clone)]
pub struct Place {
    options: PgConnectOptions,
    database: String,
}

impl std::fmt::Debug for Place {
    /// Never the options: they hold the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Place")
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

impl Place {
    pub fn parse(url: &str) -> Result<Place, DbError> {
        let options = PgConnectOptions::from_str(url)?;
        let database = options
            .get_database()
            .map(str::to_string)
            .unwrap_or_else(|| options.get_username().to_string());
        Ok(Place { options, database })
    }

    pub fn database(&self) -> &str {
        &self.database
    }

    /// The name of the copy that has not been let go.
    pub fn copy_name(&self) -> String {
        format!("{}{BEFORE}", self.database)
    }

    fn done_name(&self) -> String {
        format!("{}{DONE}", self.database)
    }

    /// A connection beside the database, not into it.
    async fn beside(&self) -> Result<PgConnection, sqlx::Error> {
        let mut last = None;
        for name in ["postgres", "template1"] {
            if name == self.database {
                continue;
            }
            match self.options.clone().database(name).connect().await {
                Ok(c) => return Ok(c),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or(sqlx::Error::PoolClosed))
    }

    async fn pool(&self) -> Result<PgPool, DbError> {
        let pool = crate::retire_one_at_a_time(
            PgPoolOptions::new()
                .max_connections(8)
                .acquire_timeout(std::time::Duration::from_secs(30)),
            crate::CONNECTION_LIFETIME,
            crate::RETIRE_GAP,
        )
        .connect_with(self.options.clone())
        .await?;
        Ok(pool)
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

async fn exists(beside: &mut PgConnection, name: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
        .bind(name)
        .fetch_one(beside)
        .await
}

async fn run(beside: &mut PgConnection, sql: String) -> Result<(), sqlx::Error> {
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(beside)
        .await
        .map(|_| ())
}

/// What the guard is doing, for whoever keeps a record of it (the update journal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A copy left by a start that was cut short is being put back.
    PuttingBackCutShort,
    /// The copy is being made; these migrations wait.
    Copying { pending: Vec<i64> },
    /// The copy is made; the migrations run now.
    Migrating { pending: Vec<i64> },
    /// The migrations ran; the copy is kept until the service is ready.
    Migrated,
    /// A migration failed; the copy is being put back.
    PuttingBack { reason: String },
}

/// What a start did to the database.
#[derive(Debug)]
pub enum Outcome {
    /// Nothing to migrate.
    UpToDate,
    /// Migrated with nothing to protect: no school in the database yet.
    Fresh,
    /// Migrated with a copy kept. Say [`Kept::ready`] before serving, or [`Kept::put_back`].
    Migrated(Box<Kept>),
    /// Migrated without a copy: the account may not create databases on this server (an
    /// external database, whose keeper looks after it). Said in the log.
    Unguarded { why: String },
}

/// Why a start did not migrate. In every case but [`NotUpdated::NotPutBack`] the database
/// is as it was before the start.
#[derive(Debug, thiserror::Error)]
pub enum NotUpdated {
    /// The last start was cut short in the middle of an update; its copy has been put back
    /// and this start changed nothing more.
    #[error("the last start was cut short in the middle of an update; the records were put back as they were before it")]
    CutShort,
    /// The copy could not be made, so no migration was run.
    #[error(
        "the records could not be copied before the update ({reason}), so nothing was changed"
    )]
    NoCopy { reason: String },
    /// A migration failed and the copy was put back.
    #[error("the update of the records failed ({reason}); they were put back as they were")]
    PutBack { reason: String },
    /// A migration failed and the copy could not be put back. The copy is still there
    /// under the name given; nothing has been lost, and the next start tries again.
    #[error("the update of the records failed ({reason}) and they could not be put back yet ({why}); the copy made before the update is kept as \"{copy}\"")]
    NotPutBack {
        reason: String,
        why: String,
        copy: String,
    },
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for NotUpdated {
    fn from(e: sqlx::Error) -> Self {
        NotUpdated::Db(DbError::Sqlx(e))
    }
}

/// What to do when the copy cannot be made for want of the right to create a database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithoutRights {
    /// Do not migrate (the bundled database: the right is always there, so this is a fault).
    Refuse,
    /// Migrate without a copy and say so (an external database under someone's care).
    Proceed,
}

/// The copy made before a migration, not yet let go.
#[derive(Debug)]
pub struct Kept {
    place: Place,
}

impl Kept {
    /// The service is about to serve: let the copy go. Until this returns `Ok`, nothing may
    /// be served, because a start that never got here is undone by the next one.
    pub async fn ready(self) -> Result<(), DbError> {
        let mut beside = self.place.beside().await?;
        run(
            &mut beside,
            format!(
                "ALTER DATABASE {} RENAME TO {}",
                quoted(&self.place.copy_name()),
                quoted(&self.place.done_name())
            ),
        )
        .await?;
        // The decision is made; what is left is tidying, and the next start finishes it.
        if let Err(e) = run(
            &mut beside,
            format!(
                "DROP DATABASE IF EXISTS {}",
                quoted(&self.place.done_name())
            ),
        )
        .await
        {
            tracing::warn!(error = %e, "the copy made before the update could not be removed yet");
        }
        beside.close().await.ok();
        Ok(())
    }

    /// The service did not come up after all: the database goes back to the copy. Every
    /// connection into the database must be closed first (the pool).
    pub async fn put_back(self) -> Result<(), DbError> {
        let mut beside = self.place.beside().await?;
        let result = put_back(&mut beside, &self.place).await;
        beside.close().await.ok();
        Ok(result?)
    }
}

/// Drop the database and give its name to the copy. Safe to run again after being cut at
/// any point: the copy is only ever renamed, never changed.
async fn put_back(beside: &mut PgConnection, place: &Place) -> Result<(), sqlx::Error> {
    run(
        beside,
        format!(
            "DROP DATABASE IF EXISTS {} WITH (FORCE)",
            quoted(&place.database)
        ),
    )
    .await?;
    run(
        beside,
        format!(
            "ALTER DATABASE {} RENAME TO {}",
            quoted(&place.copy_name()),
            quoted(&place.database)
        ),
    )
    .await
}

/// What a look at the database says about migrations.
struct Look {
    /// Versions this program has that the database has not, in order.
    pending: Vec<i64>,
    /// The database has a migration this program does not know: it belongs to a newer
    /// program. Left to the migrator to say, as it always has.
    newer_than_program: bool,
    /// A school is set up in it.
    has_school: bool,
}

async fn look(conn: &mut PgConnection, migrator: &Migrator) -> Result<Look, sqlx::Error> {
    let table: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations')::text")
            .fetch_one(&mut *conn)
            .await?;
    let applied: Vec<i64> = if table.is_some() {
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut *conn)
            .await?
    } else {
        Vec::new()
    };
    let known: Vec<i64> = migrator
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .map(|m| m.version)
        .collect();
    let pending = known
        .iter()
        .copied()
        .filter(|v| !applied.contains(v))
        .collect();
    let newer_than_program = applied.iter().any(|v| !known.contains(v));
    let schools: Option<String> = sqlx::query_scalar("SELECT to_regclass('public.schools')::text")
        .fetch_one(&mut *conn)
        .await?;
    let has_school = if schools.is_some() {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM schools)")
            .fetch_one(&mut *conn)
            .await?
    } else {
        false
    };
    Ok(Look {
        pending,
        newer_than_program,
        has_school,
    })
}

/// Whether this connection's account may make the copy: create a database on its server.
/// The bundled database's account always may; an external one is as its keeper set it.
pub async fn may_copy(conn: &mut PgConnection) -> Result<bool, DbError> {
    let may: Option<bool> = sqlx::query_scalar(
        "SELECT rolcreatedb OR rolsuper FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(may.unwrap_or(false))
}

/// Whether a start that was cut short left its copy behind (without changing anything).
pub async fn cut_short(place: &Place) -> Result<bool, DbError> {
    let mut beside = place.beside().await?;
    let found = exists(&mut beside, &place.copy_name()).await?;
    beside.close().await.ok();
    Ok(found)
}

/// Open the database at `url`, migrated by `migrator`, with a way back.
///
/// `watch` hears each step as it begins. On `Ok`, the pool is open and, for
/// [`Outcome::Migrated`], the copy is still kept: the caller says [`Kept::ready`] when it is
/// about to serve. On `Err`, the database is as it was before this start (see
/// [`NotUpdated`] for the one exception, which loses nothing either).
pub async fn open(
    url: &str,
    migrator: &Migrator,
    without_rights: WithoutRights,
    watch: &(dyn Fn(Step) + Send + Sync),
) -> Result<(PgPool, Outcome), NotUpdated> {
    let place = Place::parse(url)?;

    // 1. What an earlier start left behind. Looked for from beside the database, before
    //    anything connects into it. A server that lets this account see no other database
    //    cannot have been given a copy by it either.
    let mut put_back_now = false;
    match place.beside().await {
        Ok(mut beside) => {
            if exists(&mut beside, &place.done_name()).await? {
                run(
                    &mut beside,
                    format!("DROP DATABASE IF EXISTS {}", quoted(&place.done_name())),
                )
                .await?;
            }
            if exists(&mut beside, &place.copy_name()).await? {
                watch(Step::PuttingBackCutShort);
                tracing::warn!(
                    "the last start was cut short in the middle of an update: putting the records back as they were"
                );
                put_back(&mut beside, &place).await?;
                put_back_now = true;
            }
            beside.close().await.ok();
        }
        Err(e) => tracing::debug!(error = %e, "no way to stand beside the database"),
    }

    // 2. What there is to do.
    let mut conn = place.options.clone().connect().await?;
    let found = look(&mut conn, migrator).await?;
    conn.close().await.ok();

    if put_back_now && !found.pending.is_empty() {
        // This program is the new one, started again after the cut. One start, one
        // outcome: the records are back; whoever started us decides what comes next (the
        // desktop app puts the previous program back; a second start tries the update again).
        return Err(NotUpdated::CutShort);
    }
    if found.pending.is_empty() || found.newer_than_program {
        // Nothing to run, or a database from a newer program: the migrator says which,
        // and changes nothing in either case.
        let pool = place.pool().await?;
        migrator.run(&pool).await.map_err(DbError::from)?;
        return Ok((pool, Outcome::UpToDate));
    }
    if !found.has_school {
        let pool = place.pool().await?;
        migrator.run(&pool).await.map_err(DbError::from)?;
        return Ok((pool, Outcome::Fresh));
    }

    // 3. The copy.
    watch(Step::Copying {
        pending: found.pending.clone(),
    });
    let copy = place.copy_name();
    if copy.len() > LONGEST_NAME || place.done_name().len() > LONGEST_NAME {
        return Err(NotUpdated::NoCopy {
            reason: format!("the database's name, {}, is too long", place.database),
        });
    }
    let made = async {
        let mut beside = place.beside().await?;
        let made = run(
            &mut beside,
            format!(
                "CREATE DATABASE {} TEMPLATE {}",
                quoted(&copy),
                quoted(&place.database)
            ),
        )
        .await;
        beside.close().await.ok();
        made
    }
    .await;
    if let Err(e) = made {
        let no_right =
            matches!(&e, sqlx::Error::Database(d) if d.code().as_deref() == Some("42501"));
        if no_right && without_rights == WithoutRights::Proceed {
            let why = "this account may not create a database on the server, so no copy \
                       was made before the update"
                .to_string();
            tracing::warn!("{why}; migrating without a way back");
            let pool = place.pool().await?;
            migrator.run(&pool).await.map_err(DbError::from)?;
            return Ok((pool, Outcome::Unguarded { why }));
        }
        return Err(NotUpdated::NoCopy { reason: plain(&e) });
    }

    // 4. The migrations, with the copy behind them.
    watch(Step::Migrating {
        pending: found.pending.clone(),
    });
    let pool = place.pool().await?;
    match migrator.run(&pool).await {
        Ok(()) => {
            watch(Step::Migrated);
            Ok((pool, Outcome::Migrated(Box::new(Kept { place }))))
        }
        Err(e) => {
            let reason = e.to_string();
            tracing::error!(error = %reason, "a migration failed: putting the records back as they were");
            watch(Step::PuttingBack {
                reason: reason.clone(),
            });
            pool.close().await;
            match (Kept { place }).put_back().await {
                Ok(()) => Err(NotUpdated::PutBack { reason }),
                Err(why) => Err(NotUpdated::NotPutBack {
                    reason,
                    why: why.to_string(),
                    copy,
                }),
            }
        }
    }
}

/// A database error in words a person can act on, where there are any.
fn plain(e: &sqlx::Error) -> String {
    if let sqlx::Error::Database(d) = e {
        match d.code().as_deref() {
            Some("53100") => return "the disk is full".into(),
            Some("55006") => return "another program is connected to the database".into(),
            Some("42501") => return "this account may not create a database on the server".into(),
            _ => {}
        }
    }
    e.to_string()
}
