//! Backup service: settings, manual and scheduled backups, preview, restore and the backup
//! password. Files are `.mbk` archives (see `madrasa_core::backup::archive`).

use chrono::{DateTime, Local, NaiveTime, Utc};
use madrasa_core::backup::{self as keys, archive, BackupKeySet};
use madrasa_core::escrow;
use madrasa_core::sync::Origin;
use madrasa_db::models::BackupRun;
use madrasa_db::{audit, backup as repo, nexus_link, schools, settings, sync, Actor};
use serde::{Deserialize, Serialize};
use sqlx::Connection;
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

use crate::background::Turn;
use crate::{ApiError, AppState};

pub const KEY_SCHEDULE: &str = "backup.schedule";
/// A last backup older than this is shown as a warning.
pub const STALE_AFTER_HOURS: i64 = 48;

/// Mirrored by `BackupSettings` in the UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupSettings {
    pub enabled: bool,
    /// Local time of day, `HH:MM`.
    pub time: String,
    /// Folder for backups; `None` means the default documents folder.
    pub directory: Option<String>,
    /// How many files to keep in the folder (older ones are removed after a new backup).
    pub keep: u32,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            time: "02:00".into(),
            directory: None,
            keep: 30,
        }
    }
}

impl BackupSettings {
    pub fn validate(&self) -> Result<NaiveTime, ApiError> {
        let time = NaiveTime::parse_from_str(&self.time, "%H:%M")
            .map_err(|_| ApiError::validation("Backup time must be HH:MM."))?;
        if self.keep == 0 || self.keep > 3650 {
            return Err(ApiError::validation(
                "Keep between 1 and 3650 backup files.",
            ));
        }
        Ok(time)
    }

    pub fn directory(&self) -> PathBuf {
        match &self.directory {
            Some(d) if !d.trim().is_empty() => PathBuf::from(d.trim()),
            _ => default_directory(),
        }
    }
}

/// `~/Documents/Madrasa Backups`, or the app data folder when there is no documents folder.
pub fn default_directory() -> PathBuf {
    dirs::document_dir()
        .map(|d| d.join("Madrasa Backups"))
        .unwrap_or_else(|| crate::bootstrap::default_data_dir().join("backups"))
}

/// Is this folder inside Madrasa's own data folder (where everything is private)?
fn in_own_folder(dir: &std::path::Path) -> bool {
    dir.starts_with(crate::bootstrap::default_data_dir())
}

/// Make the backup folder. Inside Madrasa's own data folder it is private like everything
/// else there; a folder the school chose (a USB drive, a shared folder) keeps its own rules.
fn make_folder(dir: &std::path::Path) -> std::io::Result<()> {
    make_folder_as(dir, in_own_folder(dir))
}

fn make_folder_as(dir: &std::path::Path, private: bool) -> std::io::Result<()> {
    if private {
        crate::private::create_private_dir(dir)
    } else {
        std::fs::create_dir_all(dir)
    }
}

pub async fn load_settings(
    conn: &mut sqlx::PgConnection,
    school_id: Uuid,
) -> Result<BackupSettings, ApiError> {
    Ok(settings::get(conn, Some(school_id), KEY_SCHEDULE)
        .await?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default())
}

pub async fn save_settings(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    s: &BackupSettings,
) -> Result<BackupSettings, ApiError> {
    s.validate()?;
    let dir = s.directory();
    make_folder(&dir).map_err(|e| {
        ApiError::validation(format!(
            "The backup folder cannot be used ({}): {e}",
            dir.display()
        ))
    })?;
    let mut c = state.pool.acquire().await?;
    settings::set(
        &mut c,
        &state.hlc,
        actor,
        Some(school_id),
        KEY_SCHEDULE,
        serde_json::to_value(s).map_err(|_| ApiError::internal())?,
    )
    .await?;
    Ok(s.clone())
}

async fn key_set(conn: &mut sqlx::PgConnection, school_id: Uuid) -> Result<BackupKeySet, ApiError> {
    let value = settings::get(conn, Some(school_id), settings::KEY_BACKUP_KEYS)
        .await?
        .ok_or_else(|| ApiError::conflict("No backup keys exist; run the setup wizard first."))?;
    serde_json::from_value(value).map_err(|_| ApiError::internal())
}

async fn save_key_set(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    set: &BackupKeySet,
) -> Result<(), ApiError> {
    let mut c = state.pool.acquire().await?;
    settings::set(
        &mut c,
        &state.hlc,
        actor,
        Some(school_id),
        settings::KEY_BACKUP_KEYS,
        serde_json::to_value(set).map_err(|_| ApiError::internal())?,
    )
    .await?;
    Ok(())
}

/// What can open a backup: the backup password, the recovery key, or a key released by head
/// office (Madrasa Nexus key escrow). The first one given is used, in that order.
#[derive(Clone, Default, Deserialize)]
pub struct Secret {
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub recovery_key: Option<String>,
    /// The printable code head office shows when it releases a school's key.
    #[serde(default)]
    pub released_key: Option<String>,
}

fn secret_invalid(message: &str) -> ApiError {
    ApiError::new(
        axum::http::StatusCode::UNAUTHORIZED,
        "backup_secret_invalid",
        message,
    )
}

impl Secret {
    fn unlock(&self, set: &BackupKeySet) -> Result<[u8; 32], ApiError> {
        let given = |v: &Option<String>| v.as_deref().is_some_and(|t| !t.trim().is_empty());
        let result = match (&self.password, &self.recovery_key) {
            (Some(p), _) if !p.is_empty() => keys::unlock_with_password(set, p),
            (_, Some(k)) if !k.trim().is_empty() => keys::unlock_with_recovery_key(set, k),
            _ if given(&self.released_key) => return self.unlock_released(set),
            _ => return Err(ApiError::validation(
                "Enter the backup password, the recovery key or the key released by head office.",
            )),
        };
        result.map_err(|_| secret_invalid("The backup password or recovery key is incorrect."))
    }

    /// A released key is the data key itself, printed with a check. It is accepted only when
    /// it is provably this key set's key.
    fn unlock_released(&self, set: &BackupKeySet) -> Result<[u8; 32], ApiError> {
        let code = self.released_key.as_deref().unwrap_or_default();
        let dek = escrow::parse_released_key(code).ok_or_else(|| {
            secret_invalid(
                "The key released by head office is incomplete or has a wrong character. Check it against the code you were given.",
            )
        })?;
        match &set.public_key {
            Some(expected) if *expected == escrow::key_id(&dek) => Ok(dek),
            Some(_) => Err(secret_invalid(
                "This key does not open this backup. It was released for another school or for an older key.",
            )),
            None => Err(ApiError::conflict(
                "This backup was made by an old version and cannot be opened with a key released by head office. Use the backup password or the recovery key.",
            )),
        }
    }
}

/// Unlock the school's backup data key (to leave it with head office). A wrong secret is
/// audited like any other.
pub(crate) async fn data_key(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    secret: &Secret,
    operation: &str,
) -> Result<[u8; 32], ApiError> {
    let set = {
        let mut c = state.pool.acquire().await?;
        key_set(&mut c, school_id).await?
    };
    match secret.unlock(&set) {
        Ok(dek) => Ok(dek),
        Err(e) => {
            audit_failed_secret(state, actor, operation).await;
            Err(e)
        }
    }
}

/// The id of the school's current backup key (its public key), when the key set has one.
pub(crate) async fn current_key_id(
    conn: &mut sqlx::PgConnection,
    school_id: Uuid,
) -> Result<Option<String>, ApiError> {
    let value = settings::get(conn, Some(school_id), settings::KEY_BACKUP_KEYS).await?;
    Ok(value
        .and_then(|v| serde_json::from_value::<BackupKeySet>(v).ok())
        .and_then(|set| set.public_key))
}

async fn audit_failed_secret(state: &AppState, actor: Actor, operation: &str) {
    if let Ok(mut c) = state.pool.acquire().await {
        let _ = audit::record(
            &mut c,
            &state.hlc,
            actor,
            audit::Action::BackupPasswordFailed,
            "backup",
            None,
            None,
            Some(serde_json::json!({ "operation": operation })),
        )
        .await;
    }
}

/// Whether automatic backups can run (the key set carries the public key).
pub async fn can_run_unattended(
    conn: &mut sqlx::PgConnection,
    school_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(key_set(conn, school_id).await?.public_key.is_some())
}

/// Fill in the public key on a key set written before stage 5 (needs the password once).
pub async fn unlock(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    secret: &Secret,
) -> Result<(), ApiError> {
    let set = {
        let mut c = state.pool.acquire().await?;
        key_set(&mut c, school_id).await?
    };
    let dek = match secret.unlock(&set) {
        Ok(d) => d,
        Err(e) => {
            audit_failed_secret(state, actor, "unlock").await;
            return Err(e);
        }
    };
    if set.public_key.is_none() {
        save_key_set(state, actor, school_id, &keys::with_public_key(&set, &dek)).await?;
    }
    Ok(())
}

pub async fn change_password(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    current: &Secret,
    new_password: &str,
) -> Result<(), ApiError> {
    madrasa_core::password::validate_password(new_password)
        .map_err(|e| ApiError::validation(format!("New backup password: {e}.")))?;
    let set = {
        let mut c = state.pool.acquire().await?;
        key_set(&mut c, school_id).await?
    };
    let dek = match current.unlock(&set) {
        Ok(d) => d,
        Err(e) => {
            audit_failed_secret(state, actor, "password_change").await;
            return Err(e);
        }
    };
    let new_set =
        keys::change_password(&set, &dek, new_password).map_err(|_| ApiError::internal())?;
    save_key_set(state, actor, school_id, &new_set).await
}

// ---- backup -------------------------------------------------------------------------------

/// Run a backup now. Records the run and audits it whether it succeeds or fails.
///
/// A long job (ADR 0014): it waits for its turn behind an export or another backup, takes
/// its connections from the background pool and compresses on a thread of its own.
pub async fn run_backup(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    trigger: &str,
) -> Result<BackupRun, ApiError> {
    let state = state.for_background();
    // The wait for the turn costs nothing; the thread is made when the work starts.
    let turn = state.background.turn().await;
    let making = {
        let state = state.clone();
        let trigger = trigger.to_string();
        move || async move {
            let _turn = turn;
            let mut c = state.pool.acquire().await?;
            let run = repo::start_run(&mut c, &state.hlc, actor, school_id, &trigger).await?;
            let outcome = produce(&state, &mut c, school_id).await;
            let result = match &outcome {
                Ok(made) => Ok((made.path.display().to_string(), made.size)),
                Err(e) => Err(e.message.clone()),
            };
            let run = repo::finish_run(&mut c, &state.hlc, actor, run.id, result).await?;
            Ok::<_, ApiError>((run, outcome))
        }
    };
    let (run, outcome) = crate::background::apart("madrasa-backup", making).await??;
    let made = outcome?;
    // The check: is what was just written a backup this school could be restored from?
    // A scheduled backup waits for the answer (nobody is waiting for it), and so does the
    // backup made before an update, which may only go on once the check says "verified";
    // "Back up now" answers at once and the check follows behind.
    let checking = check_and_record(state, actor, school_id, run.id, made);
    if trigger == "scheduled" || trigger == crate::updates::TRIGGER {
        return checking.await;
    }
    tokio::spawn(async move {
        if let Err(e) = checking.await {
            tracing::warn!(error = %e, "the backup check could not be recorded");
        }
    });
    Ok(run)
}

/// What `produce` made: the file, and what is needed to check it afterwards.
struct Made {
    path: PathBuf,
    size: i64,
    /// The records as they were sealed into the file (compressed, not yet encrypted).
    dump: Vec<u8>,
    /// Rows of every table in the snapshot the records were taken from.
    counts: std::collections::BTreeMap<String, i64>,
    /// SHA-256 of the sealed file as it was handed to the disk.
    digest: [u8; 32],
}

/// The outcome of a check, as stored with the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Verified(String),
    Failed(String),
    Skipped(String),
}

impl Check {
    fn parts(&self) -> (&'static str, String) {
        match self {
            Check::Verified(m) => ("verified", m.clone()),
            Check::Failed(m) => ("failed", m.clone()),
            Check::Skipped(m) => ("skipped", m.clone()),
        }
    }
}

/// Runs on a thread of its own: the check holds a whole copy of the school's records and a
/// second database connection for as long as a restore takes, and must not sit on the
/// threads that answer requests. `state` is the background's (`AppState::for_background`).
async fn check_and_record(
    state: AppState,
    actor: Actor,
    school_id: Uuid,
    run_id: Uuid,
    made: Made,
) -> Result<BackupRun, ApiError> {
    crate::background::apart("madrasa-check", move || {
        check_and_record_inner(state, actor, school_id, run_id, made)
    })
    .await?
}

async fn check_and_record_inner(
    state: AppState,
    actor: Actor,
    school_id: Uuid,
    run_id: Uuid,
    made: Made,
) -> Result<BackupRun, ApiError> {
    let path = made.path.clone();
    let check = check(&state, school_id, run_id, made).await;
    let (status, message) = check.parts();
    match &check {
        Check::Failed(m) => tracing::error!(file = %path.display(), "backup check FAILED: {m}"),
        Check::Skipped(m) => tracing::warn!("backup check skipped: {m}"),
        Check::Verified(_) => tracing::info!(file = %path.display(), "backup checked"),
    }
    let mut c = state.pool.acquire().await?;
    Ok(repo::set_verification(&mut c, &state.hlc, actor, run_id, status, &message).await?)
}

/// Check a backup that was just written:
///
/// 1. the file on the disk is, byte for byte, what was written (a failing USB stick or a
///    full disk shows here);
/// 2. the records in it restore into an empty database of their own, and every table then
///    holds the number of records it held when the backup was made.
///
/// The second step works on the records as they were sealed, not on the sealed file: only
/// the backup password or the recovery key opens that, and neither is kept on this
/// computer. What is proven is that the contents are complete and restorable; that the
/// password opens the file is proven only by a restore.
///
/// Nobody waits for a check, and it is the heaviest thing a school's server does. So it is
/// the least urgent of the long jobs (ADR 0014): one check at a time, never while a backup
/// or an "Export everything" runs, in pieces with a rest after each. A backup that has been
/// overtaken by a newer one before its turn came is not checked: the newer one is.
async fn check(state: &AppState, school_id: Uuid, run_id: Uuid, made: Made) -> Check {
    let _one = state.background.one_check().await;
    // With the turn in hand no backup is being made: what is newest now stays newest, and
    // the file is still the one this backup wrote, until the first pause.
    let mut turn = state.background.turn().await;
    let newest = match state.pool.acquire().await {
        Ok(mut c) => repo::last_ok_run(&mut c, school_id).await.ok().flatten(),
        Err(_) => None,
    };
    if newest.is_some_and(|newest| newest.id != run_id) {
        return Check::Skipped(
            "A newer backup was made before this one could be checked; that one is checked instead."
                .into(),
        );
    }
    if let Err(why) = file_matches(&made.path, &made.digest).await {
        return Check::Failed(why);
    }
    verify_in_turn(state, made.dump, made.counts, &mut turn).await
}

/// Is the file on the disk, byte for byte, what was written (by its SHA-256)?
pub async fn file_matches(path: &Path, digest: &[u8; 32]) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    match tokio::fs::read(path).await {
        Ok(bytes) if Sha256::digest(&bytes).as_slice() == digest => Ok(()),
        Ok(_) => Err(format!(
            "The file read back from {} is not what was written. The disk or USB drive may be failing: back up to another one.",
            path.parent().unwrap_or(path).display()
        )),
        Err(e) => Err(format!(
            "The backup file could not be read back ({e}). Back up again, to another folder or drive if this repeats."
        )),
    }
}

/// Restore the records of a backup (`dump`: compressed, as they were sealed) into a temporary
/// database and compare what arrives, table by table, with the counts taken when the
/// backup was made.
pub async fn verify_dump(
    state: AppState,
    dump: Vec<u8>,
    counts: std::collections::BTreeMap<String, i64>,
) -> Check {
    let state = state.for_background();
    let _one = state.background.one_check().await;
    let mut turn = state.background.turn().await;
    verify_in_turn(&state, dump, counts, &mut turn).await
}

async fn verify_in_turn(
    state: &AppState,
    dump: Vec<u8>,
    counts: std::collections::BTreeMap<String, i64>,
    turn: &mut Turn,
) -> Check {
    match restore_into_scratch(state, dump, turn).await {
        Ok(found) => {
            let wrong: Vec<String> = counts
                .iter()
                .filter(|(table, n)| found.get(*table) != Some(n))
                .map(|(table, n)| {
                    format!("{table}: {} of {n}", found.get(table).copied().unwrap_or(0))
                })
                .collect();
            if wrong.is_empty() {
                Check::Verified(format!(
                    "Restored into a temporary database and counted: all {} records are there.",
                    counts.values().sum::<i64>()
                ))
            } else {
                Check::Failed(format!(
                    "Restored into a temporary database, but some records are missing ({}). Do not rely on this backup; back up again.",
                    wrong.join(", ")
                ))
            }
        }
        Err(Scratch::NotAllowed(e)) => Check::Skipped(format!(
            "The file was read back and is intact. It could not be test-restored: the database account may not create a temporary database ({e})."
        )),
        Err(Scratch::Failed(e)) => Check::Failed(format!(
            "The backup could not be restored into a temporary database ({e}). Do not rely on it; back up again."
        )),
    }
}

enum Scratch {
    /// This database account cannot create databases (a school on its own PostgreSQL).
    NotAllowed(String),
    Failed(String),
}

/// What the temporary database's connection is told first. PostgreSQL has no priority to
/// give a connection; these are the settings that keep a test restore out of the way of
/// the school's own work:
///
/// - nothing it commits waits for the disk (and makes no other commit wait with it): the
///   temporary database is thrown away, and losing it in a power cut loses nothing;
/// - no helper processes: it never uses more than one processor.
const OUT_OF_THE_WAY: &str = "SET synchronous_commit = off; \
     SET max_parallel_workers_per_gather = 0; \
     SET max_parallel_maintenance_workers = 0";

/// Restore a compressed dump into a new, empty database next to the school's, count what
/// arrived, and remove the database again whatever happened.
///
/// Holds the turn while it works and gives way after every piece (`Turn::give_way`): a
/// megabyte of records, the making of the tables, the counting. Its connection to the
/// school's own database (to make and remove the temporary one) is a background connection
/// and is given back in between.
async fn restore_into_scratch(
    state: &AppState,
    dump: Vec<u8>,
    turn: &mut Turn,
) -> Result<std::collections::BTreeMap<String, i64>, Scratch> {
    use sqlx::ConnectOptions;
    fn failed(e: sqlx::Error) -> Scratch {
        Scratch::Failed(e.to_string())
    }
    let (name, quoted) = {
        let mut admin = state.pool.acquire().await.map_err(failed)?;
        // Named after this database, so two schools on one server never touch each other's.
        let home: String = sqlx::query_scalar("SELECT current_database()::text")
            .fetch_one(&mut *admin)
            .await
            .map_err(failed)?;
        let prefix = format!("{}_check_", home.chars().take(40).collect::<String>());
        // One left behind by a check that was cut short (power cut, forced stop). Never a
        // running one: there is one check at a time (`Background::one_check`).
        let old: Vec<String> =
            sqlx::query_scalar("SELECT datname::text FROM pg_database WHERE datname LIKE $1")
                .bind(format!("{}%", prefix.replace('_', "\\_")))
                .fetch_all(&mut *admin)
                .await
                .map_err(failed)?;
        for name in old {
            let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)",
                name.replace('"', "\"\"")
            )))
            .execute(&mut *admin)
            .await;
        }
        let name = format!("{prefix}{}", Uuid::now_v7().simple());
        let quoted = format!("\"{}\"", name.replace('"', "\"\""));
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {quoted}")))
            .execute(&mut *admin)
            .await
            .map_err(
                |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                    Some("42501") => Scratch::NotAllowed(e.to_string()),
                    _ => Scratch::Failed(e.to_string()),
                },
            )?;
        (name, quoted)
    };
    let options = (*state.pool.connect_options())
        .clone()
        .database(&name)
        .application_name("madrasa backup check");
    let result = async {
        turn.give_way().await;
        let mut c = options.connect().await.map_err(failed)?;
        sqlx::raw_sql(OUT_OF_THE_WAY)
            .execute(&mut c)
            .await
            .map_err(failed)?;
        madrasa_db::MIGRATOR
            .run(&mut c)
            .await
            .map_err(|e| Scratch::Failed(e.to_string()))?;
        turn.give_way().await;
        let mut tx = sqlx::Connection::begin(&mut c).await.map_err(failed)?;
        repo::restore_paced(&mut tx, archive::decompressor(&dump), turn)
            .await
            .map_err(|e| Scratch::Failed(e.to_string()))?;
        tx.commit().await.map_err(failed)?;
        turn.give_way().await;
        let counts = repo::table_counts(&mut c)
            .await
            .map_err(|e| Scratch::Failed(e.to_string()))?;
        let _ = c.close().await;
        Ok(counts)
    }
    .await;
    if let Ok(mut admin) = state.pool.acquire().await {
        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS {quoted} WITH (FORCE)"
        )))
        .execute(&mut *admin)
        .await;
    }
    result
}

async fn produce(
    state: &AppState,
    c: &mut sqlx::PgConnection,
    school_id: Uuid,
) -> Result<Made, ApiError> {
    let settings = load_settings(c, school_id).await?;
    let set = key_set(c, school_id).await?;
    if set.public_key.is_none() {
        return Err(ApiError::conflict(
            archive::ArchiveError::NoPublicKey.to_string(),
        ));
    }
    let school = schools::get(c, school_id).await?;
    let now = Utc::now();
    let meta = archive::BackupMeta {
        created_at: now,
        app_version: state.version.to_string(),
        school_id,
        school_name: school.name.clone(),
        school_code: school.code.clone(),
        migrations: repo::migration_versions(c).await?,
        counts: Default::default(),
    };
    // The records go from the database straight into the compressor, a few megabytes at a
    // time: a big school's backup needs no more memory than a small one's. The counts are
    // taken in the same snapshot as the records, so the two always agree.
    let mut compressor = archive::Compressor::new();
    let counts = repo::dump_into(c, &mut compressor).await?;
    let dump = compressor
        .finish()
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    let mut meta = meta;
    meta.counts = repo::COUNTED_TABLES
        .iter()
        .map(|t| ((*t).to_string(), counts.get(*t).copied().unwrap_or(0)))
        .collect();
    let (bytes, dump) = tokio::task::spawn_blocking(move || {
        archive::seal_compressed(&meta, &set, &dump).map(|sealed| (sealed, dump))
    })
    .await
    .map_err(|_| ApiError::internal())?
    .map_err(|e| ApiError::conflict(e.to_string()))?;
    let digest: [u8; 32] = {
        use sha2::{Digest, Sha256};
        Sha256::digest(&bytes).into()
    };
    let dir = settings.directory();
    make_folder(&dir).map_err(|e| {
        ApiError::conflict(format!(
            "The backup folder cannot be used ({}): {e}",
            dir.display()
        ))
    })?;
    let path = dir.join(archive::file_name(&school.code, now));
    let tmp = path.with_extension("tmp");
    // Inside Madrasa's own data folder a backup is private like everything else there. In a
    // folder the school chose (a USB drive, a shared folder) it keeps that folder's rules:
    // the file is sealed, and someone else may be meant to collect it.
    let own_folder = in_own_folder(&dir);
    let write = |tmp: &std::path::Path| {
        if own_folder {
            crate::private::write_private(tmp, &bytes)
        } else {
            std::fs::write(tmp, &bytes)
        }
    };
    write(&tmp)
        .and_then(|_| std::fs::rename(&tmp, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            ApiError::conflict(format!(
                "The backup could not be written to {}: {e}",
                dir.display()
            ))
        })?;
    prune(&dir, settings.keep as usize);
    Ok(Made {
        path,
        size: bytes.len() as i64,
        dump,
        counts,
        digest,
    })
}

/// Remove the oldest Madrasa backup files beyond `keep`.
fn prune(dir: &Path, keep: usize) {
    let mut files = list_files(dir);
    files.sort_by_key(|f| std::cmp::Reverse(f.modified));
    for f in files.into_iter().skip(keep.max(1)) {
        let _ = std::fs::remove_file(&f.path);
    }
}

/// Mirrored by `BackupFile` in the UI.
#[derive(Debug, Clone, Serialize)]
pub struct BackupFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: DateTime<Utc>,
}

fn list_files(dir: &Path) -> Vec<BackupFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let path = e.path();
        let is_backup = path.extension().is_some_and(|x| x == archive::EXTENSION)
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("madrasa-"));
        if !is_backup {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        out.push(BackupFile {
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string(),
            path: path.display().to_string(),
            size: md.len(),
            modified: md
                .modified()
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(|_| Utc::now()),
        });
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.modified));
    out
}

pub fn files_in(settings: &BackupSettings) -> Vec<BackupFile> {
    list_files(&settings.directory())
}

// ---- preview and restore ------------------------------------------------------------------

/// Mirrored by `RestorePreview` in the UI.
#[derive(Debug, Serialize)]
pub struct RestorePreview {
    pub path: String,
    pub size: u64,
    pub meta: archive::BackupMeta,
    /// The backup was made with the schema this version runs.
    pub schema_matches: bool,
    pub current_counts: std::collections::BTreeMap<String, i64>,
    /// The school is joined to this school network now: restoring needs a confirmation.
    pub network: Option<String>,
}

fn read_file(path: &str) -> Result<Vec<u8>, ApiError> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err(ApiError::validation(
            "Give the full path of the backup file.",
        ));
    }
    std::fs::read(p)
        .map_err(|e| ApiError::validation(format!("The backup file cannot be read: {e}")))
}

fn archive_error(e: archive::ArchiveError) -> ApiError {
    use archive::ArchiveError::*;
    match e {
        NotABackup | Tampered => ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "backup_invalid",
            e.to_string(),
        ),
        WrongKey => ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "backup_secret_invalid",
            e.to_string(),
        ),
        NoPublicKey | Encrypt => ApiError::conflict(e.to_string()),
    }
}

pub async fn preview(state: &AppState, path: &str) -> Result<RestorePreview, ApiError> {
    let bytes = read_file(path)?;
    let (meta, _) = archive::read_meta(&bytes).map_err(archive_error)?;
    let mut c = state.pool.acquire().await?;
    let current = repo::migration_versions(&mut c).await?;
    let network = joined_network(&mut c).await?.map(|(_, link)| link.hub_name);
    Ok(RestorePreview {
        path: path.to_string(),
        size: bytes.len() as u64,
        schema_matches: current == meta.migrations,
        meta,
        current_counts: repo::record_counts(&mut c).await?,
        network,
    })
}

/// The school and its hub link, when it is joined to a school network now.
async fn joined_network(
    conn: &mut sqlx::PgConnection,
) -> Result<Option<(Uuid, nexus_link::Link)>, ApiError> {
    let Some(school) = schools::current(&mut *conn).await? else {
        return Ok(None);
    };
    Ok(nexus_link::get(conn, school.id)
        .await?
        .filter(nexus_link::Link::is_active)
        .map(|link| (school.id, link)))
}

/// Said before a restore while joined, and returned by the API when it was not confirmed.
pub const RESTORE_WHILE_JOINED: &str = "This school is joined to a network. Restoring an older backup will make your data differ from head office's copy. Madrasa will ask head office to reset its copy.";

/// Mirrored by `RestoreResult` in the UI.
#[derive(Debug, Serialize)]
pub struct RestoreResult {
    pub tables: usize,
    pub rows: u64,
    pub meta: archive::BackupMeta,
    /// Sessions were restored from the backup too; everyone must log in again.
    pub relogin: bool,
    /// The school is joined to a network: head office will be asked to reset its copy at the
    /// next sync. Its name.
    pub network: Option<String>,
}

pub async fn restore(
    state: &AppState,
    actor: Actor,
    path: &str,
    secret: &Secret,
    network_confirmed: bool,
) -> Result<RestoreResult, ApiError> {
    // No sync round may run while the records are being replaced.
    let _sync = state.nexus_sync.lock().await;
    {
        let mut c = state.pool.acquire().await?;
        if joined_network(&mut c).await?.is_some() && !network_confirmed {
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                "restore_while_joined",
                RESTORE_WHILE_JOINED,
            ));
        }
    }
    let bytes = read_file(path)?;
    let (_, set) = archive::read_meta(&bytes).map_err(archive_error)?;
    let dek = match secret.unlock(&set) {
        Ok(d) => d,
        Err(e) => {
            audit_failed_secret(state, actor, "restore").await;
            return Err(e);
        }
    };
    let opened = tokio::task::spawn_blocking(move || archive::open(&bytes, &dek))
        .await
        .map_err(|_| ApiError::internal())?;
    let (meta, dump) = match opened {
        Ok(v) => v,
        Err(archive::ArchiveError::WrongKey) => {
            audit_failed_secret(state, actor, "restore").await;
            return Err(archive_error(archive::ArchiveError::WrongKey));
        }
        Err(e) => return Err(archive_error(e)),
    };
    let mut c = state.pool.acquire().await?;
    let current = repo::migration_versions(&mut c).await?;
    repo::check_schema(&current, &meta.migrations)?;
    let mut tx = c.begin().await?;
    // The link to a hub as it is now, with its key in clear (it is sealed again after the
    // restore, with whatever instance key the restored records hold).
    let before = match joined_network(&mut tx).await? {
        Some((school, link)) => {
            let token = nexus_link::token(&mut tx, &state.hlc, school).await?;
            Some((school, link, token))
        }
        None => None,
    };
    if let Some((school, link, _)) = &before {
        if meta.school_id != *school {
            return Err(ApiError::conflict(format!(
                "This backup is of another school ({}). This school is joined to {}; leave the network before restoring another school's backup.",
                meta.school_name, link.hub_name
            )));
        }
    }
    let report = repo::restore_in(&mut tx, &dump).await?;
    let network = relink_after_restore(state, &mut tx, actor, before, meta.created_at).await?;
    audit::record(
        &mut tx,
        &state.hlc,
        actor,
        audit::Action::Restore,
        "restore",
        None,
        None,
        Some(serde_json::json!({
            "file": path, "backup_created_at": meta.created_at, "school": meta.school_name,
            "tables": report.tables, "rows": report.rows, "network": network,
        })),
    )
    .await?;
    tx.commit().await?;
    drop(c);
    let _ = state.reload_edition().await;
    if network.is_some() {
        // Tell head office as soon as possible.
        state.wake_nexus_sync();
    }
    Ok(RestoreResult {
        tables: report.tables,
        rows: report.rows,
        meta,
        relogin: true,
        network,
    })
}

/// After the records were replaced: what about the school's hub?
///
/// A backup holds the hub link and the record of what was already sent as they were when
/// it was made. Taken as they are, the school would believe everything was sent while head
/// office holds records the school no longer has, and new records would clash with them
/// (the same student numbers, issued again) and wait at the hub for ever.
///
/// So: the link as it was just before the restore wins (or the backup's, on an install that
/// was not joined but whose backup was); what was waiting to be sent or applied is
/// forgotten; every record is queued to be sent again; and the link is marked restored, so
/// that the next sync first asks head office to set its copy aside and start afresh. Not
/// joined either way: sync is switched off. Returns the network's name when joined.
async fn relink_after_restore(
    state: &AppState,
    tx: &mut sqlx::PgConnection,
    actor: Actor,
    before: Option<(Uuid, nexus_link::Link, Option<String>)>,
    backup_created_at: DateTime<Utc>,
) -> Result<Option<String>, ApiError> {
    let Some(school) = schools::current(&mut *tx).await? else {
        return Ok(None);
    };
    let chosen = match before {
        Some((_, link, token)) => Some((link, token)),
        None => match nexus_link::get(&mut *tx, school.id)
            .await?
            .filter(nexus_link::Link::is_active)
        {
            Some(link) => {
                let token = nexus_link::token(&mut *tx, &state.hlc, school.id).await?;
                Some((link, token))
            }
            None => None,
        },
    };
    let Some((mut link, token)) = chosen else {
        if sync::state(&mut *tx).await?.is_some_and(|s| s.enabled)
            || sync::triggers_installed(&mut *tx).await? > 0
        {
            sync::disable(&mut *tx).await?;
        }
        return Ok(None);
    };
    sync::disable(&mut *tx).await?;
    sync::enable(&mut *tx, school.id, Origin::School).await?;
    nexus_link::set_token(&mut *tx, &state.hlc, actor, school.id, token.as_deref()).await?;
    link.restored = Some(nexus_link::Restored {
        at: Utc::now(),
        backup_created_at: Some(backup_created_at),
        hub_reset_at: None,
        archive: None,
    });
    nexus_link::set(&mut *tx, &state.hlc, actor, school.id, &link).await?;
    let queued = sync::queue_snapshot(&mut *tx).await?;
    audit::record(
        &mut *tx,
        &state.hlc,
        actor,
        audit::Action::Update,
        "nexus_link",
        None,
        None,
        Some(serde_json::json!({
            "restored": true, "network": link.hub_name, "backup_created_at": backup_created_at,
            "queued": queued,
            "note": "head office will be asked to set its copy aside and start afresh at the next sync",
        })),
    )
    .await?;
    tracing::info!(
        queued,
        "restored while joined; head office will be asked to reset its copy"
    );
    Ok(Some(link.hub_name))
}

// ---- status and scheduler -----------------------------------------------------------------

/// Mirrored by `BackupStatus` in the UI.
#[derive(Debug, Serialize)]
pub struct BackupStatus {
    pub last_backup_at: Option<DateTime<Utc>>,
    pub last_backup_file: Option<String>,
    /// No backup has ever succeeded on this install.
    pub never: bool,
    /// A backup is overdue: the last one is older than two days, or none has ever been
    /// made although the school was set up more than two days ago. A brand-new install is
    /// not overdue; it just has no backup yet.
    pub stale: bool,
    pub enabled: bool,
    pub time: String,
    pub directory: String,
    pub unattended_ready: bool,
    /// Why the most recent backup failed, when it did. While this is set the school's
    /// newest records are not backed up.
    pub last_error: Option<String>,
    /// When that failed backup was tried.
    pub last_failed_at: Option<DateTime<Utc>>,
    /// The check of the last good backup: `verified`, `failed`, `skipped`, or nothing while
    /// it is still being made (or for a backup from before checks existed).
    pub check: Option<String>,
    pub check_message: Option<String>,
}

/// More than two days have passed since `since` (the last backup, or the school's set-up).
fn overdue(since: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    now - since > chrono::Duration::hours(STALE_AFTER_HOURS)
}

pub async fn status(
    conn: &mut sqlx::PgConnection,
    school_id: Uuid,
) -> Result<BackupStatus, ApiError> {
    let s = load_settings(conn, school_id).await?;
    let last = repo::last_ok_run(conn, school_id).await?;
    let recent = repo::recent_runs(conn, school_id, 1).await?;
    let last_at = last.as_ref().and_then(|r| r.finished_at);
    let stale = match last_at {
        Some(at) => overdue(at, Utc::now()),
        // Never backed up: overdue only once the school has existed long enough for a
        // nightly backup to have been due.
        None => {
            let set_up: Option<DateTime<Utc>> =
                sqlx::query_scalar("SELECT created_at FROM schools WHERE id = $1")
                    .bind(school_id)
                    .fetch_optional(&mut *conn)
                    .await?;
            set_up.is_none_or(|at| overdue(at, Utc::now()))
        }
    };
    let failed = recent.first().filter(|r| r.status == "failed");
    Ok(BackupStatus {
        never: last_at.is_none(),
        last_backup_at: last_at,
        last_failed_at: failed.and_then(|r| r.finished_at.or(Some(r.started_at))),
        check: last.as_ref().and_then(|r| r.verify_status.clone()),
        check_message: last.as_ref().and_then(|r| r.verify_message.clone()),
        last_backup_file: last.and_then(|r| r.file_path),
        stale,
        enabled: s.enabled,
        time: s.time.clone(),
        directory: s.directory().display().to_string(),
        unattended_ready: can_run_unattended(conn, school_id).await.unwrap_or(false),
        last_error: recent
            .first()
            .filter(|r| r.status == "failed")
            .and_then(|r| r.error.clone()),
    })
}

/// Is a scheduled backup due: enabled, past today's time, and none succeeded today.
pub fn is_due(s: &BackupSettings, last_ok: Option<DateTime<Utc>>, now: DateTime<Local>) -> bool {
    if !s.enabled {
        return false;
    }
    let Ok(time) = s.validate() else {
        return false;
    };
    if now.time() < time {
        return false;
    }
    match last_ok {
        Some(at) => at.with_timezone(&Local).date_naive() < now.date_naive(),
        None => true,
    }
}

/// Background task: once a minute, run the scheduled backup when it is due. A failed attempt
/// is retried after an hour, not every minute.
pub fn spawn_scheduler(state: AppState) {
    // A timer's work is background work: it takes no connection from the requests.
    let state = state.for_background();
    tokio::spawn(async move {
        let mut last_failure: Option<DateTime<Utc>> = None;
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            if let Err(e) = tick(&state, &mut last_failure).await {
                tracing::warn!(error = %e, "scheduled backup check failed");
            }
        }
    });
}

async fn tick(state: &AppState, last_failure: &mut Option<DateTime<Utc>>) -> anyhow::Result<()> {
    let mut c = state.pool.acquire().await?;
    let _ = repo::fail_stale_runs(&mut c, &state.hlc).await;
    let Some(school) = schools::current(&mut c).await? else {
        return Ok(());
    };
    let s = load_settings(&mut c, school.id).await?;
    let last_ok = repo::last_ok_run(&mut c, school.id)
        .await?
        .and_then(|r| r.finished_at);
    if !is_due(&s, last_ok, Local::now()) {
        return Ok(());
    }
    if let Some(f) = *last_failure {
        if Utc::now() - f < chrono::Duration::hours(1) {
            return Ok(());
        }
    }
    if !can_run_unattended(&mut c, school.id).await? {
        tracing::warn!(
            "scheduled backup skipped: backup password has not been entered on this installation"
        );
        *last_failure = Some(Utc::now());
        return Ok(());
    }
    drop(c);
    match run_backup(state, Actor::system_for(school.id), school.id, "scheduled").await {
        Ok(run) => {
            tracing::info!(file = ?run.file_path, "scheduled backup written");
            *last_failure = None;
        }
        Err(e) => {
            tracing::warn!(error = %e, "scheduled backup failed");
            *last_failure = Some(Utc::now());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn due_when_past_time_and_not_done_today() {
        let s = BackupSettings::default(); // 02:00, enabled
        let today_0300 = Local.with_ymd_and_hms(2026, 10, 30, 3, 0, 0).unwrap();
        let today_0100 = Local.with_ymd_and_hms(2026, 10, 30, 1, 0, 0).unwrap();
        assert!(is_due(&s, None, today_0300));
        assert!(!is_due(&s, None, today_0100), "before the scheduled time");
        let yesterday = Local
            .with_ymd_and_hms(2026, 10, 29, 2, 5, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert!(is_due(&s, Some(yesterday), today_0300));
        let earlier_today = Local
            .with_ymd_and_hms(2026, 10, 30, 2, 5, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert!(!is_due(&s, Some(earlier_today), today_0300));
        let off = BackupSettings {
            enabled: false,
            ..BackupSettings::default()
        };
        assert!(!is_due(&off, None, today_0300));
        let bad = BackupSettings {
            time: "25:99".into(),
            ..BackupSettings::default()
        };
        assert!(bad.validate().is_err());
        assert!(!is_due(&bad, None, today_0300));
    }

    /// Found testing v0.5.1 on a fresh install: the backup file was private but the folder
    /// Madrasa made for it inside its data folder was open to other accounts.
    #[test]
    fn the_backup_folder_inside_the_data_folder_is_private_and_a_chosen_one_is_left_alone() {
        let base = std::env::temp_dir().join(format!("madrasa-bk-{}", uuid::Uuid::now_v7()));
        let own = base.join("data").join("backups");
        super::make_folder_as(&own, true).unwrap();
        let chosen = base.join("usb").join("School Backups");
        super::make_folder_as(&chosen, false).unwrap();
        assert!(own.is_dir() && chosen.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &std::path::Path| p.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&own), 0o700);
            // Whatever the system gives a new folder (the school's own choice of place).
            let plain = base.join("plain");
            std::fs::create_dir_all(&plain).unwrap();
            assert_eq!(mode(&chosen), mode(&plain));
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
