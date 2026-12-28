//! Madrasa desktop shell. Hosts the React UI and runs the API in-process (Lite): the UI never
//! talks to the database directly, it calls the local API over loopback. In LAN mode the same
//! API is also served to other PCs over TLS, or this PC proxies to a school server.

mod backend;
mod logfile;
mod mode;
pub mod update;

use backend::Backend;
use madrasa_api::bootstrap::default_data_dir;
use madrasa_api::lan;
use mode::{ModeConfig, NetworkInfo};
use std::sync::Mutex;
use tauri::Manager;

/// How long closing Madrasa waits for the bundled database to shut down.
const CLOSE_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The backend once a mode is chosen; `None` on a fresh install until the user chooses.
pub(crate) struct Shell {
    pub(crate) backend: Mutex<Option<Backend>>,
    app: tauri::AppHandle,
}

impl Shell {
    pub(crate) fn ensure_started(&self, config: ModeConfig) {
        let mut guard = self.backend.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            return;
        }
        let client = config.mode == mode::Mode::Client;
        let backend = Backend::start(config);
        let started = backend.handle();
        *guard = Some(backend);
        drop(guard);
        // What an update left for this start to finish (ADR 0015 §3): after a good start
        // the program kept for the way back is let go; after one that failed because the
        // new program could not bring the records to its version, it is put back.
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            let up = started.base_url().await.is_ok();
            let Some(updates) = app.try_state::<update::Shared>() else {
                return;
            };
            let updates = updates.inner().clone();
            let _ = tauri::async_runtime::spawn_blocking(move || match (up, client) {
                (true, true) => updates.client_started(),
                (true, false) => updates.after_good_start(),
                (false, _) => {
                    updates.after_failed_start();
                }
            })
            .await;
        });
    }
}

/// Returns the API base URL (e.g. `http://127.0.0.1:43123`) once the backend is up, a
/// plain-language error if it failed to start, or `mode_not_chosen` on a fresh install.
#[tauri::command]
async fn api_base_url(shell: tauri::State<'_, Shell>) -> Result<String, String> {
    let backend = {
        let guard = shell.backend.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(|b| b.handle())
    };
    match backend {
        Some(b) => b.base_url().await,
        None => Err("mode_not_chosen".into()),
    }
}

/// The mode this PC runs in (standalone on an install from before modes existed), or
/// `None` on a fresh install.
#[tauri::command]
fn get_mode() -> Option<ModeConfig> {
    ModeConfig::current(&default_data_dir())
}

/// Save the mode and start the backend accordingly. When a backend is already running (a
/// change from Settings → Network) it is stopped cleanly and Madrasa restarts in the new mode;
/// the reply reaches the UI first so it can say so.
#[tauri::command]
async fn set_mode(
    app: tauri::AppHandle,
    shell: tauri::State<'_, Shell>,
    config: ModeConfig,
) -> Result<ModeConfig, String> {
    config.validate().map_err(|e| e.to_string())?;
    config
        .save(&default_data_dir())
        .map_err(|e| format!("Could not save the mode: {e}"))?;
    let running = {
        let mut guard = shell.backend.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    match running {
        None => shell.ensure_started(config.clone()),
        Some(backend) => {
            tauri::async_runtime::spawn(async move {
                backend.shutdown();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(30), backend.stopped())
                    .await;
                tracing::info!("restarting in the new mode");
                app.restart();
            });
        }
    }
    Ok(config)
}

/// Addresses, port and fingerprint of this server (or the server a client is connected to).
#[tauri::command]
fn network_info(shell: tauri::State<'_, Shell>) -> Option<NetworkInfo> {
    let guard = shell.backend.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().and_then(|b| b.network_info())
}

/// Madrasa servers answering on the LAN (about two seconds).
#[tauri::command]
async fn discover_servers() -> Vec<lan::Found> {
    lan::discover(std::time::Duration::from_millis(1500)).await
}

/// Connect once to a server and report its certificate fingerprint and version.
#[tauri::command]
async fn probe_server(url: String) -> Result<lan::Probe, String> {
    lan::probe(&url).await.map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    run_bounded(madrasa_runtime::memory::bound())
}

/// The app. `memory` is what `madrasa_runtime::memory::bound()` did at the very start of
/// `main`, before any other thread existed (ADR 0012); it is only logged here.
pub fn run_bounded(memory: madrasa_runtime::memory::Bound) {
    let filter = || {
        tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| "info,sqlx=warn".into())
    };
    // To the terminal as before, and to `<data folder>/logs/madrasa.log` (logfile.rs).
    match logfile::open(&default_data_dir()) {
        Some(log) => tracing_subscriber::fmt()
            .with_env_filter(filter())
            .with_ansi(false)
            .with_writer(log)
            .init(),
        None => tracing_subscriber::fmt().with_env_filter(filter()).init(),
    }
    tracing::info!("memory: {memory}");
    lan::init();

    let context = tauri::generate_context!();
    // The WebView keeps the signed-in session and the form drafts in its own folders, beside
    // Madrasa's data folder. They are closed to other accounts before the WebView opens them.
    let closed = madrasa_api::private::harden_webview_dirs(&context.config().identifier);
    tracing::debug!(closed, "WebView folders made private");

    tauri::Builder::default()
        .plugin(update::plugin())
        .setup(|app| {
            let updates = update::start(app.handle());
            app.manage(updates.clone());
            update::keep_time(updates);
            let shell = Shell {
                backend: Mutex::new(None),
                app: app.handle().clone(),
            };
            // An existing install keeps its mode (standalone if it predates modes); a fresh
            // one waits for the user's choice.
            if let Some(config) = ModeConfig::current(&default_data_dir()) {
                shell.ensure_started(config);
            }
            app.manage(shell);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if let Some(shell) = window.app_handle().try_state::<Shell>() {
                    if let Some(backend) = shell
                        .backend
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                    {
                        backend.shutdown();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            api_base_url,
            get_mode,
            set_mode,
            network_info,
            discover_servers,
            probe_server,
            update::update_status,
            update::update_check,
            update::update_choose,
            update::update_cancel,
            update::update_acknowledge,
            update::update_from_file,
            update::update_files,
            update::update_open
        ])
        .build(context)
        .expect("error while running Madrasa")
        .run(|app, event| {
            // Madrasa is closing (the last window was closed, or the session is ending).
            // Stop the backend and wait for it: on a PC that holds the records this shuts
            // the bundled database down cleanly before the program ends. Without the wait
            // the program left while the database was still stopping, and it was killed or
            // left running behind.
            if let tauri::RunEvent::Exit = event {
                if let Some(shell) = app.try_state::<Shell>() {
                    let backend = shell
                        .backend
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take();
                    if let Some(backend) = backend {
                        if backend.stop_and_wait(CLOSE_LIMIT) {
                            tracing::info!("stopped cleanly");
                        } else {
                            tracing::warn!("the backend did not stop in time; leaving anyway");
                        }
                    }
                }
            }
        });
}
