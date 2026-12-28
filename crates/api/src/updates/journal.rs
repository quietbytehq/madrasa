//! The update journal (ADR 0015 §3): what is being attempted, by whom, how far it got, and
//! how the last attempt ended.
//!
//! One small file, `<data folder>/updates/journal.json`, read at every start. It decides
//! nothing about the records: whether a database is put back is decided by the copy
//! PostgreSQL holds (`madrasa_db::guard`). The journal is what lets Madrasa *say* what
//! happened, to the person in front of it and in the audit log, after a start that failed
//! or a night when the power went.
//!
//! Everything that changes the journal is a function without I/O on [`Journal`], so each
//! point an update can be cut at has a test. [`load`] and [`save`] are the only file access.

use chrono::{DateTime, Utc};
use madrasa_core::update::Version;
use madrasa_db::guard::{NotUpdated, Step};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const FOLDER: &str = "updates";
pub const FILE: &str = "journal.json";

/// How the new version came to this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Downloaded and installed from Settings → Updates.
    InApp,
    /// Installed from a file through Settings → Updates.
    File,
    /// An installer run by hand, or a package upgraded by the system: Madrasa was not
    /// asked, it found itself newer than the records.
    ByHand,
}

/// Who asked for the update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    pub user_id: Uuid,
    pub name: String,
}

/// The backup made and checked before the update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRef {
    pub run_id: Uuid,
    pub file: String,
}

/// How far an attempt has got. In order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// The backup is being made and checked.
    BackingUp,
    /// The backup is checked; nothing is replaced yet.
    Prepared,
    /// The installer has been handed the package.
    Installing,
    /// The new program is copying the database before it migrates.
    Copying,
    /// The migrations are running.
    Migrating,
    /// The migrations ran; the service is coming up.
    Migrated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attempt {
    pub id: Uuid,
    /// The version that was running when the update was asked for. Empty when not known
    /// (an installer run by hand).
    pub from: String,
    /// The version being installed.
    pub to: Option<String>,
    pub how: How,
    pub by: Option<Who>,
    pub school_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub backup: Option<BackupRef>,
    pub stage: Stage,
    /// Where the previous program was kept, for putting it back (the desktop shell's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_program: Option<String>,
}

/// How an attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndedAs {
    /// The new version runs and the records are migrated.
    Done,
    /// The program was never replaced (the installer was closed, or did not finish).
    NotInstalled,
    /// The backup could not be made, or its check did not say "verified": nothing was started.
    BackupRefused,
    /// The records could not be copied before migrating: nothing was changed.
    NoCopy,
    /// A migration failed, or the service did not come up: the records were put back.
    PutBack,
    /// The start was cut short (power, a crash): the records were put back by the next start.
    CutShort,
    /// A migration failed and the records could not be put back yet. The copy is kept and
    /// the next start puts it back.
    NotPutBack,
}

impl EndedAs {
    /// Whether the school's records are as they were before the attempt.
    pub fn records_as_before(self) -> bool {
        !matches!(self, EndedAs::Done | EndedAs::NotPutBack)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub attempt: Attempt,
    pub result: EndedAs,
    /// The technical reason, where there is one.
    pub reason: Option<String>,
    pub at: DateTime<Utc>,
    /// The version that was running when it ended.
    pub running: String,
    /// Written to the audit log.
    #[serde(default)]
    pub recorded: bool,
    /// Read by someone who may install updates.
    #[serde(default)]
    pub seen: bool,
}

impl Ended {
    /// What happened and how things stand, in plain words. (The window shows its own
    /// translation, by `result`; this is for the log and for a start that cannot go on.)
    pub fn message(&self) -> String {
        let to = match self.attempt.to.as_deref() {
            Some(to) if !to.is_empty() => format!(" to version {to}"),
            _ => String::new(),
        };
        let why = match self.reason.as_deref() {
            Some(reason) if !reason.is_empty() => format!(" ({reason})"),
            _ => String::new(),
        };
        match self.result {
            EndedAs::Done => format!("Madrasa was updated{to}."),
            EndedAs::NotInstalled => format!(
                "The update{to} was not installed: the installer did not finish. Madrasa is \
                 the version it was, and the school's records were not touched."
            ),
            EndedAs::BackupRefused => format!(
                "The update{to} was not started: a backup could not be made and checked \
                 first{why}. Nothing was changed."
            ),
            EndedAs::NoCopy => format!(
                "The update{to} did not happen: the school's records could not be copied \
                 before changing them{why}. Nothing was changed."
            ),
            EndedAs::PutBack => format!(
                "The update{to} did not happen: the school's records could not be brought \
                 to the new version{why}. They have been put back exactly as they were \
                 before the update."
            ),
            EndedAs::CutShort => format!(
                "The update{to} did not happen: Madrasa was stopped in the middle of it. The \
                 school's records have been put back exactly as they were before the update."
            ),
            EndedAs::NotPutBack => format!(
                "The update{to} did not happen{why}, and the school's records could not be \
                 put back yet. Nothing is lost: the copy made before the update is kept, and \
                 Madrasa puts it back at its next start. Start Madrasa again."
            ),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    /// The update under way, if there is one.
    #[serde(default)]
    pub attempt: Option<Attempt>,
    /// How the last attempt ended.
    #[serde(default)]
    pub outcome: Option<Ended>,
}

/// What a start may look like to the journal, once the database is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// Nothing was migrated.
    AsItWas,
    /// Migrations ran (with a copy kept, or without one where none could be made).
    Migrated,
}

fn same_version(a: &str, b: &str) -> bool {
    match (Version::parse(a), Version::parse(b)) {
        (Some(a), Some(b)) => a.same_number(&b),
        _ => a.trim() == b.trim(),
    }
}

impl Journal {
    /// An update is asked for: the backup comes first.
    pub fn begin(&mut self, attempt: Attempt) {
        self.attempt = Some(attempt);
    }

    pub fn prepared(&mut self, backup: BackupRef) {
        if let Some(a) = &mut self.attempt {
            a.backup = Some(backup);
            a.stage = Stage::Prepared;
        }
    }

    /// The package goes to the installer; `kept_program` is where the running program was
    /// kept for the way back.
    pub fn installing(&mut self, kept_program: Option<String>) {
        if let Some(a) = &mut self.attempt {
            a.stage = Stage::Installing;
            a.kept_program = kept_program;
        }
    }

    fn end(&mut self, result: EndedAs, reason: Option<String>, running: &str, now: DateTime<Utc>) {
        let attempt = self.attempt.take().unwrap_or_else(|| Attempt {
            // Nobody asked through the app: a program put there by hand met the records.
            id: Uuid::now_v7(),
            from: String::new(),
            to: Some(running.to_string()),
            how: How::ByHand,
            by: None,
            school_id: None,
            started_at: now,
            backup: None,
            stage: Stage::Copying,
            kept_program: None,
        });
        self.outcome = Some(Ended {
            attempt,
            result,
            reason,
            at: now,
            running: running.to_string(),
            recorded: false,
            seen: false,
        });
    }

    /// The backup was refused: the attempt ends before anything was replaced.
    pub fn backup_refused(&mut self, reason: String, running: &str, now: DateTime<Utc>) {
        self.end(EndedAs::BackupRefused, Some(reason), running, now);
    }

    /// Every start, before the database is opened. An attempt that never got past the
    /// installer, found by the same program that began it, was not installed.
    pub fn at_start(&mut self, running: &str, now: DateTime<Utc>) {
        let Some(a) = &mut self.attempt else { return };
        if a.stage <= Stage::Installing {
            if same_version(&a.from, running) {
                self.end(EndedAs::NotInstalled, None, running, now);
            } else if a.to.is_none() {
                a.to = Some(running.to_string());
            }
        }
    }

    /// What the guard says it is doing.
    pub fn heard(&mut self, step: &Step, running: &str, now: DateTime<Utc>) {
        match step {
            Step::PuttingBackCutShort => {
                // A start that could not put the records back said so; this start does it.
                let earlier = self
                    .outcome
                    .as_ref()
                    .filter(|o| o.result == EndedAs::NotPutBack && !o.recorded)
                    .cloned();
                match earlier {
                    Some(earlier) if self.attempt.is_none() => {
                        self.outcome = Some(Ended {
                            result: EndedAs::PutBack,
                            at: now,
                            running: running.to_string(),
                            ..earlier
                        });
                    }
                    _ => self.end(EndedAs::CutShort, None, running, now),
                }
            }
            Step::Copying { .. } => {
                if self.attempt.is_none() {
                    self.attempt = Some(Attempt {
                        id: Uuid::now_v7(),
                        from: String::new(),
                        to: Some(running.to_string()),
                        how: How::ByHand,
                        by: None,
                        school_id: None,
                        started_at: now,
                        backup: None,
                        stage: Stage::Copying,
                        kept_program: None,
                    });
                }
                if let Some(a) = &mut self.attempt {
                    a.stage = Stage::Copying;
                    if a.to.is_none() {
                        a.to = Some(running.to_string());
                    }
                }
            }
            Step::Migrating { .. } => {
                if let Some(a) = &mut self.attempt {
                    a.stage = Stage::Migrating;
                }
            }
            Step::Migrated => {
                if let Some(a) = &mut self.attempt {
                    a.stage = Stage::Migrated;
                }
            }
            Step::PuttingBack { .. } => {}
        }
    }

    /// The database could not be brought to this program's version.
    pub fn refused(&mut self, why: &NotUpdated, running: &str, now: DateTime<Utc>) {
        match why {
            // Already ended by `heard(PuttingBackCutShort)`.
            NotUpdated::CutShort => {}
            NotUpdated::NoCopy { reason } => {
                self.end(EndedAs::NoCopy, Some(reason.clone()), running, now)
            }
            NotUpdated::PutBack { reason } => {
                self.end(EndedAs::PutBack, Some(reason.clone()), running, now)
            }
            NotUpdated::NotPutBack { reason, .. } => {
                self.end(EndedAs::NotPutBack, Some(reason.clone()), running, now)
            }
            // Not an outcome of the update: the database could not be reached at all. The
            // attempt stays open and the next start settles it.
            NotUpdated::Db(_) => {}
        }
    }

    /// The service did not come up after the migrations ran; the records were put back.
    pub fn service_failed(&mut self, reason: String, running: &str, now: DateTime<Utc>) {
        if self.attempt.is_some() {
            self.end(EndedAs::PutBack, Some(reason), running, now);
        }
    }

    /// The service is about to serve. An attempt that got here under another program than
    /// the one that began it is done; under the same program, it did not happen.
    pub fn ready(&mut self, opened: Opened, running: &str, now: DateTime<Utc>) {
        let Some(a) = &self.attempt else { return };
        if same_version(&a.from, running) && opened == Opened::AsItWas {
            if a.stage <= Stage::Prepared {
                // Waiting for its installer, under the program that began it: not this
                // start's to end (`at_start` ends the ones a start finds).
                return;
            }
            // The previous program serves, on records nothing was done to: the new one
            // was stopped before it changed anything, and was taken away again.
            self.end(EndedAs::CutShort, None, running, now);
            return;
        }
        self.end(EndedAs::Done, None, running, now);
    }

    /// The outcome waiting to go into the audit log.
    pub fn to_record(&self) -> Option<&Ended> {
        self.outcome.as_ref().filter(|o| !o.recorded)
    }

    pub fn recorded(&mut self) {
        if let Some(o) = &mut self.outcome {
            o.recorded = true;
        }
    }

    /// The outcome nobody who may install updates has read yet.
    pub fn unseen(&self) -> Option<&Ended> {
        self.outcome.as_ref().filter(|o| !o.seen)
    }

    pub fn seen(&mut self) {
        if let Some(o) = &mut self.outcome {
            o.seen = true;
        }
    }
}

/// The journal's folder under a data folder.
pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join(FOLDER)
}

/// Read the journal in `folder`. No file is an empty journal; a file that cannot be read
/// is set aside (never deleted) and an empty journal is returned: a damaged note must not
/// stop the school's records from opening.
pub fn load(folder: &Path) -> Journal {
    let path = folder.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Journal::default(),
        Err(e) => {
            tracing::warn!(error = %e, "the update journal could not be read");
            return Journal::default();
        }
    };
    match serde_json::from_str(&text) {
        Ok(journal) => journal,
        Err(e) => {
            tracing::warn!(error = %e, "the update journal is damaged; it is set aside");
            let _ = std::fs::rename(&path, folder.join(format!("{FILE}.damaged")));
            Journal::default()
        }
    }
}

/// Write the journal: to a second file first, then renamed over the first, so a cut leaves
/// the old journal or the new one, never half of one.
pub fn save(folder: &Path, journal: &Journal) -> std::io::Result<()> {
    crate::private::create_private_dir(folder)?;
    let path = folder.join(FILE);
    let tmp = folder.join(format!("{FILE}.new"));
    let text = serde_json::to_vec_pretty(journal).map_err(std::io::Error::other)?;
    crate::private::write_private(&tmp, &text)?;
    std::fs::rename(&tmp, &path)
}

/// Change the journal in `folder` and write it, if the change changed anything. A journal
/// that cannot be written is said in the log and does not stop the start: the records come
/// first.
pub fn update(folder: &Path, change: impl FnOnce(&mut Journal)) -> Journal {
    let mut journal = load(folder);
    let before = journal.clone();
    change(&mut journal);
    if journal != before {
        if let Err(e) = save(folder, &journal) {
            tracing::warn!(error = %e, "the update journal could not be written");
        }
    }
    journal
}

#[cfg(test)]
mod tests {
    use super::*;
    use madrasa_db::DbError;

    const OLD: &str = "0.6.2-alpha";
    const NEW: &str = "0.6.3-alpha";

    fn now() -> DateTime<Utc> {
        "2026-12-28T23:00:00Z".parse().unwrap()
    }

    fn asked() -> Journal {
        let mut j = Journal::default();
        j.begin(Attempt {
            id: Uuid::now_v7(),
            from: OLD.into(),
            to: Some(NEW.into()),
            how: How::InApp,
            by: Some(Who {
                user_id: Uuid::now_v7(),
                name: "The Principal".into(),
            }),
            school_id: Some(Uuid::now_v7()),
            started_at: now(),
            backup: None,
            stage: Stage::BackingUp,
            kept_program: None,
        });
        j
    }

    fn backup() -> BackupRef {
        BackupRef {
            run_id: Uuid::now_v7(),
            file: "/backups/madrasa-2026-12-28.mbk".into(),
        }
    }

    /// As far as the installer.
    fn installing() -> Journal {
        let mut j = asked();
        j.prepared(backup());
        j.installing(Some("/data/updates/previous/Madrasa.AppImage".into()));
        j
    }

    /// The new program's first start, as far as `stage`.
    fn new_program_reached(stage: Stage) -> Journal {
        let mut j = installing();
        j.at_start(NEW, now());
        let pending = vec![34];
        for (reached, step) in [
            (
                Stage::Copying,
                Step::Copying {
                    pending: pending.clone(),
                },
            ),
            (Stage::Migrating, Step::Migrating { pending }),
            (Stage::Migrated, Step::Migrated),
        ] {
            if reached <= stage {
                j.heard(&step, NEW, now());
            }
        }
        assert_eq!(j.attempt.as_ref().unwrap().stage, stage);
        j
    }

    #[test]
    fn an_update_that_goes_through_ends_done_and_keeps_who_and_which_backup() {
        let mut j = new_program_reached(Stage::Migrated);
        j.ready(Opened::Migrated, NEW, now());
        assert_eq!(j.attempt, None);
        let o = j.outcome.as_ref().unwrap();
        assert_eq!(o.result, EndedAs::Done);
        assert_eq!(o.attempt.by.as_ref().unwrap().name, "The Principal");
        assert!(o.attempt.backup.is_some());
        assert_eq!(o.running, NEW);
        assert_eq!(o.message(), "Madrasa was updated to version 0.6.3-alpha.");
        assert!(j.to_record().is_some() && j.unseen().is_some());
        j.recorded();
        j.seen();
        assert!(j.to_record().is_none() && j.unseen().is_none());
    }

    #[test]
    fn an_update_without_migrations_ends_done_too() {
        let mut j = installing();
        j.at_start(NEW, now());
        assert!(
            j.attempt.is_some(),
            "the new program does not end it at start"
        );
        j.ready(Opened::AsItWas, NEW, now());
        assert_eq!(j.outcome.unwrap().result, EndedAs::Done);
    }

    #[test]
    fn cut_while_backing_up_or_before_the_installer_ran_nothing_was_installed() {
        for reached in [Stage::BackingUp, Stage::Prepared, Stage::Installing] {
            let mut j = asked();
            if reached >= Stage::Prepared {
                j.prepared(backup());
            }
            if reached >= Stage::Installing {
                j.installing(None);
            }
            // The same program starts again: the installer never replaced it.
            j.at_start(OLD, now());
            assert_eq!(j.attempt, None, "{reached:?}");
            let o = j.outcome.as_ref().unwrap();
            assert_eq!(o.result, EndedAs::NotInstalled, "{reached:?}");
            assert!(o.result.records_as_before());
            assert!(o.message().contains("records were not touched"));
            // A label does not make it another version.
            let mut j = asked();
            j.at_start("0.6.2", now());
            assert_eq!(j.outcome.unwrap().result, EndedAs::NotInstalled);
        }
    }

    #[test]
    fn a_backup_in_progress_is_not_ended_by_the_service_it_runs_in() {
        // `ready` is said by the running program at its own start, long before the backup
        // of a later attempt: an attempt waiting for its installer is not this start's.
        let mut j = asked();
        j.ready(Opened::AsItWas, OLD, now());
        assert!(j.attempt.is_some());
        assert_eq!(j.outcome, None);
        j.prepared(backup());
        j.ready(Opened::AsItWas, OLD, now());
        assert!(j.attempt.is_some());
    }

    #[test]
    fn a_refused_backup_ends_the_attempt_before_anything_is_replaced() {
        let mut j = asked();
        j.backup_refused(
            "The backup's check did not finish: the disk is full.".into(),
            OLD,
            now(),
        );
        assert_eq!(j.attempt, None);
        let o = j.outcome.unwrap();
        assert_eq!(o.result, EndedAs::BackupRefused);
        assert!(o.message().contains("Nothing was changed"));
        assert!(o.message().contains("the disk is full"));
    }

    #[test]
    fn no_copy_ends_it_with_nothing_changed() {
        let mut j = new_program_reached(Stage::Copying);
        j.refused(
            &NotUpdated::NoCopy {
                reason: "the disk is full".into(),
            },
            NEW,
            now(),
        );
        let o = j.outcome.unwrap();
        assert_eq!(o.result, EndedAs::NoCopy);
        assert!(o.result.records_as_before());
        assert!(o.message().contains("Nothing was changed"));
    }

    #[test]
    fn a_failed_migration_ends_it_put_back_with_the_reason() {
        let mut j = new_program_reached(Stage::Migrating);
        let reason = "while executing migration 34: division by zero".to_string();
        j.heard(
            &Step::PuttingBack {
                reason: reason.clone(),
            },
            NEW,
            now(),
        );
        j.refused(&NotUpdated::PutBack { reason }, NEW, now());
        assert_eq!(j.attempt, None);
        let o = j.outcome.unwrap();
        assert_eq!(o.result, EndedAs::PutBack);
        assert!(o.message().contains("division by zero"));
        assert!(o
            .message()
            .contains("put back exactly as they were before the update"));
        // The program that was kept is still named, for the shell to put back.
        assert!(o.attempt.kept_program.is_some());
    }

    #[test]
    fn cut_while_copying_migrating_or_coming_up_the_next_start_says_cut_short() {
        for reached in [Stage::Copying, Stage::Migrating, Stage::Migrated] {
            // Whichever program starts next, the guard finds the copy and puts it back.
            for next in [NEW, OLD] {
                let mut j = new_program_reached(reached);
                j.at_start(next, now());
                assert!(j.attempt.is_some(), "not ended before the guard looked");
                j.heard(&Step::PuttingBackCutShort, next, now());
                if next == NEW {
                    j.refused(&NotUpdated::CutShort, next, now());
                } else {
                    j.ready(Opened::AsItWas, next, now());
                }
                assert_eq!(j.attempt, None, "{reached:?} {next}");
                let o = j.outcome.as_ref().unwrap();
                assert_eq!(o.result, EndedAs::CutShort, "{reached:?} {next}");
                assert_eq!(o.attempt.to.as_deref(), Some(NEW));
                assert!(o.message().contains("stopped in the middle"));
            }
        }
    }

    #[test]
    fn cut_while_copying_before_the_copy_existed_the_next_start_just_goes_on() {
        // PostgreSQL makes a copy or no copy: cut before it was made, nothing is found, and
        // the new program copies again under the same attempt.
        let mut j = new_program_reached(Stage::Copying);
        let id = j.attempt.as_ref().unwrap().id;
        j.at_start(NEW, now());
        j.heard(&Step::Copying { pending: vec![34] }, NEW, now());
        j.heard(&Step::Migrating { pending: vec![34] }, NEW, now());
        j.heard(&Step::Migrated, NEW, now());
        j.ready(Opened::Migrated, NEW, now());
        let o = j.outcome.unwrap();
        assert_eq!((o.result, o.attempt.id), (EndedAs::Done, id));
    }

    #[test]
    fn the_previous_program_serving_again_is_never_called_done() {
        // The new program was stopped while copying, before a copy existed; the previous
        // program was put back and starts. Nothing is found to put back, and it serves.
        let mut j = new_program_reached(Stage::Copying);
        j.at_start(OLD, now());
        j.ready(Opened::AsItWas, OLD, now());
        let o = j.outcome.unwrap();
        assert_eq!(o.result, EndedAs::CutShort);
        assert_eq!(o.running, OLD);
    }

    #[test]
    fn records_that_could_not_be_put_back_are_put_back_by_the_next_start_and_said_so() {
        let mut j = new_program_reached(Stage::Migrating);
        j.refused(
            &NotUpdated::NotPutBack {
                reason: "division by zero".into(),
                why: "the server went away".into(),
                copy: "madrasa_before_update".into(),
            },
            NEW,
            now(),
        );
        let o = j.outcome.clone().unwrap();
        assert_eq!(o.result, EndedAs::NotPutBack);
        assert!(!o.result.records_as_before());
        assert!(o.message().contains("Nothing is lost"));
        // The next start finds the copy.
        j.at_start(NEW, now());
        j.heard(&Step::PuttingBackCutShort, NEW, now());
        j.refused(&NotUpdated::CutShort, NEW, now());
        let o = j.outcome.unwrap();
        assert_eq!(o.result, EndedAs::PutBack, "the first reason is the reason");
        assert_eq!(o.reason.as_deref(), Some("division by zero"));
        assert!(o.attempt.by.is_some());
    }

    #[test]
    fn a_service_that_does_not_come_up_ends_it_put_back() {
        let mut j = new_program_reached(Stage::Migrated);
        j.service_failed("the address is in use".into(), NEW, now());
        let o = j.outcome.unwrap();
        assert_eq!(o.result, EndedAs::PutBack);
        assert!(o.message().contains("the address is in use"));
        // With no update under way, a failed start is not an update's outcome.
        let mut j = Journal::default();
        j.service_failed("the address is in use".into(), OLD, now());
        assert_eq!(j, Journal::default());
    }

    #[test]
    fn a_program_put_there_by_hand_gets_an_attempt_of_its_own() {
        let mut j = Journal::default();
        j.at_start(NEW, now());
        assert_eq!(j, Journal::default(), "an ordinary start writes nothing");
        j.heard(&Step::Copying { pending: vec![34] }, NEW, now());
        let a = j.attempt.as_ref().unwrap();
        assert_eq!((a.how, a.to.as_deref()), (How::ByHand, Some(NEW)));
        assert_eq!(a.by, None);
        j.heard(&Step::Migrating { pending: vec![34] }, NEW, now());
        j.refused(
            &NotUpdated::PutBack {
                reason: "boom".into(),
            },
            NEW,
            now(),
        );
        assert_eq!(j.outcome.unwrap().result, EndedAs::PutBack);
        // And a copy found with no journal at all (the file was lost) is still said.
        let mut j = Journal::default();
        j.heard(&Step::PuttingBackCutShort, OLD, now());
        let o = j.outcome.unwrap();
        assert_eq!((o.result, o.attempt.how), (EndedAs::CutShort, How::ByHand));
    }

    #[test]
    fn a_database_that_cannot_be_reached_is_not_an_outcome() {
        let mut j = new_program_reached(Stage::Copying);
        let before = j.clone();
        j.refused(
            &NotUpdated::Db(DbError::Sqlx(sqlx::Error::PoolTimedOut)),
            NEW,
            now(),
        );
        assert_eq!(j, before);
    }

    #[test]
    fn the_file_is_written_whole_read_back_and_a_damaged_one_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("madrasa-journal-{}", Uuid::now_v7()));
        assert_eq!(load(&dir), Journal::default(), "no folder, no journal");
        let written = update(&dir, |j| *j = installing());
        assert_eq!(load(&dir), written);
        assert!(!dir.join(format!("{FILE}.new")).exists());
        // Nothing changed, nothing written.
        let stamp = std::fs::metadata(dir.join(FILE))
            .unwrap()
            .modified()
            .unwrap();
        update(&dir, |_| {});
        assert_eq!(
            std::fs::metadata(dir.join(FILE))
                .unwrap()
                .modified()
                .unwrap(),
            stamp
        );
        // Half a file, as after a cut on a disk that does not keep its promises.
        std::fs::write(dir.join(FILE), b"{\"attempt\": {\"id\": ").unwrap();
        assert_eq!(load(&dir), Journal::default());
        assert!(dir.join(format!("{FILE}.damaged")).exists());
        // A journal from a later version with fields this one does not know still reads.
        std::fs::write(
            dir.join(FILE),
            br#"{"attempt": null, "outcome": null, "something_new": 1}"#,
        )
        .unwrap();
        assert_eq!(load(&dir), Journal::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_outcome_has_its_own_message_and_says_how_the_records_stand() {
        let mut seen = std::collections::HashSet::new();
        for result in [
            EndedAs::Done,
            EndedAs::NotInstalled,
            EndedAs::BackupRefused,
            EndedAs::NoCopy,
            EndedAs::PutBack,
            EndedAs::CutShort,
            EndedAs::NotPutBack,
        ] {
            let mut j = installing();
            j.end(result, Some("the reason".into()), NEW, now());
            let message = j.outcome.unwrap().message();
            assert!(seen.insert(message.clone()), "{message}");
            if result != EndedAs::Done {
                assert!(
                    message.contains("records")
                        || message.contains("Nothing was changed")
                        || message.contains("Nothing is lost"),
                    "{message}"
                );
            }
        }
    }
}
