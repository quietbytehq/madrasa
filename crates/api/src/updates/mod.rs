//! In-app updates, the part that belongs to the PC holding the school's records (ADR 0015).
//!
//! The package, its signature and the installer are the desktop shell's business. What is
//! here is what must be true around the records before a new program may touch them, and
//! what is said afterwards:
//!
//! - who may install an update (`updates.manage`, asked by the shell before every step);
//! - whether Madrasa looks for updates by itself (a school setting, on by default);
//! - the backup made **and checked** before anything is replaced: without the check's
//!   "verified" the update is refused ([`prepare`]);
//! - the journal of the attempt ([`journal`]), and its outcome in the audit log
//!   ([`record_outcome`]).
//!
//! The copy of the database that a failed migration is put back from is made at the new
//! program's start, in `crate::bootstrap` with `madrasa_db::guard`.

pub mod journal;

use crate::auth::CurrentUser;
use crate::{ApiError, AppState, VERSION};
use chrono::Utc;
use journal::{Attempt, BackupRef, Ended, How, Stage, Who};
use madrasa_core::update::Version;
use madrasa_db::audit::{self, Action};
use madrasa_db::models::BackupRun;
use madrasa_db::{settings, Actor};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;
use uuid::Uuid;

/// The school setting: does Madrasa look for a new version once a day by itself?
pub const KEY_DAILY_CHECK: &str = "updates.daily_check";
/// The trigger recorded with a backup made for an update.
pub const TRIGGER: &str = "pre_update";
/// The audit log's entity for an update of the program.
pub const ENTITY: &str = "program";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSettings {
    /// Look for a new version once a day. Nothing is installed without a person saying so.
    pub daily_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { daily_check: true }
    }
}

pub async fn load_settings(
    conn: &mut sqlx::PgConnection,
    school_id: Uuid,
) -> Result<UpdateSettings, ApiError> {
    let stored = settings::get(conn, Some(school_id), KEY_DAILY_CHECK).await?;
    Ok(UpdateSettings {
        daily_check: stored
            .and_then(|v| v.as_bool())
            .unwrap_or(UpdateSettings::default().daily_check),
    })
}

/// Saved through the settings table, which writes the change to the audit log.
pub async fn save_settings(
    state: &AppState,
    actor: Actor,
    school_id: Uuid,
    new: UpdateSettings,
) -> Result<UpdateSettings, ApiError> {
    let mut c = state.pool.acquire().await?;
    settings::set(
        &mut c,
        &state.hlc,
        actor,
        Some(school_id),
        KEY_DAILY_CHECK,
        json!(new.daily_check),
    )
    .await?;
    Ok(new)
}

/// What anyone may know, signed in or not: whether this school's PCs look for a new
/// version by themselves. The desktop shell asks it for its daily timer, on a client PC
/// through the proxy; nothing here says which version runs or lets anything be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub daily_check: bool,
}

/// The policy of the school in this database; the default before a school exists.
pub async fn policy(conn: &mut sqlx::PgConnection) -> Result<Policy, ApiError> {
    let daily_check = match madrasa_db::schools::current(conn).await? {
        Some(school) => load_settings(conn, school.id).await?.daily_check,
        None => UpdateSettings::default().daily_check,
    };
    Ok(Policy { daily_check })
}

/// What the shell is told when it asks whether this person may install updates.
#[derive(Debug, Clone, Serialize)]
pub struct Permit {
    pub may_install: bool,
    /// The person the session belongs to: written into the journal with what they choose.
    pub who: Who,
    /// The version of the program that holds the records (on a client PC: its server's).
    pub version: &'static str,
    pub daily_check: bool,
    /// Backups can be made without a person typing the backup password, which an update
    /// needs: it makes one by itself.
    pub backup_ready: bool,
}

/// Head office's hub beside a version this school is about to install (ADR 0015 §4). A
/// hub refuses records from a school whose layout is newer than its own, so a hub that is
/// behind is updated first; the school is told before it installs, and decides.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HubBeside {
    /// The hub's name and version, when this school has joined one and it answered.
    pub name: Option<String>,
    pub version: Option<String>,
    /// The hub is known to run an older version than the one asked about.
    pub older: bool,
}

/// The rule, apart from the asking.
pub fn hub_beside(hub: Option<(String, String)>, to: &str) -> HubBeside {
    let Some((name, version)) = hub else {
        return HubBeside {
            name: None,
            version: None,
            older: false,
        };
    };
    let older = match (Version::parse(to), Version::parse(&version)) {
        (Some(to), Some(hub)) => to.is_newer_than(&hub),
        _ => false,
    };
    HubBeside {
        name: Some(name),
        version: Some(version),
        older,
    }
}

/// An update asked for through the app.
#[derive(Debug, Clone, Deserialize)]
pub struct Prepare {
    /// The version about to be installed, as the verified package states it.
    pub to: String,
    /// `in_app` or `file`.
    pub how: How,
}

/// The update may go ahead: the backup is made and checked.
#[derive(Debug, Clone, Serialize)]
pub struct Prepared {
    pub attempt: Uuid,
    pub from: &'static str,
    pub to: String,
    pub backup: BackupRun,
}

/// Is this backup good enough to update on? Only one that was written **and** whose check
/// said "verified". A check that failed, was skipped, or has not been made is a refusal,
/// in words that say which.
pub fn checked(run: &BackupRun) -> Result<BackupRef, String> {
    if run.status != "ok" {
        return Err(format!(
            "The backup could not be made: {}",
            run.error.as_deref().unwrap_or("no reason was recorded")
        ));
    }
    let said = run.verify_message.as_deref().unwrap_or_default();
    match run.verify_status.as_deref() {
        Some("verified") => match &run.file_path {
            Some(file) => Ok(BackupRef {
                run_id: run.id,
                file: file.clone(),
            }),
            None => Err("The backup has no file.".into()),
        },
        Some("failed") => Err(format!("The backup was made but its check failed. {said}")),
        Some("skipped") => Err(format!(
            "The backup was made but could not be checked. {said}"
        )),
        _ => Err("The backup was made but has not been checked.".into()),
    }
}

/// The version asked for must be one this PC may move to: a newer number than its own.
fn newer(to: &str) -> Result<Version, ApiError> {
    let wanted = Version::parse(to)
        .ok_or_else(|| ApiError::validation(format!("\"{to}\" is not a version of Madrasa.")))?;
    let running = Version::parse(VERSION).ok_or_else(ApiError::internal)?;
    if !wanted.is_newer_than(&running) {
        return Err(ApiError::conflict(format!(
            "Version {wanted} is not newer than the version in use, {running}."
        )));
    }
    Ok(wanted)
}

/// Before the program is replaced: make a backup, wait for its check, and go on only when
/// the check says "verified". Writes the attempt to the journal and to the audit log.
///
/// Called on the PC that holds the records. A client PC has none and asks for no backup.
pub async fn prepare(
    state: &AppState,
    user: &CurrentUser,
    ask: Prepare,
) -> Result<Prepared, ApiError> {
    let who = Who {
        user_id: user.user.id,
        name: user.user.full_name.clone(),
    };
    prepare_for(state, who, user.user.school_id, ask).await
}

/// [`prepare`] for an update that a person chose earlier to have installed in the night:
/// nobody is signed in at that hour, so there is no session to ask with. The desktop shell
/// calls this in its own process (it is not a route). The choice is not taken on trust:
/// the person must still exist, still be active, and still hold `updates.manage` now.
pub async fn prepare_planned(
    state: &AppState,
    chosen_by: Uuid,
    ask: Prepare,
) -> Result<Prepared, ApiError> {
    let mut c = state.pool.acquire().await?;
    let gone = || {
        ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            "The person who planned this update can no longer install updates. Someone \
             who may has to choose again.",
        )
    };
    let user = match madrasa_db::users::get(&mut c, chosen_by).await {
        Ok(user) if user.is_active && user.deleted_at.is_none() => user,
        Ok(_) | Err(madrasa_db::DbError::NotFound(_)) => return Err(gone()),
        Err(e) => return Err(e.into()),
    };
    let codes = madrasa_db::roles::permission_codes_for_user(&mut c, user.id).await?;
    let held =
        madrasa_core::permissions::PermissionSet::from_codes(codes.iter().map(String::as_str));
    if !held.contains(madrasa_core::permissions::Permission::UpdatesManage) {
        return Err(gone());
    }
    drop(c);
    let who = Who {
        user_id: user.id,
        name: user.full_name.clone(),
    };
    prepare_for(state, who, user.school_id, ask).await
}

async fn prepare_for(
    state: &AppState,
    who: Who,
    school_id: Uuid,
    ask: Prepare,
) -> Result<Prepared, ApiError> {
    if ask.how == How::ByHand {
        return Err(ApiError::validation(
            "An update asked for through the app is \"in_app\" or \"file\".",
        ));
    }
    let to = newer(&ask.to)?;
    let actor = Actor::user(who.user_id, school_id);
    {
        let mut c = state.pool.acquire().await?;
        if !crate::backup::can_run_unattended(&mut c, school_id).await? {
            return Err(ApiError::conflict(
                "Madrasa makes a backup by itself before it updates, and this school's \
                 backups still ask for the backup password each time. Open Backup, type the \
                 backup password once, and then update.",
            ));
        }
    }
    {
        // The way back from a failed update is a copy of the records made at the next
        // start (ADR 0015 §3). Where that copy cannot be made, the update is not begun.
        let mut c = state.pool.acquire().await?;
        if !madrasa_db::guard::may_copy(&mut c).await? {
            return Err(ApiError::conflict(
                "Madrasa keeps a copy of the school's records while it updates, so that a \
                 failed update can be undone, and the account it uses on this database \
                 server may not create a database. Ask whoever keeps the database server to \
                 allow it, or update by running the new installer. Madrasa was not updated \
                 and nothing was changed.",
            ));
        }
    }
    let folder = state.updates.as_ref().clone();
    let attempt = Attempt {
        id: Uuid::now_v7(),
        from: VERSION.to_string(),
        to: Some(to.to_string()),
        how: ask.how,
        by: Some(who),
        school_id: Some(school_id),
        started_at: Utc::now(),
        backup: None,
        stage: Stage::BackingUp,
        kept_program: None,
    };
    let id = attempt.id;
    journal::update(&folder, |j| j.begin(attempt));

    let refuse = |reason: String| {
        journal::update(&folder, |j| {
            j.backup_refused(reason.clone(), VERSION, Utc::now())
        });
        reason
    };
    let run = match crate::backup::run_backup(state, actor, school_id, TRIGGER).await {
        Ok(run) => run,
        Err(e) => {
            let reason = refuse(format!("The backup could not be made: {}", e.message));
            record_outcome(state, &folder).await;
            return Err(ApiError::conflict(format!(
                "{reason} Madrasa was not updated and nothing was changed."
            )));
        }
    };
    let backup = match checked(&run) {
        Ok(backup) => backup,
        Err(reason) => {
            let reason = refuse(reason);
            record_outcome(state, &folder).await;
            return Err(ApiError::conflict(format!(
                "{reason} Madrasa was not updated and nothing was changed."
            )));
        }
    };
    journal::update(&folder, |j| j.prepared(backup.clone()));
    let mut c = state.pool.acquire().await?;
    audit::record(
        &mut c,
        &state.hlc,
        actor,
        Action::ProgramUpdate,
        ENTITY,
        Some(id),
        Some(json!({ "version": VERSION })),
        Some(json!({
            "version": to.to_string(),
            "result": "started",
            "how": ask.how,
            "backup_run": backup.run_id,
            "backup_file": backup.file,
        })),
    )
    .await?;
    Ok(Prepared {
        attempt: id,
        from: VERSION,
        to: to.to_string(),
        backup: run,
    })
}

/// Write the journal's outcome into the audit log, once. Called when the service has come
/// up (by whichever version did), and after a refusal. An outcome that cannot be written
/// now is tried again at the next start.
pub async fn record_outcome(state: &AppState, folder: &Path) {
    let journal = journal::load(folder);
    let Some(ended) = journal.to_record() else {
        return;
    };
    match write_outcome(state, ended).await {
        Ok(true) => {
            journal::update(folder, |j| j.recorded());
        }
        // No school yet: nothing to record it against.
        Ok(false) => {}
        Err(e) => {
            tracing::warn!(error = %e.message, "the update's outcome is not in the audit log yet")
        }
    }
}

async fn write_outcome(state: &AppState, ended: &Ended) -> Result<bool, ApiError> {
    let mut c = state.pool.acquire().await?;
    let school_id = match ended.attempt.school_id {
        Some(id) => id,
        None => match madrasa_db::schools::current(&mut c).await? {
            Some(school) => school.id,
            None => return Ok(false),
        },
    };
    // The person who asked, when they still exist in these records (after records were put
    // back, they do: the copy was made after they asked).
    let by = match &ended.attempt.by {
        Some(who) => {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE id = $1")
                .bind(who.user_id)
                .fetch_optional(&mut *c)
                .await?
        }
        None => None,
    };
    let actor = Actor {
        user_id: by,
        school_id: Some(school_id),
    };
    tracing::info!(result = ?ended.result, "{}", ended.message());
    audit::record(
        &mut c,
        &state.hlc,
        actor,
        Action::ProgramUpdate,
        ENTITY,
        Some(ended.attempt.id),
        // An installer run by hand did not say which version it replaced.
        (!ended.attempt.from.is_empty()).then(|| json!({ "version": ended.attempt.from })),
        Some(json!({
            "version": ended.attempt.to,
            "result": ended.result,
            "reason": ended.reason,
            "how": ended.attempt.how,
            "running": ended.running,
            "records_as_before": ended.result.records_as_before(),
            "asked_by": ended.attempt.by.as_ref().map(|w| w.name.clone()),
            "backup_run": ended.attempt.backup.as_ref().map(|b| b.run_id),
            "at": ended.at,
        })),
    )
    .await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(status: &str, verify: Option<&str>) -> BackupRun {
        BackupRun {
            id: Uuid::now_v7(),
            school_id: Uuid::now_v7(),
            trigger: TRIGGER.into(),
            status: status.into(),
            started_at: Utc::now(),
            finished_at: Some(Utc::now()),
            file_path: Some("/backups/a.mbk".into()),
            file_size: Some(1024),
            error: (status != "ok").then(|| "The folder cannot be written to.".into()),
            verify_status: verify.map(str::to_string),
            verify_message: verify.map(|v| format!("The check said {v}.")),
            verified_at: None,
        }
    }

    #[test]
    fn only_a_backup_whose_check_said_verified_lets_an_update_go_on() {
        let good = run("ok", Some("verified"));
        let backup = checked(&good).expect("verified");
        assert_eq!(
            (backup.run_id, backup.file.as_str()),
            (good.id, "/backups/a.mbk")
        );

        let failed = checked(&run("ok", Some("failed"))).unwrap_err();
        assert!(failed.contains("its check failed") && failed.contains("The check said failed."));
        let skipped = checked(&run("ok", Some("skipped"))).unwrap_err();
        assert!(skipped.contains("could not be checked"), "{skipped}");
        let unchecked = checked(&run("ok", None)).unwrap_err();
        assert!(unchecked.contains("has not been checked"), "{unchecked}");
        let not_made = checked(&run("failed", None)).unwrap_err();
        assert!(
            not_made.contains("The folder cannot be written to."),
            "{not_made}"
        );
        // "Verified" with nothing on the disk is not a backup.
        let mut no_file = run("ok", Some("verified"));
        no_file.file_path = None;
        assert!(checked(&no_file).is_err());
        // An unknown word from a later version is not "verified".
        assert!(checked(&run("ok", Some("probably"))).is_err());
    }

    #[test]
    fn only_a_newer_number_may_be_asked_for() {
        let running = Version::parse(VERSION).unwrap();
        let next = format!("{}.{}.{}", running.major, running.minor, running.patch + 1);
        assert!(newer(&next).is_ok());
        assert!(newer(&format!("v{next}-alpha")).is_ok());
        // The same number under another label is the same version.
        let same = format!("{}-beta", running.number());
        assert_eq!(newer(&same).unwrap_err().code, "conflict");
        assert_eq!(newer("0.0.1").unwrap_err().code, "conflict");
        assert_eq!(newer("the newest").unwrap_err().code, "validation");
    }

    #[test]
    fn looking_for_updates_is_on_until_someone_turns_it_off() {
        assert!(UpdateSettings::default().daily_check);
    }
}
