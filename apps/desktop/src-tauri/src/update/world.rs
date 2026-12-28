//! The real world around the update flow (`flow::World`): GitHub's list of releases, the
//! school's API on this PC, the service, the updater plugin's installer, the clock.
//!
//! Nothing here decides anything. Whether a person may install is the API's answer; whether
//! a package is ours is the plugin's check against the built-in key; which version this PC
//! may take is `madrasa_core::update`. This file only carries the questions.

use super::flow::{Asked, By, Fut, Stop, World};
use super::package;
use crate::mode::{Mode, ModeConfig};
use crate::Shell;
use chrono::{DateTime, Local};
use madrasa_api::bootstrap::default_data_dir;
use madrasa_api::updates::journal::{How, Who};
use madrasa_api::updates::Prepare;
use madrasa_core::update::{self as rules, Place, Release, Version};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// How long stopping the service may take before an install is called off.
const STOP_LIMIT: Duration = Duration::from_secs(60);
/// A backup and its check, on a big school and a slow disk.
const BACKUP_LIMIT: Duration = Duration::from_secs(60 * 60);

const NO_INTERNET: &str = "Madrasa could not reach GitHub to look for a new version. Check \
                           this PC's internet connection and try again.";

pub struct Real {
    app: AppHandle,
    key: Option<String>,
    http: reqwest::Client,
}

impl Real {
    pub fn new(app: AppHandle, key: Option<String>) -> Real {
        madrasa_api::lan::init();
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            // Says what is asking and nothing about who: no school, no PC, no person.
            .user_agent(concat!("Madrasa/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();
        Real { app, key, http }
    }

    /// The service on this PC (on a client PC: its proxy to the school server), if it is up.
    fn service(&self) -> Option<String> {
        let shell = self.app.try_state::<Shell>()?;
        let url = shell
            .backend
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()?
            .base_url_now();
        url
    }

    /// Its API.
    fn api(&self) -> Option<String> {
        Some(format!("{}/api/v1", self.service()?))
    }

    async fn ask(
        &self,
        path: &str,
        token: Option<&str>,
    ) -> Option<(reqwest::StatusCode, serde_json::Value)> {
        let mut request = self
            .http
            .get(format!("{}{path}", self.api()?))
            .timeout(Duration::from_secs(15));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.ok()?;
        let status = response.status();
        let body = response.json().await.unwrap_or(serde_json::Value::Null);
        Some((status, body))
    }
}

/// A client PC's place, from what its proxy says about the school server (`None`: the
/// proxy did not answer).
fn client_of(proxy_status: Option<&serde_json::Value>) -> Place {
    let server = proxy_status
        .and_then(|s| s.get("server_version"))
        .and_then(|v| v.as_str())
        .and_then(Version::parse);
    Place::Client { server }
}

/// The API's own words for a refusal (`{"error": {"message": …}}`).
fn said(body: &serde_json::Value) -> Option<String> {
    Some(body.get("error")?.get("message")?.as_str()?.to_string())
}

impl World for Real {
    fn now(&self) -> DateTime<Local> {
        Local::now()
    }

    fn place(&self) -> Fut<'_, Option<Place>> {
        Box::pin(async move {
            let config = ModeConfig::current(&default_data_dir())?;
            if config.mode != Mode::Client {
                return Some(Place::Records);
            }
            // This PC's own proxy says what the school server told it at its last
            // heartbeat. It answers this also when it refuses everything else because this
            // PC is ahead of the server.
            let status = match self.service() {
                Some(service) => self
                    .http
                    .get(format!(
                        "{service}{}/status",
                        madrasa_api::outbox::LOCAL_PREFIX
                    ))
                    .timeout(Duration::from_secs(5))
                    .send()
                    .await
                    .ok(),
                None => None,
            };
            let status = match status {
                Some(answer) if answer.status().is_success() => {
                    answer.json::<serde_json::Value>().await.ok()
                }
                _ => None,
            };
            Some(client_of(status.as_ref()))
        })
    }

    fn releases(&self) -> Fut<'_, Result<Vec<Release>, String>> {
        Box::pin(async move {
            let url = format!(
                "https://api.github.com/repos/{}/releases?per_page=30",
                super::REPOSITORY
            );
            let response = self
                .http
                .get(url)
                .header("Accept", "application/vnd.github+json")
                .timeout(Duration::from_secs(30))
                .send()
                .await
                .map_err(|_| NO_INTERNET.to_string())?;
            if !response.status().is_success() {
                return Err(format!(
                    "GitHub did not give the list of versions (it answered {}). Try again \
                     later.",
                    response.status().as_u16()
                ));
            }
            let text = response.text().await.map_err(|_| NO_INTERNET.to_string())?;
            rules::releases(&text)
                .map_err(|_| "GitHub's list of versions could not be read.".to_string())
        })
    }

    fn manifest<'a>(&'a self, url: &'a str) -> Fut<'a, Result<serde_json::Value, String>> {
        Box::pin(async move {
            let response = self
                .http
                .get(url)
                .timeout(Duration::from_secs(30))
                .send()
                .await
                .map_err(|_| NO_INTERNET.to_string())?;
            if !response.status().is_success() {
                return Err("The new version's list of packages could not be fetched.".into());
            }
            response
                .json()
                .await
                .map_err(|_| "The new version's list of packages could not be read.".into())
        })
    }

    fn download<'a>(
        &'a self,
        metadata: &'a serde_json::Value,
        progress: Box<dyn Fn(u64, Option<u64>) + Send + Sync>,
    ) -> Fut<'a, Result<Vec<u8>, Stop>> {
        Box::pin(async move {
            let key = self.key.as_deref().ok_or(package::Refusal::NoKey)?;
            let update = package::restore(&self.app, key, metadata.clone())?;
            let mut received = 0u64;
            // The plugin downloads and checks the signature; the flow checks it again
            // before it believes anything about the package.
            update
                .download(
                    move |chunk, total| {
                        received += chunk as u64;
                        progress(received, total);
                    },
                    || {},
                )
                .await
                .map_err(|error| match package::refusal_of(error) {
                    package::Refusal::Other { detail } => {
                        tracing::warn!(%detail, "the update could not be downloaded");
                        Stop {
                            code: "download",
                            message: "The update could not be downloaded. Check this PC's \
                                      internet connection and try again."
                                .into(),
                        }
                    }
                    refusal => refusal.into(),
                })
        })
    }

    fn may_install<'a>(&'a self, token: &'a str) -> Fut<'a, Asked> {
        Box::pin(async move {
            if token.trim().is_empty() {
                return Asked::SignedOut;
            }
            match self.ask("/updates/permit", Some(token)).await {
                Some((status, body)) if status.is_success() => {
                    let who = body
                        .get("who")
                        .cloned()
                        .and_then(|who| serde_json::from_value::<Who>(who).ok());
                    match (body.get("may_install").and_then(|m| m.as_bool()), who) {
                        (Some(true), Some(who)) => Asked::Yes(who),
                        _ => Asked::No,
                    }
                }
                Some((reqwest::StatusCode::UNAUTHORIZED, _)) => Asked::SignedOut,
                Some((reqwest::StatusCode::FORBIDDEN, _)) => Asked::No,
                _ => Asked::Unreachable,
            }
        })
    }

    fn daily_check(&self) -> Fut<'_, Option<bool>> {
        Box::pin(async move {
            match self.ask("/updates/policy", None).await {
                Some((status, body)) if status.is_success() => {
                    body.get("daily_check").and_then(|d| d.as_bool())
                }
                _ => None,
            }
        })
    }

    fn prepare<'a>(&'a self, by: &'a By, to: &'a str, how: How) -> Fut<'a, Result<(), String>> {
        Box::pin(async move {
            const NOT_ASKED: &str = "Madrasa's service could not be asked for the backup, so \
                                     the update was not installed. Nothing was changed.";
            let ask = Prepare {
                to: to.to_string(),
                how,
            };
            match by {
                By::Session(token) => {
                    let api = self.api().ok_or(NOT_ASKED)?;
                    let response = self
                        .http
                        .post(format!("{api}/updates/prepare"))
                        .bearer_auth(token)
                        .json(&serde_json::json!({ "to": ask.to, "how": ask.how }))
                        .timeout(BACKUP_LIMIT)
                        .send()
                        .await
                        .map_err(|_| NOT_ASKED.to_string())?;
                    if response.status().is_success() {
                        return Ok(());
                    }
                    let body = response.json().await.unwrap_or(serde_json::Value::Null);
                    Err(said(&body).unwrap_or_else(|| NOT_ASKED.to_string()))
                }
                By::Planned(user) => {
                    let planner = self
                        .app
                        .try_state::<Shell>()
                        .and_then(|shell| {
                            shell
                                .backend
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .as_ref()
                                .and_then(|b| b.planner())
                        })
                        .ok_or(NOT_ASKED)?;
                    let user = *user;
                    let state = planner.state.clone();
                    let work = planner.runtime.spawn(async move {
                        madrasa_api::updates::prepare_planned(&state, user, ask).await
                    });
                    match tokio::time::timeout(BACKUP_LIMIT, work).await {
                        Ok(Ok(Ok(_))) => Ok(()),
                        Ok(Ok(Err(refused))) => Err(refused.message),
                        _ => Err(NOT_ASKED.to_string()),
                    }
                }
            }
        })
    }

    fn stop_service(&self) -> Fut<'_, bool> {
        Box::pin(async move {
            let Some(shell) = self.app.try_state::<Shell>() else {
                return true;
            };
            let backend = shell
                .backend
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            let Some(backend) = backend else {
                return true;
            };
            tauri::async_runtime::spawn_blocking(move || backend.stop_and_wait(STOP_LIMIT))
                .await
                .unwrap_or(false)
        })
    }

    fn start_service(&self) {
        if let (Some(shell), Some(config)) = (
            self.app.try_state::<Shell>(),
            ModeConfig::current(&default_data_dir()),
        ) {
            shell.ensure_started(config);
        }
    }

    fn install(&self, metadata: &serde_json::Value, bytes: &[u8]) -> Result<(), String> {
        let key = self
            .key
            .as_deref()
            .ok_or_else(|| package::Refusal::NoKey.message())?;
        let update = package::restore(&self.app, key, metadata.clone())
            .map_err(|refusal| refusal.message())?;
        // On Windows this starts the installer and ends this program; the installer starts
        // Madrasa again. For an AppImage it replaces the file and returns.
        update.install(bytes).map_err(|e| e.to_string())
    }

    fn restart(&self) {
        tracing::info!("restarting");
        self.app.restart();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_client_knows_its_servers_version_only_from_what_its_proxy_heard() {
        let server = |status: Option<serde_json::Value>| match client_of(status.as_ref()) {
            Place::Client { server } => server.map(|v| v.number()),
            Place::Records => panic!("a client"),
        };
        assert_eq!(
            server(Some(
                json!({ "link": "connected", "server_version": "0.7.1" })
            )),
            Some("0.7.1".into())
        );
        // Ahead of the server, the proxy refuses everything else and still says this.
        assert_eq!(
            server(Some(
                json!({ "order": "client_newer", "server_version": "0.6.0-alpha" })
            )),
            Some("0.6.0".into())
        );
        // Out of reach, or not heard yet: not known, and nothing is guessed.
        assert_eq!(
            server(Some(json!({ "link": "offline", "server_version": null }))),
            None
        );
        assert_eq!(server(Some(json!({ "link": "connected" }))), None);
        assert_eq!(server(None), None);
    }
}
