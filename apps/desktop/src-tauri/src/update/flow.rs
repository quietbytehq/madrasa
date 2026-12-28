//! What Settings → Updates does (ADR 0015 §2, §3, §5, §6): look for a new version, show it,
//! take a person's choice of now, tonight or later, and install.
//!
//! Everything outside this PC's own files goes through [`World`]: GitHub's list of
//! releases, the download, the school's API (who may install, the backup before), stopping
//! the service, the installer, the clock. The shell gives the real one (`world.rs`); the
//! tests give one that answers from memory, so every path here runs in a test, with real
//! signatures made by a key thrown away afterwards.
//!
//! **Order of an install, and what each step leaves behind if it is the last:**
//!
//! 1. The package is verified against the built-in key (again, even if it was verified
//!    when it was downloaded hours ago). Refused: nothing has happened.
//! 2. On the PC with the records: the backend makes a backup and checks it
//!    (`madrasa_api::updates::prepare`). Refused: nothing has happened; the journal says why.
//! 3. The running program is kept in the data folder. Cannot be kept: no install.
//! 4. The service is stopped cleanly (the bundled database shut down).
//! 5. The installer replaces the program and Madrasa starts again as the new version,
//!    whose start is guarded (`madrasa_db::guard`). If it cannot bring the records up, they
//!    go back as they were and [`Updates::after_failed_start`] puts the kept program back.

use super::kept::{self, Program};
use super::package::{self, Refusal};
use super::state::{self, Checked, Due, LastCheck, Missed, Offered, Plan, Problem, ShellState};
use chrono::{DateTime, Local, Utc};
use madrasa_api::updates::journal::{self, Attempt, EndedAs, How, Opened, Stage, Who};
use madrasa_core::update::{
    self as rules, Install, NotThisVersion, Offer, Place, Release, Version,
};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Runtime};
use uuid::Uuid;

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Who is asking for the backup before an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum By {
    /// A person, signed in, now: their session's token.
    Session(String),
    /// The person who chose "Tonight", at the hour: nobody is signed in. The backend checks
    /// again that they still may (`madrasa_api::updates::prepare_planned`).
    Planned(Uuid),
}

/// The backend's answer to "may this person install updates?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Yes(Who),
    /// Signed in, and not allowed.
    No,
    /// Not signed in (any more).
    SignedOut,
    /// The backend (on a client PC: the school server) could not be asked.
    Unreachable,
}

/// Something asked for that did not happen, and why, for the screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stop {
    /// A fixed word the window has a translation for.
    pub code: &'static str,
    /// The detail, in plain English.
    pub message: String,
}

impl Stop {
    fn new(code: &'static str, message: impl Into<String>) -> Stop {
        Stop {
            code,
            message: message.into(),
        }
    }
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::new("refused", refusal.message())
    }
}

/// Everything that is not this PC's own update files.
pub trait World: Send + Sync + 'static {
    fn now(&self) -> DateTime<Local>;
    /// Where this PC stands; `None` while it is not known (no mode chosen yet).
    fn place(&self) -> Fut<'_, Option<Place>>;
    /// The published releases.
    fn releases(&self) -> Fut<'_, Result<Vec<Release>, String>>;
    /// A release's manifest (`latest.json`).
    fn manifest<'a>(&'a self, url: &'a str) -> Fut<'a, Result<serde_json::Value, String>>;
    /// The package the metadata names, as bytes. `progress(received, total)`.
    fn download<'a>(
        &'a self,
        metadata: &'a serde_json::Value,
        progress: Box<dyn Fn(u64, Option<u64>) + Send + Sync>,
    ) -> Fut<'a, Result<Vec<u8>, Stop>>;
    fn may_install<'a>(&'a self, token: &'a str) -> Fut<'a, Asked>;
    /// Whether the school wants the daily look; `None` when it could not be asked.
    fn daily_check(&self) -> Fut<'_, Option<bool>>;
    /// The backup before an update, made and checked by the backend. `Err` is its refusal,
    /// in words.
    fn prepare<'a>(&'a self, by: &'a By, to: &'a str, how: How) -> Fut<'a, Result<(), String>>;
    /// Stop the service cleanly before the program is replaced. `false`: it did not stop.
    fn stop_service(&self) -> Fut<'_, bool>;
    /// Bring the service back after an install that did not happen.
    fn start_service(&self);
    /// Hand the verified package to the installer. On Windows this does not return: the
    /// installer takes over and starts Madrasa again.
    fn install(&self, metadata: &serde_json::Value, bytes: &[u8]) -> Result<(), String>;
    /// Start Madrasa again (after the program file was replaced, or put back).
    fn restart(&self);
}

/// What is going on right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Busy {
    Checking,
    Downloading { received: u64, total: Option<u64> },
    Verifying,
    BackingUp,
    Installing,
}

/// How the last update ended, until someone who may install updates has read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub result: EndedAs,
    pub from: String,
    pub to: Option<String>,
    pub reason: Option<String>,
    pub at: DateTime<Utc>,
    pub records_as_before: bool,
    /// The whole of it in plain English (the window has its own translations by `result`).
    pub message: String,
}

/// Why nothing can be installed from inside the app on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotHere {
    /// A `.deb`: the system replaces it. The screen shows the link.
    System,
    /// Not an installed copy at all (a developer's build).
    NotInstalled,
    /// This build carries no key to check packages against.
    NoKey,
}

/// Everything the screen shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub version: String,
    pub install: Option<Install>,
    /// `None`: this PC can update itself.
    pub not_here: Option<NotHere>,
    /// `records` or `client`; `None` until a mode is chosen.
    pub place: Option<&'static str>,
    pub last_check: Option<LastCheck>,
    pub offer: Option<Waiting>,
    pub plan: Option<Plan>,
    pub missed: Option<Missed>,
    pub busy: Option<Busy>,
    pub outcome: Option<Outcome>,
    pub problem: Option<Problem>,
}

/// The update that is waiting, as the screen needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Waiting {
    pub version: String,
    pub how: How,
    pub published_at: Option<String>,
    pub notes: String,
    pub page: Option<String>,
    /// Downloaded and verified already.
    pub ready: bool,
    pub download: Option<String>,
    /// Whether it should be announced in the frame (not after "Later", not while planned).
    pub announce: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Now,
    Tonight,
    Later,
}

pub struct Updates<R: Runtime> {
    app: AppHandle<R>,
    /// `<data folder>/updates`.
    folder: PathBuf,
    key: Option<String>,
    install: Option<Install>,
    program: Option<Program>,
    world: Arc<dyn World>,
    /// The version of this program. Always [`madrasa_api::VERSION`], except in the tests,
    /// which also play the program that an update installed.
    running: String,
    busy: Mutex<Option<Busy>>,
    /// One thing at a time: a check, a download, an install.
    gate: tokio::sync::Mutex<()>,
    /// Client PC: the server version this PC, being behind it, has already looked for
    /// since it started. One look for each; after that the daily look.
    looked_for_server: Mutex<Option<String>>,
}

const RUNNING: &str = madrasa_api::VERSION;

impl<R: Runtime> Updates<R> {
    pub fn new(
        app: AppHandle<R>,
        folder: PathBuf,
        key: Option<String>,
        install: Option<Install>,
        program: Option<Program>,
        world: Arc<dyn World>,
    ) -> Updates<R> {
        Updates {
            app,
            folder,
            key,
            install,
            program,
            world,
            running: RUNNING.to_string(),
            busy: Mutex::new(None),
            gate: tokio::sync::Mutex::new(()),
            looked_for_server: Mutex::new(None),
        }
    }

    /// The same PC as seen by another version of the program (the one an update installed).
    #[cfg(test)]
    fn seen_as(mut self, version: &str) -> Updates<R> {
        self.running = version.to_string();
        self
    }

    fn version(&self) -> Version {
        Version::parse(&self.running).expect("the program's own version")
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// How Madrasa was installed on this PC.
    pub fn install(&self) -> Option<Install> {
        self.install
    }

    fn not_here(&self) -> Option<NotHere> {
        match self.install {
            None => Some(NotHere::NotInstalled),
            Some(install) if !install.updates_itself() => Some(NotHere::System),
            Some(_) if self.key.is_none() => Some(NotHere::NoKey),
            Some(_) => None,
        }
    }

    fn set_busy(&self, busy: Option<Busy>) {
        *self.busy.lock().unwrap_or_else(|e| e.into_inner()) = busy;
    }

    fn change(&self, change: impl FnOnce(&mut ShellState)) -> ShellState {
        let mut state = state::load(&self.folder);
        let before = state.clone();
        change(&mut state);
        if state != before {
            state::save(&self.folder, &state);
        }
        state
    }

    /// Remember what could not be done, for the screen, and hand it back.
    fn stopped(&self, stop: Stop) -> Stop {
        let now = self.world.now().with_timezone(&Utc);
        self.change(|s| {
            s.problem = Some(Problem {
                code: stop.code.to_string(),
                message: stop.message.clone(),
                at: now,
            })
        });
        stop
    }

    /// What the screen shows. Costs two small file reads; asks nobody.
    pub async fn status(&self) -> Status {
        let state = state::load(&self.folder);
        let journal = journal::load(&self.folder);
        let place = match self.world.place().await {
            Some(Place::Records) => Some("records"),
            Some(Place::Client { .. }) => Some("client"),
            None => None,
        };
        let announce = state.announces();
        Status {
            version: self.running.clone(),
            install: self.install,
            not_here: self.not_here(),
            place,
            last_check: state.last_check,
            offer: state.offer.map(|o| Waiting {
                ready: o.package.as_deref().is_some_and(Path::exists),
                version: o.version,
                how: o.how,
                published_at: o.published_at,
                notes: o.notes,
                page: o.page,
                download: o.download,
                announce,
            }),
            plan: state.plan,
            missed: state.missed,
            busy: self.busy.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            outcome: journal.unseen().map(|ended| Outcome {
                result: ended.result,
                from: ended.attempt.from.clone(),
                to: ended.attempt.to.clone(),
                reason: ended.reason.clone(),
                at: ended.at,
                records_as_before: ended.result.records_as_before(),
                message: ended.message(),
            }),
            problem: state.problem,
        }
    }

    async fn allowed(&self, token: &str) -> Result<Who, Stop> {
        match self.world.may_install(token).await {
            Asked::Yes(who) => Ok(who),
            Asked::No => Err(Stop::new(
                "not_allowed",
                "Only the principal or an administrator can do this.",
            )),
            Asked::SignedOut => Err(Stop::new("signed_out", "Sign in again.")),
            Asked::Unreachable => Err(Stop::new(
                "cannot_ask",
                "Madrasa could not ask whether you may install updates. On a client PC the \
                 school server must be reachable.",
            )),
        }
    }

    fn one_at_a_time(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, Stop> {
        self.gate.try_lock().map_err(|_| {
            Stop::new(
                "busy",
                "Madrasa is already working on an update. Wait for it.",
            )
        })
    }

    // ---- looking ------------------------------------------------------------------------

    /// "Check now", by a person who may.
    pub async fn check_now(&self, token: &str) -> Result<(), Stop> {
        self.allowed(token).await?;
        let _one = self.one_at_a_time()?;
        self.look().await;
        Ok(())
    }

    /// Look at the published releases and remember what was found. Looking changes nothing
    /// on this PC but what is remembered, and needs nobody's permission; the daily timer
    /// does it with nobody signed in.
    async fn look(&self) {
        self.set_busy(Some(Busy::Checking));
        let checked = self.look_inner().await;
        let now = self.world.now().with_timezone(&Utc);
        self.change(|s| {
            s.last_check = Some(LastCheck { at: now, checked });
            s.problem = None;
        });
        self.set_busy(None);
    }

    async fn look_inner(&self) -> Checked {
        let Some(place) = self.world.place().await else {
            return Checked::Failed {
                reason: "This PC has not been set up yet.".into(),
            };
        };
        let releases = match self.world.releases().await {
            Ok(releases) => releases,
            Err(reason) => return Checked::Failed { reason },
        };
        match rules::offer(&place, &self.version(), &releases) {
            Offer::UpToDate => {
                // What a check found earlier is gone; what a person brought on a stick stays.
                self.change(|s| {
                    if s.offer.as_ref().is_some_and(|o| o.how == How::InApp) {
                        s.clear_offer(&self.folder);
                    }
                });
                Checked::UpToDate
            }
            Offer::AfterServer(release) => {
                self.change(|s| {
                    if s.offer.as_ref().is_some_and(|o| o.how == How::InApp) {
                        s.clear_offer(&self.folder);
                    }
                });
                let server = match &place {
                    Place::Client {
                        server: Some(server),
                    } => server.number(),
                    _ => String::new(),
                };
                Checked::AfterServer {
                    version: release.version.number(),
                    server,
                }
            }
            Offer::NoPackage { server } => Checked::NoPackage {
                server: server.number(),
            },
            Offer::ServerUnknown => Checked::ServerUnknown,
            Offer::Update(release) => match self.found(release).await {
                Ok(()) => Checked::Update {
                    version: release.version.number(),
                },
                Err(reason) => Checked::Failed { reason },
            },
        }
    }

    /// A release this PC may take: remember it as the waiting update.
    async fn found(&self, release: &Release) -> Result<(), String> {
        let version = release.version.number();
        let metadata =
            match self.install {
                Some(install) if self.not_here().is_none() => {
                    let url = release
                        .manifest()
                        .ok_or("The release has no list of signed packages.")?;
                    let manifest = self.world.manifest(url).await?;
                    Some(package::of_manifest(&manifest, install).ok_or(
                        "The release has no package for this kind of install.".to_string(),
                    )?)
                }
                _ => None,
            };
        let download = match self.install {
            Some(Install::Deb) => release.package(Install::Deb).map(|a| a.url.clone()),
            _ => None,
        };
        self.change(|s| {
            let same = s
                .offer
                .as_ref()
                .is_some_and(|o| o.version == version && o.how == How::InApp);
            let package = if same {
                s.offer.as_ref().and_then(|o| o.package.clone())
            } else {
                // Another version than the one that waited: its package and its plan go.
                s.clear_offer(&self.folder);
                None
            };
            // "Later" lasts until the next look: found again, it is announced again.
            s.later = None;
            s.offer = Some(Offered {
                version: version.clone(),
                how: How::InApp,
                published_at: release.published_at.clone(),
                notes: release.notes.clone(),
                page: Some(release.page.clone()),
                metadata,
                package,
                download,
            });
            s.missed = None;
        });
        Ok(())
    }

    // ---- a file from a stick ------------------------------------------------------------

    /// "Install from file": the installer and its `.sig` beside it. Verified against the
    /// built-in key, and only then believed about which version it is. It becomes the
    /// waiting update; the person then chooses now, tonight or later as for any other.
    pub async fn from_file(&self, token: &str, path: &Path) -> Result<(), Stop> {
        self.allowed(token).await?;
        let _one = self.one_at_a_time()?;
        let result = self.take_file(path).await;
        self.set_busy(None);
        result.map_err(|stop| self.stopped(stop))
    }

    async fn take_file(&self, path: &Path) -> Result<(), Stop> {
        let install = self.self_updating()?;
        self.set_busy(Some(Busy::Verifying));
        let (verified, _about, bytes) =
            package::verify_file(&self.app, self.key.as_deref(), install, path)?;
        let place = self.world.place().await.ok_or_else(not_set_up)?;
        rules::may_install(&place, &self.version(), &verified.version)
            .map_err(|why| not_this_version(why, &self.running))?;

        // Kept on this PC, signature beside it: the stick can be taken out, and tonight
        // needs neither the stick nor the internet.
        let signature = std::fs::read_to_string(with_sig(path))
            .map_err(|e| Stop::new("refused", format!("The .sig file could not be read: {e}")))?;
        let version = verified.version.number();
        let kept = self.keep_package(&verified.file, &bytes)?;
        let url = tauri::Url::from_file_path(&kept)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| "file:///".into());
        let metadata = package::metadata(&version, &url, &signature);
        self.change(|s| {
            s.offer = Some(Offered {
                version: version.clone(),
                how: How::File,
                published_at: None,
                notes: String::new(),
                page: None,
                metadata: Some(metadata),
                package: Some(kept.clone()),
                download: None,
            });
            s.plan = None;
            s.later = None;
            s.missed = None;
            s.problem = None;
        });
        Ok(())
    }

    fn self_updating(&self) -> Result<Install, Stop> {
        match (self.not_here(), self.install) {
            (None, Some(install)) => Ok(install),
            (Some(NotHere::System), _) => Err(Stop::new(
                "system_install",
                "This copy of Madrasa was installed as a system package and is updated by \
                 the system: download the new .deb and install it.",
            )),
            (Some(NotHere::NoKey), _) => Err(Refusal::NoKey.into()),
            _ => Err(Stop::new(
                "not_installed",
                "This copy of Madrasa was not installed by an installer, so it cannot \
                 replace itself.",
            )),
        }
    }

    /// Write a verified package into the packages folder (emptied first: one waits at most).
    fn keep_package(&self, file_name: &str, bytes: &[u8]) -> Result<PathBuf, Stop> {
        let write = || -> std::io::Result<PathBuf> {
            let folder = self.folder.join(state::PACKAGES);
            if folder.exists() {
                std::fs::remove_dir_all(&folder)?;
            }
            madrasa_api::private::create_private_dir(&self.folder)?;
            std::fs::create_dir_all(&folder)?;
            // The name comes out of a verified signature; even so, only its last part.
            let name = Path::new(file_name)
                .file_name()
                .map(|n| n.to_owned())
                .unwrap_or_else(|| "package".into());
            let path = folder.join(name);
            std::fs::write(&path, bytes)?;
            Ok(path)
        };
        write().map_err(|e| {
            Stop::new(
                "disk",
                format!("The package could not be kept on this PC: {e}"),
            )
        })
    }

    // ---- choosing -----------------------------------------------------------------------

    pub async fn choose(&self, token: &str, choice: Choice) -> Result<(), Stop> {
        let who = self.allowed(token).await?;
        let _one = self.one_at_a_time()?;
        let result = match choice {
            Choice::Later => {
                self.change(|s| {
                    if let Some(offer) = &s.offer {
                        s.later = Some(offer.version.clone());
                    }
                    s.plan = None;
                    s.missed = None;
                    s.problem = None;
                });
                Ok(())
            }
            Choice::Tonight => self.plan_for_tonight(who).await,
            Choice::Now => self.install_now(By::Session(token.to_string()), who).await,
        };
        self.set_busy(None);
        result.map_err(|stop| self.stopped(stop))
    }

    /// Take back a choice of "Tonight".
    pub async fn cancel(&self, token: &str) -> Result<(), Stop> {
        self.allowed(token).await?;
        let _one = self.one_at_a_time()?;
        self.change(|s| s.plan = None);
        Ok(())
    }

    /// Someone who may install updates has read how the last one ended, or what could not
    /// be done: it is not shown again.
    pub async fn acknowledge(&self, token: &str) -> Result<(), Stop> {
        self.allowed(token).await?;
        journal::update(&self.folder, |j| j.seen());
        self.change(|s| {
            s.problem = None;
            s.missed = None;
        });
        Ok(())
    }

    async fn plan_for_tonight(&self, who: Who) -> Result<(), Stop> {
        self.self_updating()?;
        // Downloaded and verified now, so that the night needs no internet.
        let (offer, _bytes) = self.ready_package().await?;
        let at = ShellState::tonight(self.world.now());
        self.change(|s| {
            s.plan = Some(Plan {
                version: offer.version.clone(),
                at,
                by: who,
            });
            s.later = None;
            s.missed = None;
            s.problem = None;
        });
        Ok(())
    }

    /// The waiting update's package, on this PC and verified just now. Downloads it if it is
    /// not here yet.
    async fn ready_package(&self) -> Result<(Offered, Vec<u8>), Stop> {
        let install = self.self_updating()?;
        let offer = state::load(&self.folder)
            .offer
            .ok_or_else(|| Stop::new("nothing", "There is no update waiting."))?;
        let metadata = offer
            .metadata
            .clone()
            .ok_or_else(|| Stop::new("nothing", "This update has no package for this PC."))?;
        let on_disk = offer
            .package
            .as_deref()
            .and_then(|path| std::fs::read(path).ok());
        let bytes = match on_disk {
            Some(bytes) => bytes,
            None => {
                self.set_busy(Some(Busy::Downloading {
                    received: 0,
                    total: None,
                }));
                let busy = BusyHandle(Arc::new(Mutex::new(None)));
                let shown = busy.clone();
                // The download reports from its own task; the screen reads through `busy`.
                let fetched = {
                    let progress = Box::new(move |received: u64, total: Option<u64>| {
                        *shown.0.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((received, total));
                    });
                    let download = self.world.download(&metadata, progress);
                    tokio::pin!(download);
                    loop {
                        tokio::select! {
                            done = &mut download => break done,
                            _ = tokio::time::sleep(std::time::Duration::from_millis(250)) => {
                                if let Some((received, total)) =
                                    *busy.0.lock().unwrap_or_else(|e| e.into_inner())
                                {
                                    self.set_busy(Some(Busy::Downloading { received, total }));
                                }
                            }
                        }
                    }
                };
                fetched?
            }
        };
        self.set_busy(Some(Busy::Verifying));
        // Always, whether it came over the network a second ago or lay on the disk since
        // the afternoon.
        let verified = package::verify(&self.app, self.key.as_deref(), install, &metadata, &bytes)?;
        if verified.version.number() != offer.version {
            return Err(Refusal::VersionMismatch {
                signed: verified.version.number(),
                announced: offer.version.clone(),
            }
            .into());
        }
        let offer = if offer.package.as_deref().is_some_and(Path::exists) {
            offer
        } else {
            let path = self.keep_package(&verified.file, &bytes)?;
            let mut offer = offer;
            offer.package = Some(path);
            let kept = offer.clone();
            self.change(|s| {
                if s.offer.as_ref().is_some_and(|o| o.version == kept.version) {
                    s.offer = Some(kept);
                }
            });
            offer
        };
        Ok((offer, bytes))
    }

    // ---- installing ---------------------------------------------------------------------

    async fn install_now(&self, by: By, who: Who) -> Result<(), Stop> {
        let (offer, bytes) = self.ready_package().await?;
        let metadata = offer.metadata.clone().expect("checked by ready_package");
        let place = self.world.place().await.ok_or_else(not_set_up)?;
        let to = Version::parse(&offer.version)
            .ok_or_else(|| Stop::new("refused", "The package's version cannot be read."))?;
        // Once more at the moment of installing: since the choice, the school server may
        // have changed, or this PC may have been updated by hand.
        rules::may_install(&place, &self.version(), &to)
            .map_err(|why| not_this_version(why, &self.running))?;

        match place {
            Place::Records => {
                self.set_busy(Some(Busy::BackingUp));
                self.world
                    .prepare(&by, &offer.version, offer.how)
                    .await
                    .map_err(|refusal| Stop::new("backup", refusal))?;
            }
            Place::Client { .. } => {
                // No records here: the attempt is this PC's own note.
                let now = self.world.now().with_timezone(&Utc);
                let attempt = Attempt {
                    id: Uuid::now_v7(),
                    from: self.running.clone(),
                    to: Some(offer.version.clone()),
                    how: offer.how,
                    by: Some(who),
                    school_id: None,
                    started_at: now,
                    backup: None,
                    stage: Stage::Prepared,
                    kept_program: None,
                };
                journal::update(&self.folder, |j| j.begin(attempt));
            }
        }

        self.set_busy(Some(Busy::Installing));
        let give_up = |code: &'static str, message: String| {
            // Ends the attempt as "not installed": the program was never replaced.
            let now = self.world.now().with_timezone(&Utc);
            journal::update(&self.folder, |j| {
                j.installing(None);
                j.at_start(&self.running, now);
            });
            Stop::new(code, message)
        };
        let kept = match &self.program {
            Some(program) => match kept::keep(program, &self.running, &self.folder) {
                Ok(kept) => Some(kept.to_string_lossy().into_owned()),
                Err(e) => {
                    return Err(give_up(
                        "keep",
                        format!(
                            "The program in use could not be kept for the way back ({e}), so \
                             the update was not installed. Nothing was changed."
                        ),
                    ))
                }
            },
            None => None,
        };
        journal::update(&self.folder, |j| j.installing(kept));
        self.change(|s| {
            s.plan = None;
            s.later = None;
            s.missed = None;
            s.problem = None;
        });

        if !self.world.stop_service().await {
            self.world.start_service();
            return Err(give_up(
                "install",
                "Madrasa's service did not stop in time, so the update was not installed. \
                 Nothing was changed."
                    .into(),
            ));
        }
        match self.world.install(&metadata, &bytes) {
            Ok(()) => {
                self.world.restart();
                Ok(())
            }
            Err(e) => {
                self.world.start_service();
                Err(give_up(
                    "install",
                    format!("The installer did not run ({e}). Madrasa is the version it was."),
                ))
            }
        }
    }

    // ---- by the clock -------------------------------------------------------------------

    /// Once a minute: run a plan whose hour has come, drop one whose night is over, and
    /// look for a new version if a day has gone by and the school wants that.
    pub async fn tick(&self) {
        let now = self.world.now().with_timezone(&Utc);
        let state = state::load(&self.folder);
        match state.due(now) {
            Due::Missed => {
                self.change(|s| s.miss());
            }
            Due::Now => {
                let Ok(_one) = self.one_at_a_time() else {
                    return;
                };
                let plan = state.plan.clone().expect("due");
                tracing::info!(version = %plan.version, "the update planned for the night starts");
                let result = self
                    .install_now(By::Planned(plan.by.user_id), plan.by.clone())
                    .await;
                self.set_busy(None);
                if let Err(stop) = result {
                    tracing::warn!(code = stop.code, "{}", stop.message);
                    // Not tried again every minute of the night: the person is told.
                    self.change(|s| s.plan = None);
                    self.stopped(stop);
                }
                return;
            }
            Due::NotYet => {}
        }
        if state.check_is_due(now) {
            if self.world.daily_check().await == Some(true) {
                let Ok(_one) = self.one_at_a_time() else {
                    return;
                };
                self.look().await;
            }
            return;
        }
        // A client PC whose school server has gone ahead is offered the server's version
        // the same minute, not at tomorrow's look (ADR 0015 §4). Once for each version of
        // the server, and only where the school lets its PCs look by themselves.
        let Some(Place::Client {
            server: Some(server),
        }) = self.world.place().await
        else {
            return;
        };
        let server = server.number();
        let behind = Version::parse(&server).is_some_and(|s| s.is_newer_than(&self.version()));
        let waiting = state
            .offer
            .as_ref()
            .is_some_and(|o| same(&o.version, &server));
        let looked = self
            .looked_for_server
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == Some(server.as_str());
        if !behind || waiting || looked || self.world.daily_check().await != Some(true) {
            return;
        }
        let Ok(_one) = self.one_at_a_time() else {
            return;
        };
        *self
            .looked_for_server
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(server);
        self.look().await;
    }

    // ---- at the start -------------------------------------------------------------------

    /// The service is up. What an update left behind is tidied: after one that is done, the
    /// kept program and the package go.
    pub fn after_good_start(&self) {
        if let Some(program) = &self.program {
            kept::sweep(program);
        }
        // The service is up under this program, so no update is half way: the program kept
        // for the way back has done its work (the update stands, or it was put back).
        if journal::load(&self.folder).attempt.is_none() {
            kept::discard(&self.folder);
        }
        // An update that is installed, however it came, is no longer waiting.
        self.change(|s| {
            let installed = s.offer.as_ref().is_some_and(|o| {
                Version::parse(&o.version).is_none_or(|v| !v.is_newer_than(&self.version()))
            });
            if installed {
                s.clear_offer(&self.folder);
                s.missed = None;
            }
        });
    }

    /// A client PC has no records to open: its start is what closes its journal.
    pub fn client_started(&self) {
        let now = self.world.now().with_timezone(&Utc);
        journal::update(&self.folder, |j| {
            j.at_start(&self.running, now);
            j.ready(Opened::AsItWas, &self.running, now);
        });
        self.after_good_start();
    }

    /// The service did not come up. If that is because this program, newly installed, could
    /// not bring the school's records to its version, the records are already as they were
    /// (`madrasa_db::guard`), and the program kept before the update is put back now.
    /// `true`: it was put back and Madrasa is restarting as the version it was.
    pub fn after_failed_start(&self) -> bool {
        let journal = journal::load(&self.folder);
        let Some(ended) = journal.outcome.as_ref() else {
            return false;
        };
        let gave_up = !matches!(
            ended.result,
            EndedAs::Done | EndedAs::NotInstalled | EndedAs::BackupRefused
        );
        let ours = journal.attempt.is_none()
            && gave_up
            && same(&ended.running, &self.running)
            && !same(&ended.attempt.from, &self.running);
        let (Some(kept), Some(program), true) =
            (ended.attempt.kept_program.as_deref(), &self.program, ours)
        else {
            return false;
        };
        let kept = Path::new(kept);
        match kept::version_of(kept) {
            Ok(version) if same(&version, &ended.attempt.from) => {}
            Ok(version) => {
                tracing::error!(%version, "the kept program is not the version the update began from; it is not put back");
                return false;
            }
            Err(e) => {
                tracing::error!(error = %e, "the program kept before the update cannot be used");
                return false;
            }
        }
        match kept::put_back(kept, program) {
            Ok(version) => {
                tracing::warn!(%version, "the update did not happen: the previous program is put back and Madrasa restarts");
                self.world.restart();
                true
            }
            Err(e) => {
                tracing::error!(error = %e, "the previous program could not be put back");
                false
            }
        }
    }
}

/// Bytes received so far, and how many there will be if the server said.
type Received = (u64, Option<u64>);

#[derive(Clone)]
struct BusyHandle(Arc<Mutex<Option<Received>>>);

fn same(a: &str, b: &str) -> bool {
    match (Version::parse(a), Version::parse(b)) {
        (Some(a), Some(b)) => a.same_number(&b),
        _ => false,
    }
}

fn with_sig(path: &Path) -> PathBuf {
    let mut sig = path.as_os_str().to_os_string();
    sig.push(".sig");
    PathBuf::from(sig)
}

fn not_set_up() -> Stop {
    Stop::new("not_set_up", "This PC has not been set up yet.")
}

fn not_this_version(why: NotThisVersion, running: &str) -> Stop {
    match why {
        NotThisVersion::NotNewer => Stop::new(
            "not_newer",
            format!("This package is not newer than the version in use, {running}."),
        ),
        NotThisVersion::AheadOfServer { server } => Stop::new(
            "ahead_of_server",
            format!(
                "The school server runs version {server}. A client PC never runs a newer \
                 version than its server: update the server first."
            ),
        ),
        NotThisVersion::ServerUnknown => Stop::new(
            "server_unknown",
            "The school server could not be asked which version it runs. A client PC is \
             only updated to its server's version: try again when the server is reachable.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::package::tests::{app, folder, package, Signer};
    use chrono::{Duration, TimeZone};
    use madrasa_core::update::Asset;
    use std::collections::HashMap;
    use tauri::test::MockRuntime;

    /// A version no real release will carry for a long time, so these tests do not need
    /// touching when Madrasa's own version moves.
    const NEWER: &str = "99.1.0";
    const NEWEST: &str = "99.2.0";
    const TOKEN: &str = "a-session-token";

    type Installer = Box<dyn Fn(&serde_json::Value, &[u8]) -> Result<(), String> + Send + Sync>;

    /// The world outside this PC's update files, answering from memory and writing down
    /// what it was asked to do, in order.
    struct FakeWorld {
        now: Mutex<DateTime<Local>>,
        place: Mutex<Option<Place>>,
        releases: Mutex<Result<Vec<Release>, String>>,
        manifests: Mutex<HashMap<String, serde_json::Value>>,
        packages: Mutex<HashMap<String, Vec<u8>>>,
        asked: Mutex<Asked>,
        daily: Mutex<Option<bool>>,
        backup: Mutex<Result<(), String>>,
        stops: Mutex<bool>,
        installer: Mutex<Installer>,
        did: Mutex<Vec<String>>,
    }

    fn ayesha() -> Who {
        Who {
            user_id: Uuid::from_u128(7),
            name: "Ayesha Khan".into(),
        }
    }

    impl FakeWorld {
        fn new(place: Place) -> FakeWorld {
            FakeWorld {
                // Ten in the morning of a school day.
                now: Mutex::new(Local.with_ymd_and_hms(2026, 12, 28, 10, 0, 0).unwrap()),
                place: Mutex::new(Some(place)),
                releases: Mutex::new(Ok(Vec::new())),
                manifests: Mutex::new(HashMap::new()),
                packages: Mutex::new(HashMap::new()),
                asked: Mutex::new(Asked::Yes(ayesha())),
                daily: Mutex::new(Some(true)),
                backup: Mutex::new(Ok(())),
                stops: Mutex::new(true),
                installer: Mutex::new(Box::new(|_, _| Ok(()))),
                did: Mutex::new(Vec::new()),
            }
        }

        fn did(&self) -> Vec<String> {
            self.did.lock().unwrap().clone()
        }

        fn note(&self, what: impl Into<String>) {
            self.did.lock().unwrap().push(what.into());
        }

        fn forget(&self) {
            self.did.lock().unwrap().clear();
        }

        fn later(&self, by: Duration) {
            let mut now = self.now.lock().unwrap();
            *now += by;
        }

        /// Publish a release the way the Release workflow does: the installers, their
        /// signatures in the manifest, and the notes. Returns the AppImage's bytes.
        fn publish(&self, signer: &Signer, version: &str, notes: &str) -> Vec<u8> {
            let base = format!("https://example.invalid/v{version}");
            let appimage = format!("Madrasa_{version}_amd64.AppImage");
            let deb = format!("Madrasa_{version}_amd64.deb");
            let mut bytes = package();
            bytes.extend_from_slice(version.as_bytes());
            let manifest = serde_json::json!({
                "version": version,
                "notes": notes,
                "platforms": {
                    Install::AppImage.target(package::arch()): {
                        "url": format!("{base}/{appimage}"),
                        "signature": signer.sign(&bytes, &appimage, Some(version)),
                    },
                    Install::Deb.target(package::arch()): {
                        "url": format!("{base}/{deb}"),
                        "signature": signer.sign(&bytes, &deb, Some(version)),
                    },
                }
            });
            self.manifests
                .lock()
                .unwrap()
                .insert(format!("{base}/latest.json"), manifest);
            self.packages
                .lock()
                .unwrap()
                .insert(format!("{base}/{appimage}"), bytes.clone());
            let asset = |name: &str| Asset {
                name: name.to_string(),
                url: format!("{base}/{name}"),
                size: bytes.len() as u64,
            };
            let release = Release {
                tag: format!("v{version}"),
                version: Version::parse(version).unwrap(),
                prerelease: false,
                published_at: Some("2027-01-05T06:00:00Z".into()),
                notes: notes.into(),
                page: format!("https://example.invalid/releases/v{version}"),
                assets: vec![asset("latest.json"), asset(&appimage), asset(&deb)],
            };
            let mut releases = self.releases.lock().unwrap();
            match &mut *releases {
                Ok(list) => list.insert(0, release),
                Err(_) => *releases = Ok(vec![release]),
            }
            bytes
        }
    }

    impl World for FakeWorld {
        fn now(&self) -> DateTime<Local> {
            *self.now.lock().unwrap()
        }
        fn place(&self) -> Fut<'_, Option<Place>> {
            Box::pin(async { self.place.lock().unwrap().clone() })
        }
        fn releases(&self) -> Fut<'_, Result<Vec<Release>, String>> {
            Box::pin(async {
                self.note("releases");
                self.releases.lock().unwrap().clone()
            })
        }
        fn manifest<'a>(&'a self, url: &'a str) -> Fut<'a, Result<serde_json::Value, String>> {
            Box::pin(async move {
                self.manifests
                    .lock()
                    .unwrap()
                    .get(url)
                    .cloned()
                    .ok_or_else(|| "no such manifest".to_string())
            })
        }
        fn download<'a>(
            &'a self,
            metadata: &'a serde_json::Value,
            progress: Box<dyn Fn(u64, Option<u64>) + Send + Sync>,
        ) -> Fut<'a, Result<Vec<u8>, Stop>> {
            Box::pin(async move {
                self.note("download");
                let url = metadata["url"].as_str().unwrap_or_default();
                let bytes = self
                    .packages
                    .lock()
                    .unwrap()
                    .get(url)
                    .cloned()
                    .ok_or_else(|| Stop::new("download", "The package could not be downloaded."))?;
                progress(bytes.len() as u64, Some(bytes.len() as u64));
                Ok(bytes)
            })
        }
        fn may_install<'a>(&'a self, token: &'a str) -> Fut<'a, Asked> {
            Box::pin(async move {
                if token == TOKEN {
                    self.asked.lock().unwrap().clone()
                } else {
                    Asked::SignedOut
                }
            })
        }
        fn daily_check(&self) -> Fut<'_, Option<bool>> {
            Box::pin(async { *self.daily.lock().unwrap() })
        }
        fn prepare<'a>(&'a self, by: &'a By, to: &'a str, how: How) -> Fut<'a, Result<(), String>> {
            Box::pin(async move {
                let by = match by {
                    By::Session(_) => "someone signed in".to_string(),
                    By::Planned(user) => format!("the plan of user {}", user.as_u128()),
                };
                self.note(format!("backup for {to} ({how:?}) asked by {by}"));
                self.backup.lock().unwrap().clone()
            })
        }
        fn stop_service(&self) -> Fut<'_, bool> {
            Box::pin(async {
                self.note("stop the service");
                *self.stops.lock().unwrap()
            })
        }
        fn start_service(&self) {
            self.note("start the service again");
        }
        fn install(&self, metadata: &serde_json::Value, bytes: &[u8]) -> Result<(), String> {
            self.note(format!(
                "install {}",
                metadata["version"].as_str().unwrap_or("?")
            ));
            (self.installer.lock().unwrap())(metadata, bytes)
        }
        fn restart(&self) {
            self.note("restart");
        }
    }

    /// A PC with Madrasa installed as an AppImage (or as `install`), its data folder, and
    /// the world around it.
    struct Pc {
        // Kept alive: the updater plugin lives in it.
        app: tauri::App<MockRuntime>,
        signer: Signer,
        key: String,
        world: Arc<FakeWorld>,
        updates: Updates<MockRuntime>,
        folder: PathBuf,
        program: PathBuf,
    }

    const OLD_PROGRAM: &[u8] = b"\x7fELF the program in use";

    fn pc(install: Option<Install>, place: Place) -> Pc {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let dir = folder("flow");
        let program = dir.join("Madrasa.AppImage");
        std::fs::write(&program, OLD_PROGRAM).unwrap();
        let world = Arc::new(FakeWorld::new(place));
        let folder = dir.join("data").join("updates");
        let updates = Updates::new(
            app.handle().clone(),
            folder.clone(),
            Some(key.clone()),
            install,
            install
                .filter(|i| i.updates_itself())
                .map(|_| Program::File(program.clone())),
            world.clone(),
        );
        Pc {
            app,
            signer,
            key,
            world,
            updates,
            folder,
            program,
        }
    }

    fn server() -> Pc {
        pc(Some(Install::AppImage), Place::Records)
    }

    fn run<F: Future>(work: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(work)
    }

    fn index(did: &[String], what: &str) -> usize {
        did.iter()
            .position(|d| d.starts_with(what))
            .unwrap_or_else(|| panic!("{what:?} did not happen: {did:?}"))
    }

    #[test]
    fn a_check_finds_the_new_version_and_shows_its_notes_before_anything_is_installed() {
        let pc = server();
        run(async {
            let before = pc.updates.status().await;
            assert_eq!(before.version, madrasa_api::VERSION);
            assert_eq!(before.place, Some("records"));
            assert_eq!(
                (before.not_here, before.offer, before.last_check),
                (None, None, None)
            );

            // Nothing published: up to date.
            pc.updates.check_now(TOKEN).await.unwrap();
            let status = pc.updates.status().await;
            assert_eq!(status.last_check.unwrap().checked, Checked::UpToDate);
            assert_eq!(status.offer, None);

            pc.world
                .publish(&pc.signer, NEWER, "What is new\n- In-app updates");
            pc.updates.check_now(TOKEN).await.unwrap();
            let status = pc.updates.status().await;
            assert_eq!(
                status.last_check.unwrap().checked,
                Checked::Update {
                    version: NEWER.into()
                }
            );
            let offer = status.offer.expect("offered");
            assert_eq!(offer.version, NEWER);
            assert_eq!(offer.notes, "What is new\n- In-app updates");
            assert_eq!(offer.how, How::InApp);
            assert!(offer.announce);
            assert!(!offer.ready, "looking downloads nothing");
            assert_eq!(status.busy, None);
            // Looking is all that happened.
            let did = pc.world.did();
            assert!(did.iter().all(|d| d == "releases"), "{did:?}");
            assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);

            // The list cannot be read (no internet): said, and the offer found before stays.
            *pc.world.releases.lock().unwrap() = Err("GitHub could not be reached.".into());
            pc.updates.check_now(TOKEN).await.unwrap();
            let status = pc.updates.status().await;
            assert_eq!(
                status.last_check.unwrap().checked,
                Checked::Failed {
                    reason: "GitHub could not be reached.".into()
                }
            );
            assert_eq!(status.offer.unwrap().version, NEWER);
        });
    }

    #[test]
    fn only_someone_who_may_install_updates_can_do_any_of_it() {
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.world.forget();
            let stick = pc.folder.join("stick.AppImage");

            for (answer, code) in [
                (Asked::No, "not_allowed"),
                (Asked::SignedOut, "signed_out"),
                (Asked::Unreachable, "cannot_ask"),
            ] {
                *pc.world.asked.lock().unwrap() = answer;
                let refused = [
                    pc.updates.check_now(TOKEN).await,
                    pc.updates.choose(TOKEN, Choice::Now).await,
                    pc.updates.choose(TOKEN, Choice::Tonight).await,
                    pc.updates.choose(TOKEN, Choice::Later).await,
                    pc.updates.cancel(TOKEN).await,
                    pc.updates.acknowledge(TOKEN).await,
                    pc.updates.from_file(TOKEN, &stick).await,
                ];
                for (n, result) in refused.iter().enumerate() {
                    assert_eq!(result.as_ref().unwrap_err().code, code, "action {n}");
                }
            }
            // Someone else's token, or none.
            *pc.world.asked.lock().unwrap() = Asked::Yes(ayesha());
            assert_eq!(
                pc.updates.choose("", Choice::Now).await.unwrap_err().code,
                "signed_out"
            );

            // None of it did anything: no look, no download, no backup, no install.
            assert_eq!(pc.world.did(), Vec::<String>::new());
            let status = pc.updates.status().await;
            assert!(status.offer.unwrap().announce, "nobody said later");
            assert_eq!(status.plan, None);
            assert_eq!(journal::load(&pc.folder), journal::Journal::default());
            assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
        });
    }

    #[test]
    fn install_now_verifies_backs_up_keeps_the_program_stops_the_service_and_only_then_installs() {
        let pc = server();
        run(async {
            let bytes = pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.world.forget();
            // What the installer sees when it is called.
            let folder = pc.folder.clone();
            let seen = Arc::new(Mutex::new(None));
            let saw = seen.clone();
            let expected = bytes.clone();
            *pc.world.installer.lock().unwrap() = Box::new(move |_, given| {
                assert_eq!(given, expected.as_slice(), "the verified package, whole");
                let journal = journal::load(&folder);
                let attempt = journal.attempt.expect("an attempt is open");
                let kept = attempt.kept_program.clone().expect("the program was kept");
                *saw.lock().unwrap() =
                    Some((attempt.stage, kept::version_of(Path::new(&kept)).unwrap()));
                Ok(())
            });
            // The backend opens the attempt when it makes the backup; play that part.
            journal::update(&pc.folder, |j| {
                j.begin(Attempt {
                    id: Uuid::now_v7(),
                    from: madrasa_api::VERSION.into(),
                    to: Some(NEWER.into()),
                    how: How::InApp,
                    by: Some(ayesha()),
                    school_id: None,
                    started_at: Utc::now(),
                    backup: None,
                    stage: Stage::Prepared,
                    kept_program: None,
                })
            });

            pc.updates.choose(TOKEN, Choice::Now).await.unwrap();

            let did = pc.world.did();
            let backup = index(&did, "backup for 99.1.0 (InApp) asked by someone signed in");
            let stop = index(&did, "stop the service");
            let install = index(&did, "install 99.1.0");
            let restart = index(&did, "restart");
            assert!(index(&did, "download") < backup, "{did:?}");
            assert!(
                backup < stop && stop < install && install < restart,
                "{did:?}"
            );
            assert_eq!(
                *seen.lock().unwrap(),
                Some((Stage::Installing, madrasa_api::VERSION.to_string())),
                "at the installer: the journal says installing, and the old program is kept"
            );
            // The kept program is the one that was in use, byte for byte.
            let kept = journal::load(&pc.folder)
                .attempt
                .unwrap()
                .kept_program
                .unwrap();
            let kept_file = Path::new(&kept).join("program").join("Madrasa.AppImage");
            assert_eq!(std::fs::read(kept_file).unwrap(), OLD_PROGRAM);
        });
    }

    #[test]
    fn without_a_good_backup_nothing_is_installed() {
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            *pc.world.backup.lock().unwrap() =
                Err("The backup made before the update did not pass its check.".into());

            let stop = pc.updates.choose(TOKEN, Choice::Now).await.unwrap_err();
            assert_eq!(stop.code, "backup");
            assert!(stop.message.contains("did not pass its check"));

            let did = pc.world.did();
            assert!(did.iter().any(|d| d.starts_with("backup for")), "{did:?}");
            for never in ["stop the service", "install", "restart"] {
                assert!(
                    !did.iter().any(|d| d.starts_with(never)),
                    "{never}: {did:?}"
                );
            }
            assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
            assert!(
                !pc.folder.join(kept::FOLDER).exists(),
                "nothing was kept: nothing began"
            );
            // The screen says it, and the update is still there to choose again.
            let status = pc.updates.status().await;
            assert_eq!(status.problem.unwrap().code, "backup");
            assert_eq!(status.offer.unwrap().version, NEWER);
            assert_eq!(status.busy, None);
        });
    }

    #[test]
    fn a_download_that_is_not_ours_is_refused_and_nothing_is_touched() {
        // Changed on the way; signed by someone else; not signed at all.
        for case in ["altered", "other key", "unsigned"] {
            let pc = server();
            run(async {
                let bytes = pc.world.publish(&pc.signer, NEWER, "notes");
                let url =
                    format!("https://example.invalid/v{NEWER}/Madrasa_{NEWER}_amd64.AppImage");
                let manifest_url = format!("https://example.invalid/v{NEWER}/latest.json");
                let target = Install::AppImage.target(package::arch());
                match case {
                    "altered" => {
                        let mut changed = bytes.clone();
                        changed[100] ^= 1;
                        pc.world.packages.lock().unwrap().insert(url, changed);
                    }
                    "other key" => {
                        let theirs = Signer::new();
                        let name = format!("Madrasa_{NEWER}_amd64.AppImage");
                        let signature = theirs.sign(&bytes, &name, Some(NEWER));
                        pc.world
                            .manifests
                            .lock()
                            .unwrap()
                            .get_mut(&manifest_url)
                            .unwrap()["platforms"][&target]["signature"] = signature.into();
                    }
                    _ => {
                        pc.world
                            .manifests
                            .lock()
                            .unwrap()
                            .get_mut(&manifest_url)
                            .unwrap()["platforms"][&target]["signature"] = "".into();
                    }
                }
                pc.updates.check_now(TOKEN).await.unwrap();
                pc.world.forget();

                for choice in [Choice::Now, Choice::Tonight] {
                    let stop = pc.updates.choose(TOKEN, choice).await.unwrap_err();
                    assert_eq!(stop.code, "refused", "{case}: {}", stop.message);
                }
                let did = pc.world.did();
                assert!(did.iter().all(|d| d == "download"), "{case}: {did:?}");
                assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
                assert!(
                    !pc.folder.join(state::PACKAGES).exists(),
                    "{case}: not kept"
                );
                assert!(!pc.folder.join(kept::FOLDER).exists(), "{case}");
                let status = pc.updates.status().await;
                assert_eq!(status.plan, None, "{case}");
                assert_eq!(status.problem.unwrap().code, "refused", "{case}");
                assert_eq!(journal::load(&pc.folder), journal::Journal::default());
            });
        }
    }

    /// Put an installer and its `.sig` on a "stick".
    fn stick(pc: &Pc, signer: &Signer, version: &str, sign: bool) -> PathBuf {
        let dir = pc.folder.parent().unwrap().parent().unwrap().join("stick");
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("Madrasa_{version}_amd64.AppImage");
        let mut bytes = package();
        bytes.extend_from_slice(version.as_bytes());
        let path = dir.join(&name);
        std::fs::write(&path, &bytes).unwrap();
        let sig = with_sig(&path);
        if sign {
            std::fs::write(&sig, signer.sign(&bytes, &name, Some(version))).unwrap();
        } else {
            let _ = std::fs::remove_file(&sig);
        }
        path
    }

    #[test]
    fn a_file_from_a_stick_goes_through_the_same_check_and_the_same_install() {
        let pc = server();
        run(async {
            // Without its signature, with someone else's, or changed: refused.
            let unsigned = stick(&pc, &pc.signer, NEWER, false);
            let stop = pc.updates.from_file(TOKEN, &unsigned).await.unwrap_err();
            assert_eq!(stop.code, "refused", "{}", stop.message);

            let theirs = stick(&pc, &Signer::new(), NEWER, true);
            let stop = pc.updates.from_file(TOKEN, &theirs).await.unwrap_err();
            assert_eq!(stop.code, "refused", "{}", stop.message);

            let changed = stick(&pc, &pc.signer, NEWER, true);
            let mut bytes = std::fs::read(&changed).unwrap();
            bytes[50] ^= 1;
            std::fs::write(&changed, bytes).unwrap();
            let stop = pc.updates.from_file(TOKEN, &changed).await.unwrap_err();
            assert_eq!(stop.code, "refused", "{}", stop.message);

            // Ours, and older than what runs: not an update.
            let old = stick(&pc, &pc.signer, "0.1.0", true);
            let stop = pc.updates.from_file(TOKEN, &old).await.unwrap_err();
            assert_eq!(stop.code, "not_newer");

            assert_eq!(pc.updates.status().await.offer, None);
            assert!(!pc.folder.join(state::PACKAGES).exists());

            // Ours and newer: it waits like any other update, with the same three choices.
            let good = stick(&pc, &pc.signer, NEWER, true);
            pc.updates.from_file(TOKEN, &good).await.unwrap();
            let status = pc.updates.status().await;
            let offer = status.offer.unwrap();
            assert_eq!((offer.version.as_str(), offer.how), (NEWER, How::File));
            assert!(offer.ready && offer.announce);
            assert_eq!(status.problem, None);

            // The stick is taken out. Installing needs neither it nor the internet.
            std::fs::remove_dir_all(good.parent().unwrap()).unwrap();
            pc.world.forget();
            pc.updates.choose(TOKEN, Choice::Now).await.unwrap();
            let did = pc.world.did();
            assert!(
                !did.iter().any(|d| d == "download" || d == "releases"),
                "{did:?}"
            );
            let backup = index(&did, "backup for 99.1.0 (File)");
            assert!(backup < index(&did, "install 99.1.0"), "{did:?}");

            // A package tampered with while it waited on this PC is caught at the install.
            let again = server();
            let good = stick(&again, &again.signer, NEWER, true);
            again.updates.from_file(TOKEN, &good).await.unwrap();
            let waiting = again
                .folder
                .join(state::PACKAGES)
                .join(format!("Madrasa_{NEWER}_amd64.AppImage"));
            let mut bytes = std::fs::read(&waiting).unwrap();
            bytes[10] ^= 1;
            std::fs::write(&waiting, bytes).unwrap();
            let stop = again.updates.choose(TOKEN, Choice::Now).await.unwrap_err();
            assert_eq!(stop.code, "refused");
            assert!(!again.world.did().iter().any(|d| d.starts_with("install")));
        });
    }

    #[test]
    fn tonight_downloads_now_and_installs_at_eleven_if_the_chooser_still_may() {
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.updates.choose(TOKEN, Choice::Tonight).await.unwrap();

            let status = pc.updates.status().await;
            let plan = status.plan.clone().expect("planned");
            assert_eq!(plan.version, NEWER);
            assert_eq!(plan.by, ayesha());
            let eleven = Local.with_ymd_and_hms(2026, 12, 28, 23, 0, 0).unwrap();
            assert_eq!(plan.at, eleven.with_timezone(&Utc));
            let offer = status.offer.unwrap();
            assert!(offer.ready, "downloaded and verified in the daytime");
            assert!(!offer.announce, "it is planned: nothing to announce");
            let did = pc.world.did();
            assert!(
                !did.iter()
                    .any(|d| d.starts_with("backup") || d.starts_with("install")),
                "{did:?}"
            );

            // The afternoon passes; the daily look is not due again either.
            pc.world.forget();
            pc.world.later(Duration::hours(12));
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), Vec::<String>::new());

            // Eleven. Nobody is signed in: the backend is asked in the chooser's name.
            pc.world.later(Duration::hours(1) + Duration::minutes(1));
            pc.updates.tick().await;
            let did = pc.world.did();
            let backup = index(
                &did,
                "backup for 99.1.0 (InApp) asked by the plan of user 7",
            );
            assert!(backup < index(&did, "stop the service"), "{did:?}");
            assert!(index(&did, "stop the service") < index(&did, "install 99.1.0"));
            assert!(
                !did.iter().any(|d| d == "download"),
                "no internet needed at night: {did:?}"
            );
            assert_eq!(pc.updates.status().await.plan, None);
        });

        // The chooser is no longer an administrator by the evening: the backend refuses.
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.updates.choose(TOKEN, Choice::Tonight).await.unwrap();
            *pc.world.backup.lock().unwrap() =
                Err("The person who planned this update can no longer install updates.".into());
            pc.world.forget();
            pc.world.later(Duration::hours(13) + Duration::minutes(1));
            pc.updates.tick().await;
            let did = pc.world.did();
            assert!(
                !did.iter()
                    .any(|d| d.starts_with("install") || d.starts_with("stop")),
                "{did:?}"
            );
            let status = pc.updates.status().await;
            assert_eq!(
                status.plan, None,
                "not tried again every minute of the night"
            );
            assert_eq!(status.problem.unwrap().code, "backup");
            pc.world.forget();
            pc.world.later(Duration::minutes(1));
            pc.updates.tick().await;
            assert!(!pc.world.did().iter().any(|d| d.starts_with("backup")));
            assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
        });

        // Taken back in the afternoon: nothing happens at eleven.
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.updates.choose(TOKEN, Choice::Tonight).await.unwrap();
            pc.updates.cancel(TOKEN).await.unwrap();
            assert!(pc.updates.status().await.offer.unwrap().announce);
            *pc.world.daily.lock().unwrap() = Some(false);
            pc.world.forget();
            pc.world.later(Duration::hours(13) + Duration::minutes(1));
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), Vec::<String>::new());
        });
    }

    #[test]
    fn a_night_that_was_missed_is_not_made_up_for_in_the_school_day() {
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.updates.choose(TOKEN, Choice::Tonight).await.unwrap();
            *pc.world.daily.lock().unwrap() = Some(false);
            pc.world.forget();

            // The PC was switched off for the night and Madrasa opens at eight.
            pc.world.later(Duration::hours(22));
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), Vec::<String>::new(), "nothing is installed");
            let status = pc.updates.status().await;
            assert_eq!(status.plan, None);
            assert_eq!(status.missed.unwrap().version, NEWER);
            let offer = status.offer.unwrap();
            assert!(
                offer.announce && offer.ready,
                "they are asked again; no second download"
            );

            pc.updates.acknowledge(TOKEN).await.unwrap();
            assert_eq!(pc.updates.status().await.missed, None);
        });
    }

    #[test]
    fn later_is_quiet_until_the_next_look_finds_the_update_again() {
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            pc.updates.choose(TOKEN, Choice::Later).await.unwrap();
            let offer = pc.updates.status().await.offer.unwrap();
            assert!(!offer.announce);
            assert_eq!(offer.version, NEWER, "still there in Settings");
            // Nothing is asked again by the clock alone: the afternoon passes quietly.
            pc.world.later(Duration::hours(6));
            pc.updates.tick().await;
            assert!(!pc.updates.status().await.offer.unwrap().announce);
            // The next day's look finds it again, and says so again.
            pc.world.later(Duration::hours(18));
            pc.updates.tick().await;
            let offer = pc.updates.status().await.offer.unwrap();
            assert_eq!((offer.version.as_str(), offer.announce), (NEWER, true));
            let did = pc.world.did();
            assert!(did.iter().all(|d| d == "releases"), "{did:?}");
            // Where the school turned the daily look off, later means until someone looks.
            pc.updates.choose(TOKEN, Choice::Later).await.unwrap();
            *pc.world.daily.lock().unwrap() = Some(false);
            pc.world.later(Duration::hours(72));
            pc.updates.tick().await;
            assert!(!pc.updates.status().await.offer.unwrap().announce);

            pc.world.publish(&pc.signer, NEWEST, "newer notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            let offer = pc.updates.status().await.offer.unwrap();
            assert_eq!((offer.version.as_str(), offer.announce), (NEWEST, true));
            assert_eq!(offer.notes, "newer notes");
        });
    }

    #[test]
    fn madrasa_looks_by_itself_once_a_day_and_only_if_the_school_wants_it() {
        let pc = server();
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            // Turned off in Settings → Updates.
            *pc.world.daily.lock().unwrap() = Some(false);
            pc.updates.tick().await;
            // The school could not be asked (the server is out of reach).
            *pc.world.daily.lock().unwrap() = None;
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), Vec::<String>::new());
            assert_eq!(pc.updates.status().await.offer, None);

            // On (as it is from the start): nobody is signed in, and it looks.
            *pc.world.daily.lock().unwrap() = Some(true);
            *pc.world.asked.lock().unwrap() = Asked::SignedOut;
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), ["releases"]);
            assert_eq!(pc.updates.status().await.offer.unwrap().version, NEWER);

            // Not again a minute later, nor that afternoon; again the next day.
            pc.world.later(Duration::minutes(1));
            pc.updates.tick().await;
            pc.world.later(Duration::hours(6));
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), ["releases"]);
            pc.world.later(Duration::hours(18));
            pc.updates.tick().await;
            assert_eq!(pc.world.did(), ["releases", "releases"]);
            // Looking never installs.
            assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
        });
    }

    #[test]
    fn a_client_pc_whose_server_has_gone_ahead_is_offered_its_version_the_same_minute() {
        let at = |server: &str| Place::Client {
            server: Version::parse(server),
        };
        let first = pc(Some(Install::AppImage), at(madrasa_api::VERSION));
        run(async {
            // Two releases are out; the school server still runs this PC's version.
            first.world.publish(&first.signer, NEWER, "notes");
            first.world.publish(&first.signer, NEWEST, "newer notes");
            first.updates.tick().await;
            assert_eq!(first.world.did(), ["releases"]);
            assert_eq!(first.updates.status().await.offer, None);

            // An hour later the server is updated, to the first of the two. This PC is
            // offered exactly that version at its next minute, not the newest one, and
            // not tomorrow.
            first.world.later(Duration::hours(1));
            *first.world.place.lock().unwrap() = Some(at(NEWER));
            first.updates.tick().await;
            let offer = first.updates.status().await.offer.unwrap();
            assert_eq!((offer.version.as_str(), offer.announce), (NEWER, true));
            // It does not look again every minute.
            first.world.forget();
            for _ in 0..3 {
                first.world.later(Duration::minutes(1));
                first.updates.tick().await;
            }
            assert_eq!(first.world.did(), Vec::<String>::new());
        });

        // Where the school turned the daily look off, this PC does not go out by itself:
        // the frame says it is behind (the proxy knows that without the internet), and a
        // person looks or brings a file.
        let quiet = pc(Some(Install::AppImage), at(madrasa_api::VERSION));
        run(async {
            quiet.world.publish(&quiet.signer, NEWER, "notes");
            quiet.updates.check_now(TOKEN).await.unwrap();
            quiet.world.forget();
            *quiet.world.daily.lock().unwrap() = Some(false);
            *quiet.world.place.lock().unwrap() = Some(at(NEWER));
            quiet.world.later(Duration::hours(1));
            quiet.updates.tick().await;
            assert_eq!(quiet.world.did(), Vec::<String>::new());
            assert_eq!(quiet.updates.status().await.offer, None);
            quiet.updates.check_now(TOKEN).await.unwrap();
            assert_eq!(quiet.updates.status().await.offer.unwrap().version, NEWER);
        });
    }

    #[test]
    fn a_client_pc_never_goes_ahead_of_its_school_server() {
        let at = |server: Option<&str>| Place::Client {
            server: server.map(|v| Version::parse(v).unwrap()),
        };
        let pc = pc(Some(Install::AppImage), at(Some(madrasa_api::VERSION)));
        run(async {
            pc.world.publish(&pc.signer, NEWER, "notes");
            // The server still runs the old version: the update exists and is not offered.
            pc.updates.check_now(TOKEN).await.unwrap();
            let status = pc.updates.status().await;
            assert_eq!(status.place, Some("client"));
            assert_eq!(
                status.last_check.unwrap().checked,
                Checked::AfterServer {
                    version: NEWER.into(),
                    server: madrasa_api::VERSION.into()
                }
            );
            assert_eq!(status.offer, None);
            // Not from a stick either.
            let file = stick(&pc, &pc.signer, NEWER, true);
            let stop = pc.updates.from_file(TOKEN, &file).await.unwrap_err();
            assert_eq!(stop.code, "ahead_of_server");
            // And not while the server cannot be asked.
            *pc.world.place.lock().unwrap() = Some(at(None));
            pc.updates.check_now(TOKEN).await.unwrap();
            assert_eq!(
                pc.updates.status().await.last_check.unwrap().checked,
                Checked::ServerUnknown
            );
            let stop = pc.updates.from_file(TOKEN, &file).await.unwrap_err();
            assert_eq!(stop.code, "server_unknown");

            // The server has the update: now it is this PC's turn.
            *pc.world.place.lock().unwrap() = Some(at(Some(NEWER)));
            pc.updates.check_now(TOKEN).await.unwrap();
            assert_eq!(pc.updates.status().await.offer.unwrap().version, NEWER);

            // Chosen, and the server is rolled back before it installs: refused again.
            *pc.world.place.lock().unwrap() = Some(at(Some(madrasa_api::VERSION)));
            let stop = pc.updates.choose(TOKEN, Choice::Now).await.unwrap_err();
            assert_eq!(stop.code, "ahead_of_server");
            assert!(!pc.world.did().iter().any(|d| d.starts_with("install")));

            *pc.world.place.lock().unwrap() = Some(at(Some(NEWER)));
            pc.world.forget();
            pc.updates.choose(TOKEN, Choice::Now).await.unwrap();
            let did = pc.world.did();
            // No records on a client PC: no backup. The rest is the same.
            assert!(!did.iter().any(|d| d.starts_with("backup")), "{did:?}");
            assert!(index(&did, "stop the service") < index(&did, "install 99.1.0"));
            let attempt = journal::load(&pc.folder).attempt.expect("its own note");
            assert_eq!(attempt.stage, Stage::Installing);
            assert_eq!(attempt.by, Some(ayesha()));
            assert!(attempt.kept_program.is_some());
        });

        // The new program starts on the client: the update is done and tidied away.
        let installed = Updates::new(
            pc.app.handle().clone(),
            pc.folder.clone(),
            Some(pc.key.clone()),
            Some(Install::AppImage),
            Some(Program::File(pc.program.clone())),
            pc.world.clone(),
        )
        .seen_as(NEWER);
        installed.client_started();
        let journal = journal::load(&pc.folder);
        assert_eq!(journal.attempt, None);
        assert_eq!(journal.outcome.unwrap().result, EndedAs::Done);
        assert!(!pc.folder.join(kept::FOLDER).exists());
        run(async {
            let status = installed.status().await;
            assert_eq!(status.offer, None, "installed: no longer waiting");
            assert_eq!(status.outcome.unwrap().result, EndedAs::Done);
        });
    }

    #[test]
    fn a_system_package_is_shown_the_new_version_and_its_download_and_installs_nothing() {
        let pc = pc(Some(Install::Deb), Place::Records);
        run(async {
            pc.world.publish(&pc.signer, NEWER, "What is new");
            pc.updates.check_now(TOKEN).await.unwrap();
            let status = pc.updates.status().await;
            assert_eq!(status.not_here, Some(NotHere::System));
            let offer = status.offer.unwrap();
            assert_eq!(
                (offer.version.as_str(), offer.notes.as_str()),
                (NEWER, "What is new")
            );
            assert_eq!(
                offer.download.as_deref(),
                Some("https://example.invalid/v99.1.0/Madrasa_99.1.0_amd64.deb")
            );
            assert_eq!(
                offer.page.as_deref(),
                Some("https://example.invalid/releases/v99.1.0")
            );
            pc.world.forget();
            for choice in [Choice::Now, Choice::Tonight] {
                let stop = pc.updates.choose(TOKEN, choice).await.unwrap_err();
                assert_eq!(stop.code, "system_install");
            }
            let file = stick(&pc, &pc.signer, NEWER, true);
            let stop = pc.updates.from_file(TOKEN, &file).await.unwrap_err();
            assert_eq!(stop.code, "system_install");
            assert_eq!(pc.world.did(), Vec::<String>::new());
            // "Later" works: it only quietens the notice.
            pc.updates.choose(TOKEN, Choice::Later).await.unwrap();
            assert!(!pc.updates.status().await.offer.unwrap().announce);
        });

        // Not installed at all (a developer's build), or built without a key.
        let dev = pc_without(None, true);
        let keyless = pc_without(Some(Install::AppImage), false);
        run(async {
            assert_eq!(
                dev.updates.status().await.not_here,
                Some(NotHere::NotInstalled)
            );
            assert_eq!(
                keyless.updates.status().await.not_here,
                Some(NotHere::NoKey)
            );
            let file = stick(&keyless, &keyless.signer, NEWER, true);
            let stop = keyless.updates.from_file(TOKEN, &file).await.unwrap_err();
            assert_eq!(
                stop.code, "refused",
                "no key, nothing accepted: {}",
                stop.message
            );
        });
    }

    fn pc_without(install: Option<Install>, key: bool) -> Pc {
        let mut pc = pc(install, Place::Records);
        pc.updates = Updates::new(
            pc.app.handle().clone(),
            pc.folder.clone(),
            key.then(|| pc.key.clone()),
            install,
            install.map(|_| Program::File(pc.program.clone())),
            pc.world.clone(),
        );
        pc
    }

    #[test]
    fn an_installer_that_does_not_run_leaves_madrasa_as_it_was_and_running() {
        for case in ["the installer fails", "the service does not stop"] {
            let pc = server();
            run(async {
                pc.world.publish(&pc.signer, NEWER, "notes");
                pc.updates.check_now(TOKEN).await.unwrap();
                journal::update(&pc.folder, |j| {
                    j.begin(Attempt {
                        id: Uuid::now_v7(),
                        from: madrasa_api::VERSION.into(),
                        to: Some(NEWER.into()),
                        how: How::InApp,
                        by: Some(ayesha()),
                        school_id: None,
                        started_at: Utc::now(),
                        backup: None,
                        stage: Stage::Prepared,
                        kept_program: None,
                    })
                });
                if case == "the installer fails" {
                    *pc.world.installer.lock().unwrap() =
                        Box::new(|_, _| Err("no space left on the disk".into()));
                } else {
                    *pc.world.stops.lock().unwrap() = false;
                }
                pc.world.forget();
                let stop = pc.updates.choose(TOKEN, Choice::Now).await.unwrap_err();
                assert_eq!(stop.code, "install", "{case}");
                let did = pc.world.did();
                assert_eq!(
                    did.last().unwrap(),
                    "start the service again",
                    "{case}: {did:?}"
                );
                assert!(!did.iter().any(|d| d == "restart"), "{case}: {did:?}");
                assert_eq!(
                    did.iter().any(|d| d.starts_with("install")),
                    case == "the installer fails"
                );
                // The attempt is closed as not installed; the records were never touched.
                let journal = journal::load(&pc.folder);
                assert_eq!(journal.attempt, None, "{case}");
                let ended = journal.outcome.unwrap();
                assert_eq!(ended.result, EndedAs::NotInstalled, "{case}");
                assert!(ended.result.records_as_before());
                let status = pc.updates.status().await;
                assert_eq!(status.problem.unwrap().code, "install");
                assert_eq!(
                    status.offer.unwrap().version,
                    NEWER,
                    "still there to try again"
                );
                assert_eq!(status.busy, None);
                assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
            });
        }
    }

    /// The whole way there and back with the updater's own installer (the AppImage one,
    /// which replaces a file): the package is verified and installed over the program, the
    /// new program cannot bring the records up, and the program that was kept is put back.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_failed_update_ends_with_the_old_program_back_in_its_place() {
        let pc = server();
        let new_program = run(async {
            let bytes = pc.world.publish(&pc.signer, NEWER, "notes");
            pc.updates.check_now(TOKEN).await.unwrap();
            journal::update(&pc.folder, |j| {
                j.begin(Attempt {
                    id: Uuid::now_v7(),
                    from: madrasa_api::VERSION.into(),
                    to: Some(NEWER.into()),
                    how: How::InApp,
                    by: Some(ayesha()),
                    school_id: None,
                    started_at: Utc::now(),
                    backup: None,
                    stage: Stage::Prepared,
                    kept_program: None,
                })
            });
            let handle = pc.app.handle().clone();
            let key = pc.key.clone();
            let program = pc.program.clone();
            *pc.world.installer.lock().unwrap() = Box::new(move |metadata, bytes| {
                package::restore_for(&handle, &key, metadata.clone(), Some(&program))
                    .map_err(|refusal| refusal.message())?
                    .install(bytes)
                    .map_err(|e| e.to_string())
            });
            pc.updates.choose(TOKEN, Choice::Now).await.unwrap();
            assert_eq!(pc.world.did().last().unwrap(), "restart");
            bytes
        });
        assert_eq!(
            std::fs::read(&pc.program).unwrap(),
            new_program,
            "the updater's installer replaced the program"
        );

        // Madrasa starts again as the new version...
        let as_new = || {
            Updates::new(
                pc.app.handle().clone(),
                pc.folder.clone(),
                Some(pc.key.clone()),
                Some(Install::AppImage),
                Some(Program::File(pc.program.clone())),
                pc.world.clone(),
            )
            .seen_as(NEWER)
        };
        let now = Utc::now();
        // ...and while the journal says nothing went wrong, nothing is put back.
        journal::update(&pc.folder, |j| j.at_start(NEWER, now));
        pc.world.forget();
        assert!(
            !as_new().after_failed_start(),
            "a failure that is not the update's"
        );
        assert_eq!(std::fs::read(&pc.program).unwrap(), new_program);

        // The new program could not bring the records to its version; the guard put them
        // back (tested in madrasa-db and madrasa-api) and the journal says so.
        journal::update(&pc.folder, |j| {
            j.service_failed("while executing migration 35: boom".into(), NEWER, now)
        });
        let ended = journal::load(&pc.folder).outcome.unwrap();
        assert_eq!(ended.result, EndedAs::PutBack);

        assert!(as_new().after_failed_start());
        assert_eq!(
            std::fs::read(&pc.program).unwrap(),
            OLD_PROGRAM,
            "the program that was in use before the update is back"
        );
        assert_eq!(pc.world.did(), ["restart"]);

        // Madrasa starts as the version it was. It is not "the new program" any more, so it
        // puts nothing back; it tidies up and tells whoever may install updates.
        pc.world.forget();
        assert!(!pc.updates.after_failed_start());
        pc.updates.after_good_start();
        assert!(!pc.folder.join(kept::FOLDER).exists());
        run(async {
            let status = pc.updates.status().await;
            let outcome = status.outcome.expect("told");
            assert_eq!(outcome.result, EndedAs::PutBack);
            assert!(outcome.records_as_before);
            assert!(
                outcome.message.contains("migration 35"),
                "{}",
                outcome.message
            );
            assert_eq!(
                status.offer.unwrap().version,
                NEWER,
                "still offered, for another try"
            );
            pc.updates.acknowledge(TOKEN).await.unwrap();
            assert_eq!(pc.updates.status().await.outcome, None);
        });
        assert_eq!(pc.world.did(), Vec::<String>::new());
    }

    #[test]
    fn the_kept_program_is_only_put_back_by_the_program_the_update_installed() {
        let pc = server();
        let kept = kept::keep(
            &Program::File(pc.program.clone()),
            madrasa_api::VERSION,
            &pc.folder,
        )
        .unwrap();
        std::fs::write(&pc.program, b"\x7fELF the new program").unwrap();
        let attempt = |from: &str, kept: &Path| Attempt {
            id: Uuid::now_v7(),
            from: from.into(),
            to: Some(NEWER.into()),
            how: How::InApp,
            by: Some(ayesha()),
            school_id: None,
            started_at: Utc::now(),
            backup: None,
            stage: Stage::Installing,
            kept_program: Some(kept.to_string_lossy().into_owned()),
        };
        let as_new = || {
            Updates::new(
                pc.app.handle().clone(),
                pc.folder.clone(),
                Some(pc.key.clone()),
                Some(Install::AppImage),
                Some(Program::File(pc.program.clone())),
                pc.world.clone(),
            )
            .seen_as(NEWER)
        };
        let now = Utc::now();
        let untouched = || std::fs::read(&pc.program).unwrap() == b"\x7fELF the new program";

        // The update went well: nothing to put back.
        journal::update(&pc.folder, |j| {
            j.begin(attempt(madrasa_api::VERSION, &kept));
            j.at_start(NEWER, now);
            j.ready(Opened::Migrated, NEWER, now);
        });
        assert!(!as_new().after_failed_start() && untouched());

        // It failed, but what was kept is another version than the one it began from
        // (a folder left from an earlier update): not put back.
        std::fs::remove_file(pc.folder.join(journal::FILE)).unwrap();
        journal::update(&pc.folder, |j| {
            j.begin(attempt("0.1.0", &kept));
            j.at_start(NEWER, now);
            j.service_failed("boom".into(), NEWER, now);
        });
        assert!(!as_new().after_failed_start() && untouched());

        // It failed, and the journal names a folder that is not a kept program.
        std::fs::remove_file(pc.folder.join(journal::FILE)).unwrap();
        journal::update(&pc.folder, |j| {
            j.begin(attempt(madrasa_api::VERSION, &pc.folder.join("elsewhere")));
            j.at_start(NEWER, now);
            j.service_failed("boom".into(), NEWER, now);
        });
        assert!(!as_new().after_failed_start() && untouched());
        assert_eq!(pc.world.did(), Vec::<String>::new(), "no restart either");

        // The real case, for comparison.
        std::fs::remove_file(pc.folder.join(journal::FILE)).unwrap();
        journal::update(&pc.folder, |j| {
            j.begin(attempt(madrasa_api::VERSION, &kept));
            j.at_start(NEWER, now);
            j.service_failed("boom".into(), NEWER, now);
        });
        assert!(as_new().after_failed_start());
        assert_eq!(std::fs::read(&pc.program).unwrap(), OLD_PROGRAM);
    }
}
