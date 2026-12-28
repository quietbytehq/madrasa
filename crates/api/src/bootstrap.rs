//! Database bootstrap: connect to an external PostgreSQL (`MADRASA_DATABASE_URL`) or start the
//! bundled one (feature `embedded-postgres`). See ADR 0001.

use crate::updates::journal::{self, Ended, Opened};
use madrasa_db::guard::{self, Outcome, WithoutRights};
use madrasa_db::PgPool;
use std::path::PathBuf;

pub const ENV_DATABASE_URL: &str = "MADRASA_DATABASE_URL";
pub const ENV_DATA_DIR: &str = "MADRASA_DATA_DIR";

/// Where the database comes from.
#[derive(Debug, Clone)]
pub enum DatabaseSource {
    /// Connect to an existing server. The URL is a secret: never log it.
    External { url: String },
    /// Run the bundled server in `data_dir`.
    Embedded { data_dir: PathBuf },
}

impl DatabaseSource {
    /// `MADRASA_DATABASE_URL` wins; otherwise embedded under `MADRASA_DATA_DIR` or the
    /// platform data directory (`~/.local/share/madrasa`, `%APPDATA%\madrasa`).
    pub fn from_env() -> Self {
        if let Ok(url) = std::env::var(ENV_DATABASE_URL) {
            if !url.trim().is_empty() {
                return DatabaseSource::External { url };
            }
        }
        DatabaseSource::Embedded {
            data_dir: default_data_dir(),
        }
    }
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var(ENV_DATA_DIR) {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("madrasa")
}

/// A running database and its pool. Dropping the handle stops an embedded server.
pub struct Database {
    pub pool: PgPool,
    #[cfg(feature = "embedded-postgres")]
    embedded: Option<embedded::Embedded>,
    /// The copy made before this start's migrations, kept until [`Database::ready`].
    kept: Option<guard::Kept>,
    migrated: bool,
    /// Where the update journal is (`<data folder>/updates`).
    journal: PathBuf,
    /// The version this program reports.
    running: String,
}

/// This start could not bring the records to the program's version. The records are as
/// they were before it, unless the message says otherwise (ADR 0015 §3).
#[derive(Debug)]
pub struct NotUpdated {
    /// What happened, as the journal has it (`None` when the journal could not say).
    pub ended: Option<Ended>,
    pub cause: guard::NotUpdated,
}

impl std::fmt::Display for NotUpdated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.ended {
            Some(ended) => f.write_str(&ended.message()),
            None => write!(f, "Madrasa was not updated: {}.", self.cause),
        }
    }
}

impl std::error::Error for NotUpdated {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

impl Database {
    /// Open (and migrate) the database for the given source, and let the copy made before
    /// the migrations go at once. For callers that have nothing more to bring up before
    /// the records are used; a server uses [`Database::open_held`] and says
    /// [`Database::ready`] when it is about to serve.
    pub async fn open(source: DatabaseSource) -> anyhow::Result<Database> {
        let mut db = Self::open_held(source).await?;
        db.ready().await?;
        Ok(db)
    }

    /// Open and migrate, keeping the copy made before the migrations (when there were any
    /// to run on a school's records) until [`Database::ready`]. Nothing may be served
    /// before `ready`: a start that never says it is undone by the next one.
    pub async fn open_held(source: DatabaseSource) -> anyhow::Result<Database> {
        let journal = journal::folder(&match &source {
            DatabaseSource::Embedded { data_dir } => data_dir.clone(),
            DatabaseSource::External { .. } => default_data_dir(),
        });
        Self::open_held_with(source, &madrasa_db::MIGRATOR, journal, crate::VERSION).await
    }

    /// [`Database::open_held`] with the migrations, the journal's folder and the version
    /// this program reports given (tests are the newer program: they bring a migration
    /// that fails, a folder of their own and the next version's number).
    pub async fn open_held_with(
        source: DatabaseSource,
        migrator: &sqlx::migrate::Migrator,
        journal: PathBuf,
        running: &str,
    ) -> anyhow::Result<Database> {
        let running = running.to_string();
        match source {
            DatabaseSource::External { url } => {
                tracing::info!("connecting to external database");
                // An external database has a keeper of its own: where this account may
                // not make the copy, the migrations run without one, and the log says so.
                let (pool, outcome) =
                    migrate_guarded(&url, migrator, WithoutRights::Proceed, &journal, &running)
                        .await?;
                Ok(Database {
                    pool,
                    #[cfg(feature = "embedded-postgres")]
                    embedded: None,
                    migrated: !matches!(outcome, Outcome::UpToDate),
                    kept: kept_of(outcome),
                    journal,
                    running,
                })
            }
            #[cfg(feature = "embedded-postgres")]
            DatabaseSource::Embedded { data_dir } => {
                let embedded = embedded::Embedded::start(&data_dir).await?;
                match migrate_guarded(
                    &embedded.url,
                    migrator,
                    WithoutRights::Refuse,
                    &journal,
                    &running,
                )
                .await
                {
                    Ok((pool, outcome)) => Ok(Database {
                        pool,
                        embedded: Some(embedded),
                        migrated: !matches!(outcome, Outcome::UpToDate),
                        kept: kept_of(outcome),
                        journal,
                        running,
                    }),
                    Err(e) => {
                        embedded.stop().await;
                        Err(e)
                    }
                }
            }
            #[cfg(not(feature = "embedded-postgres"))]
            DatabaseSource::Embedded { .. } => anyhow::bail!(
                "no database configured: set {ENV_DATABASE_URL}, or build with the \
                 `embedded-postgres` feature for an all-in-one install"
            ),
        }
    }

    /// The service is about to serve: the copy made before the migrations is let go, and
    /// an update under way is written down as done. If the copy cannot be let go this
    /// fails, and the caller must not serve: the next start puts the copy back, which
    /// loses nothing only as long as nothing was served.
    pub async fn ready(&mut self) -> anyhow::Result<()> {
        if let Some(kept) = self.kept.take() {
            kept.ready().await?;
        }
        let opened = if self.migrated {
            Opened::Migrated
        } else {
            Opened::AsItWas
        };
        journal::update(&self.journal, |j| {
            j.ready(opened, &self.running, chrono::Utc::now())
        });
        Ok(())
    }

    /// The service did not come up. If this start migrated the records, they are put back
    /// as they were and the journal says why; in any case the database is closed.
    pub async fn give_up(mut self, reason: &str) {
        self.pool.close().await;
        if let Some(kept) = self.kept.take() {
            tracing::error!(%reason, "the service did not come up after the update: putting the records back as they were");
            match kept.put_back().await {
                Ok(()) => {
                    journal::update(&self.journal, |j| {
                        j.service_failed(reason.to_string(), &self.running, chrono::Utc::now())
                    });
                }
                // The copy is still there under its name: the next start puts it back.
                Err(e) => tracing::error!(error = %e, "the records could not be put back yet"),
            }
        }
        #[cfg(feature = "embedded-postgres")]
        if let Some(embedded) = self.embedded.take() {
            embedded.stop().await;
        }
    }

    /// Where this database's update journal is kept.
    pub fn journal_folder(&self) -> &std::path::Path {
        &self.journal
    }

    /// Stop the embedded server (no-op for external databases).
    pub async fn shutdown(self) {
        self.pool.close().await;
        #[cfg(feature = "embedded-postgres")]
        if let Some(embedded) = self.embedded {
            embedded.stop().await;
        }
    }
}

fn kept_of(outcome: Outcome) -> Option<guard::Kept> {
    match outcome {
        Outcome::Migrated(kept) => Some(*kept),
        _ => None,
    }
}

/// Open the database through the guard, with the journal listening.
async fn migrate_guarded(
    url: &str,
    migrator: &sqlx::migrate::Migrator,
    without_rights: WithoutRights,
    folder: &std::path::Path,
    running: &str,
) -> anyhow::Result<(PgPool, Outcome)> {
    journal::update(folder, |j| j.at_start(running, chrono::Utc::now()));
    let heard = |step: guard::Step| {
        journal::update(folder, |j| j.heard(&step, running, chrono::Utc::now()));
    };
    match guard::open(url, migrator, without_rights, &heard).await {
        Ok(opened) => Ok(opened),
        Err(guard::NotUpdated::Db(e)) => Err(e.into()),
        Err(cause) => {
            let journal =
                journal::update(folder, |j| j.refused(&cause, running, chrono::Utc::now()));
            let ended = journal.outcome.filter(|o| !o.recorded);
            let failed = NotUpdated { ended, cause };
            tracing::error!("{failed}");
            Err(failed.into())
        }
    }
}

#[cfg(feature = "embedded-postgres")]
pub mod embedded {
    //! Bundled PostgreSQL lifecycle. Binaries are extracted into `<data_dir>/pg/bin`, the cluster
    //! lives in `<data_dir>/pg/data`, and the superuser password is generated once and kept in
    //! `<data_dir>/pg/password` with user-only permissions (see [`crate::private`]).

    use postgresql_embedded::{PostgreSQL, Settings, Status};
    use std::path::Path;

    pub const DATABASE_NAME: &str = "madrasa";

    pub struct Embedded {
        server: PostgreSQL,
        pub url: String,
    }

    impl Embedded {
        pub async fn start(data_dir: &Path) -> anyhow::Result<Embedded> {
            let pg_dir = data_dir.join("pg");
            crate::private::create_private_dir(data_dir)?;
            crate::private::create_private_dir(&pg_dir)?;
            // Everything an earlier version left readable by other accounts is closed now,
            // before the database is touched (it removes the old `pg/.pgpass` too).
            crate::private::harden_data_dir(data_dir);
            let password = load_or_create_password(&pg_dir.join("password"))?;

            let mut settings = Settings::new();
            settings.installation_dir = pg_dir.join("bin");
            settings.data_dir = pg_dir.join("data");
            // PostgreSQL's set-up reads the password from a file. It is given the private
            // `pg/password` itself: the library would otherwise write a second copy
            // (`pg/.pgpass`) readable by every account on the PC.
            settings.password_file = pg_dir.join("password");
            settings.host = "127.0.0.1".into();
            settings.port = 0; // random free port, never exposed beyond loopback
            settings.password = password;
            settings.temporary = false;
            settings.timeout = Some(std::time::Duration::from_secs(60));
            settings
                .configuration
                .insert("listen_addresses".into(), "127.0.0.1".into());

            let mut server = PostgreSQL::new(settings);
            tracing::info!(dir = %pg_dir.display(), "starting bundled database");
            server.setup().await?;
            // A stale postmaster.pid (app killed, machine crashed) or a server left running by a
            // force-killed app would make start fail; stop first, ignoring errors.
            if server.status() == Status::Started {
                tracing::warn!("bundled database appears to be running already; stopping it first");
                let _ = server.stop().await;
            }
            server.start().await?;
            // On a first run PostgreSQL's two folders were only just made: close them too.
            crate::private::harden_data_dir(data_dir);
            if !server.database_exists(DATABASE_NAME).await? {
                server.create_database(DATABASE_NAME).await?;
            }
            let url = server.settings().url(DATABASE_NAME);
            Ok(Embedded { server, url })
        }

        pub async fn stop(self) {
            if let Err(e) = self.server.stop().await {
                tracing::warn!(error = %e, "failed to stop bundled database");
            }
        }
    }

    fn load_or_create_password(path: &Path) -> anyhow::Result<String> {
        if let Ok(existing) = std::fs::read_to_string(path) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
        let password: String = {
            use std::fmt::Write;
            let mut s = String::new();
            for b in uuid::Uuid::new_v4()
                .as_bytes()
                .iter()
                .chain(uuid::Uuid::new_v4().as_bytes())
            {
                let _ = write!(s, "{b:02x}");
            }
            s
        };
        crate::private::write_private(path, password.as_bytes())?;
        Ok(password)
    }
}
