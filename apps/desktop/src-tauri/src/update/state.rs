//! What the shell remembers about updates between starts: the last check, the update that
//! is waiting, and a choice made for the night. One small file beside the journal,
//! `<data folder>/updates/shell.json`.
//!
//! Nothing here is trusted for safety. A package named here is verified again against the
//! built-in key before it is installed, and whether a person may install is asked of the
//! backend each time; this file only saves a second download and remembers a choice.

use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone, Utc};
use madrasa_api::private;
use madrasa_api::updates::journal::{How, Who};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "shell.json";
/// Downloaded and verified packages wait here.
pub const PACKAGES: &str = "packages";

/// "Tonight" is this hour on the PC's own clock.
pub const NIGHT: (u32, u32) = (23, 0);
/// A planned update still runs if Madrasa gets to it within this long after its hour (a PC
/// that was asleep at eleven and woke at one). Later than that it is the next school day:
/// the plan is dropped and the person is asked again.
pub const NIGHT_WINDOW_HOURS: i64 = 6;
/// How often Madrasa looks for a new version by itself.
pub const CHECK_EVERY_HOURS: i64 = 24;

/// How a check ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Checked {
    UpToDate,
    /// A newer version can be installed here.
    Update {
        version: String,
    },
    /// Client PC: a newer version exists, and the school server comes first.
    AfterServer {
        version: String,
        server: String,
    },
    /// Client PC: the school server runs a version no published release carries.
    NoPackage {
        server: String,
    },
    /// Client PC: the school server could not be asked which version it runs.
    ServerUnknown,
    /// The list of releases could not be read (no internet, or GitHub did not answer).
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastCheck {
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub checked: Checked,
}

/// The update that is waiting for a person to choose, or chosen and waiting for its hour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    /// The number alone: `0.6.3`.
    pub version: String,
    /// Found by a check (`in_app`) or brought as a file (`file`).
    pub how: How,
    pub published_at: Option<String>,
    /// The release's text. Empty for a file: a stick carries no notes.
    pub notes: String,
    /// The release's page, for a person to open in a browser.
    pub page: Option<String>,
    /// What the updater needs to know about the package: version, where it is, and its
    /// signature. `None` for an install that does not replace itself (the `.deb`).
    pub metadata: Option<serde_json::Value>,
    /// The package on this PC once it has been downloaded (or copied from the stick) and
    /// verified. Verified again before it is installed.
    pub package: Option<PathBuf>,
    /// For a `.deb` install: the package to download by hand.
    pub download: Option<String>,
}

/// A choice of "Tonight".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub version: String,
    /// When it is due.
    pub at: DateTime<Utc>,
    /// Who chose it. The backend is asked again at that hour whether they still may.
    pub by: Who,
}

/// A plan whose night passed without Madrasa being able to run it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Missed {
    pub version: String,
    pub at: DateTime<Utc>,
}

/// The last thing asked for that could not be done, for the screen to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// A fixed word the window translates: `refused`, `not_newer`, `ahead_of_server`,
    /// `server_unknown`, `download`, `backup`, `install`, `not_allowed`, `no_key`, …
    pub code: String,
    /// The detail in plain English, shown under the translated line.
    pub message: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellState {
    #[serde(default)]
    pub last_check: Option<LastCheck>,
    #[serde(default)]
    pub offer: Option<Offered>,
    #[serde(default)]
    pub plan: Option<Plan>,
    #[serde(default)]
    pub missed: Option<Missed>,
    /// "Later": this version is not announced until the next look finds it again.
    #[serde(default)]
    pub later: Option<String>,
    #[serde(default)]
    pub problem: Option<Problem>,
}

/// What the minute timer should do about a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Due {
    /// No plan, or its hour has not come.
    NotYet,
    /// Its hour has come.
    Now,
    /// Its night is over. The plan is dropped; the person is asked again.
    Missed,
}

impl ShellState {
    /// The next "tonight" after `now`, in UTC: today at [`NIGHT`] on this PC's clock, or
    /// tomorrow if that hour has passed.
    pub fn tonight<Tz: TimeZone>(now: DateTime<Tz>) -> DateTime<Utc> {
        let hour = NaiveTime::from_hms_opt(NIGHT.0, NIGHT.1, 0).expect("a time of day");
        let zone = now.timezone();
        let at = |date: chrono::NaiveDate| {
            // A clock change can make an hour happen twice or not at all; take the first
            // it gives, or an hour later.
            zone.from_local_datetime(&date.and_time(hour))
                .earliest()
                .or_else(|| {
                    zone.from_local_datetime(&(date.and_time(hour) + Duration::hours(1)))
                        .earliest()
                })
                .map(|t| t.with_timezone(&Utc))
        };
        let today = now.date_naive();
        match at(today) {
            Some(t) if t > now.with_timezone(&Utc) => t,
            _ => at(today + Duration::days(1))
                .unwrap_or_else(|| now.with_timezone(&Utc) + Duration::hours(24)),
        }
    }

    pub fn due(&self, now: DateTime<Utc>) -> Due {
        match &self.plan {
            None => Due::NotYet,
            Some(plan) if now < plan.at => Due::NotYet,
            Some(plan) if now < plan.at + Duration::hours(NIGHT_WINDOW_HOURS) => Due::Now,
            Some(_) => Due::Missed,
        }
    }

    /// The night passed: the plan becomes something to tell the person about. The package
    /// stays, so choosing again needs no second download.
    pub fn miss(&mut self) {
        if let Some(plan) = self.plan.take() {
            self.missed = Some(Missed {
                version: plan.version,
                at: plan.at,
            });
        }
    }

    /// Whether it is time to look for a new version without being asked.
    pub fn check_is_due(&self, now: DateTime<Utc>) -> bool {
        match &self.last_check {
            None => true,
            // A clock set back must not stop the checks for good.
            Some(last) => now < last.at || now - last.at >= Duration::hours(CHECK_EVERY_HOURS),
        }
    }

    /// Whether the waiting update should be announced: not when the person said "Later"
    /// to this very version, and not while it is planned for the night.
    pub fn announces(&self) -> bool {
        match &self.offer {
            None => false,
            Some(offer) => {
                self.later.as_deref() != Some(offer.version.as_str()) && self.plan.is_none()
            }
        }
    }

    /// Forget the waiting update and everything chosen about it (it was installed, or is no
    /// longer the one to install). The downloaded package is removed.
    pub fn clear_offer(&mut self, updates: &Path) {
        self.offer = None;
        self.plan = None;
        self.later = None;
        let packages = updates.join(PACKAGES);
        if packages.exists() {
            let _ = std::fs::remove_dir_all(packages);
        }
    }
}

/// This PC's local time, for [`ShellState::tonight`].
pub fn local_now() -> DateTime<Local> {
    Local::now()
}

pub fn load(updates: &Path) -> ShellState {
    match std::fs::read(updates.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            // Nothing in it is needed: a check finds the update again.
            tracing::warn!(error = %e, "what the shell remembered about updates could not be read");
            ShellState::default()
        }),
        Err(_) => ShellState::default(),
    }
}

pub fn save(updates: &Path, state: &ShellState) {
    let write = || -> std::io::Result<()> {
        private::create_private_dir(updates)?;
        let tmp = updates.join(format!("{FILE}.new"));
        private::write_private(
            &tmp,
            &serde_json::to_vec_pretty(state).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(tmp, updates.join(FILE))
    };
    if let Err(e) = write() {
        tracing::warn!(error = %e, "what the shell knows about updates could not be saved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn pkt(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(5 * 3600)
            .unwrap()
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
    }

    fn plan_at(at: DateTime<Utc>) -> ShellState {
        ShellState {
            plan: Some(Plan {
                version: "0.6.3".into(),
                at,
                by: Who {
                    user_id: uuid::Uuid::nil(),
                    name: "Ayesha".into(),
                },
            }),
            ..ShellState::default()
        }
    }

    #[test]
    fn tonight_is_eleven_on_this_pcs_clock() {
        // Chosen at ten in the morning in Karachi: eleven that night, which is 18:00 UTC.
        let tonight = ShellState::tonight(pkt(2026, 12, 28, 10, 0));
        assert_eq!(
            tonight,
            Utc.with_ymd_and_hms(2026, 12, 28, 18, 0, 0).unwrap()
        );
        // Chosen at half past eleven at night: tomorrow night, not at once.
        let tomorrow = ShellState::tonight(pkt(2026, 12, 28, 23, 30));
        assert_eq!(
            tomorrow,
            Utc.with_ymd_and_hms(2026, 12, 29, 18, 0, 0).unwrap()
        );
        // On the stroke of eleven: also tomorrow; "tonight" is always ahead.
        let on_the_hour = ShellState::tonight(pkt(2026, 12, 28, 23, 0));
        assert_eq!(
            on_the_hour,
            Utc.with_ymd_and_hms(2026, 12, 29, 18, 0, 0).unwrap()
        );
    }

    #[test]
    fn a_plan_runs_in_its_night_and_not_in_the_next_school_day() {
        let eleven = Utc.with_ymd_and_hms(2026, 12, 28, 18, 0, 0).unwrap();
        let state = plan_at(eleven);
        assert_eq!(state.due(eleven - Duration::minutes(1)), Due::NotYet);
        assert_eq!(state.due(eleven), Due::Now);
        // The PC slept and woke at four in the morning: still the night.
        assert_eq!(state.due(eleven + Duration::hours(5)), Due::Now);
        // Madrasa was closed and is opened at eight, with the school at work: not now.
        assert_eq!(state.due(eleven + Duration::hours(9)), Due::Missed);
        assert_eq!(ShellState::default().due(eleven), Due::NotYet);

        let mut state = state;
        state.miss();
        assert_eq!(state.plan, None);
        assert_eq!(
            state.missed,
            Some(Missed {
                version: "0.6.3".into(),
                at: eleven
            })
        );
        assert_eq!(state.due(eleven + Duration::hours(9)), Due::NotYet);
    }

    #[test]
    fn madrasa_looks_once_a_day() {
        let now = Utc.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap();
        let checked = |at| ShellState {
            last_check: Some(LastCheck {
                at,
                checked: Checked::UpToDate,
            }),
            ..ShellState::default()
        };
        assert!(ShellState::default().check_is_due(now), "never looked");
        assert!(!checked(now - Duration::hours(3)).check_is_due(now));
        assert!(checked(now - Duration::hours(24)).check_is_due(now));
        // The PC's clock was set back a year: look again rather than never.
        assert!(checked(now + Duration::days(365)).check_is_due(now));
    }

    #[test]
    fn later_is_quiet_about_that_version_only() {
        let offer = |version: &str| Offered {
            version: version.into(),
            how: How::InApp,
            published_at: None,
            notes: String::new(),
            page: None,
            metadata: None,
            package: None,
            download: None,
        };
        let mut state = ShellState {
            offer: Some(offer("0.6.3")),
            ..ShellState::default()
        };
        assert!(state.announces());
        state.later = Some("0.6.3".into());
        assert!(!state.announces(), "they said later");
        // The next check finds 0.6.4: that one is news.
        state.offer = Some(offer("0.6.4"));
        assert!(state.announces());
        // Planned for the night: nothing to nag about.
        state.plan = plan_at(Utc::now()).plan;
        assert!(!state.announces());
        assert!(!ShellState::default().announces());
    }

    #[test]
    fn it_is_kept_between_starts_and_a_damaged_file_is_only_forgotten() {
        let dir = std::env::temp_dir().join(format!(
            "madrasa-shell-state-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        assert_eq!(load(&dir), ShellState::default());
        let mut state = plan_at(Utc.with_ymd_and_hms(2026, 12, 28, 18, 0, 0).unwrap());
        state.last_check = Some(LastCheck {
            at: Utc.with_ymd_and_hms(2026, 12, 28, 4, 0, 0).unwrap(),
            checked: Checked::Update {
                version: "0.6.3".into(),
            },
        });
        save(&dir, &state);
        assert_eq!(load(&dir), state);
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(text.contains("\"result\": \"update\""), "{text}");

        // The package folder goes with the offer.
        std::fs::create_dir_all(dir.join(PACKAGES)).unwrap();
        std::fs::write(
            dir.join(PACKAGES).join("Madrasa_0.6.3_amd64.AppImage"),
            b"x",
        )
        .unwrap();
        state.clear_offer(&dir);
        assert!(!dir.join(PACKAGES).exists());
        assert_eq!((state.offer.clone(), state.plan.clone()), (None, None));

        std::fs::write(dir.join(FILE), b"{ not json").unwrap();
        assert_eq!(load(&dir), ShellState::default());
        std::fs::remove_dir_all(&dir).ok();
    }
}
