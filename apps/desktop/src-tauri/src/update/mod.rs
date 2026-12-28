//! In-app updates (ADR 0015): the part that needs the program itself.
//!
//! The Tauri updater plugin checks, downloads, verifies and installs; nothing here does
//! any of that a second time. What this module adds is which package this PC may take
//! (`madrasa_core::update`), what a refusal is called, and the steps around an install.
//! The window has no permission to call the plugin: only the commands of this shell do.

pub mod flow;
pub mod kept;
pub mod package;
pub mod state;
pub mod world;

use flow::{Choice, Status, Stop, Updates};
use madrasa_api::bootstrap::default_data_dir;
use madrasa_api::updates::journal;
use madrasa_core::update::Install;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Runtime};

/// The repository whose published releases are Madrasa's updates.
pub const REPOSITORY: &str = "quietbytehq/madrasa";

/// The updater plugin, as the shell registers it. Its settings are in `tauri.conf.json`
/// (`plugins.updater`): the public key every package is verified against, and
/// `requireSignedVersion`, so that a manifest cannot pair a new number with an older package.
pub fn plugin<R: Runtime>() -> TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new().build()
}

/// The update flow of the running app.
pub type Shared = Arc<Updates<tauri::Wry>>;

/// Put the flow together for this install: where it keeps its files, the key built into
/// the program, how Madrasa was installed, and the program file or folder an update
/// replaces.
pub fn start(app: &AppHandle) -> Shared {
    let key = package::built_in_key(app.config());
    let install = package::installed_as();
    let program = install.and_then(|install| {
        let exe = std::env::current_exe().ok()?;
        let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
        kept::Program::installed(install, appimage.as_deref(), &exe)
    });
    Arc::new(Updates::new(
        app.clone(),
        journal::folder(&default_data_dir()),
        key.clone(),
        install,
        program,
        Arc::new(world::Real::new(app.clone(), key)),
    ))
}

/// Once a minute: the plan for the night and the daily look (`Updates::tick`).
pub fn keep_time(updates: Shared) {
    tauri::async_runtime::spawn(async move {
        let mut minute = tokio::time::interval(std::time::Duration::from_secs(60));
        minute.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick of an interval is at once; the service is not up yet.
        minute.tick().await;
        loop {
            minute.tick().await;
            updates.tick().await;
        }
    });
}

// ---- what the window may ask ---------------------------------------------------------------
//
// The window reads the state freely and can change nothing by itself: every command that
// changes something takes the signed-in person's session token, and the flow asks the
// school's API with it whether that person may install updates (`updates.manage`).

#[tauri::command]
pub async fn update_status(updates: tauri::State<'_, Shared>) -> Result<Status, Stop> {
    Ok(updates.status().await)
}

#[tauri::command]
pub async fn update_check(
    updates: tauri::State<'_, Shared>,
    token: String,
) -> Result<Status, Stop> {
    updates.check_now(&token).await?;
    Ok(updates.status().await)
}

#[tauri::command]
pub async fn update_choose(
    updates: tauri::State<'_, Shared>,
    token: String,
    choice: Choice,
) -> Result<Status, Stop> {
    updates.choose(&token, choice).await?;
    Ok(updates.status().await)
}

#[tauri::command]
pub async fn update_cancel(
    updates: tauri::State<'_, Shared>,
    token: String,
) -> Result<Status, Stop> {
    updates.cancel(&token).await?;
    Ok(updates.status().await)
}

#[tauri::command]
pub async fn update_acknowledge(
    updates: tauri::State<'_, Shared>,
    token: String,
) -> Result<Status, Stop> {
    updates.acknowledge(&token).await?;
    Ok(updates.status().await)
}

#[tauri::command]
pub async fn update_from_file(
    updates: tauri::State<'_, Shared>,
    token: String,
    path: String,
) -> Result<Status, Stop> {
    updates.from_file(&token, Path::new(path.trim())).await?;
    Ok(updates.status().await)
}

/// An installer found on a stick or in a usual folder, for the person to pick. Nothing
/// here is believed: the version is read off the file's name, and the file is only
/// accepted once its signature has been checked (`update_from_file`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundFile {
    pub path: String,
    pub name: String,
    /// Whether its `.sig` lies beside it. Without it the file cannot be accepted.
    pub signed: bool,
}

/// Installers of this PC's kind on memory sticks and in the Downloads and Desktop folders.
#[tauri::command]
pub async fn update_files(updates: tauri::State<'_, Shared>) -> Result<Vec<FoundFile>, Stop> {
    let Some(install) = updates.install() else {
        return Ok(Vec::new());
    };
    Ok(
        tauri::async_runtime::spawn_blocking(move || find_files(install, &places_to_look()))
            .await
            .unwrap_or_default(),
    )
}

/// Where a person is likely to have put an installer: the sticks plugged in, and the
/// folders a browser saves to.
fn places_to_look() -> Vec<PathBuf> {
    let mut places = Vec::new();
    #[cfg(windows)]
    {
        // Every drive but the system's own: sticks and other disks.
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        for letter in b'A'..=b'Z' {
            let drive = format!("{}:", letter as char);
            if !drive.eq_ignore_ascii_case(&system) {
                places.push(PathBuf::from(format!("{drive}\\")));
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            places.push(home.join("Downloads"));
            places.push(home.join("Desktop"));
        }
    }
    #[cfg(not(windows))]
    {
        let user = std::env::var("USER").unwrap_or_default();
        for media in ["/media", "/run/media"] {
            // Sticks are mounted one folder down, under the user's name.
            let own = Path::new(media).join(&user);
            for base in [Path::new(media).to_path_buf(), own] {
                if let Ok(entries) = std::fs::read_dir(&base) {
                    places.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
                }
            }
        }
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            places.push(home.join("Downloads"));
            places.push(home.join("Desktop"));
        }
    }
    places
}

/// Installers for `install` directly in `places` or one folder down, newest name first.
fn find_files(install: Install, places: &[PathBuf]) -> Vec<FoundFile> {
    let mut found = Vec::new();
    let look = |folder: &Path, deeper: bool, found: &mut Vec<FoundFile>| {
        let mut below = Vec::new();
        let Ok(entries) = std::fs::read_dir(folder) else {
            return below;
        };
        // A folder with thousands of files is not searched to its end.
        for entry in entries.flatten().take(2000) {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if deeper && !name.starts_with('.') {
                    below.push(path);
                }
            } else if Install::of_file(&name) == Some(install) {
                let mut sig = path.as_os_str().to_os_string();
                sig.push(".sig");
                found.push(FoundFile {
                    signed: Path::new(&sig).is_file(),
                    path: path.to_string_lossy().into_owned(),
                    name,
                });
            }
        }
        below
    };
    for place in places {
        for below in look(place, true, &mut found) {
            look(&below, false, &mut found);
        }
    }
    found.sort_by(|a, b| b.name.cmp(&a.name).then(a.path.cmp(&b.path)));
    found.dedup_by(|a, b| a.path == b.path);
    found.truncate(20);
    found
}

/// Open the waiting update's page or download in the PC's browser. Only an address that
/// the update itself carries, and only on the project's own release pages, is ever opened.
#[tauri::command]
pub async fn update_open(updates: tauri::State<'_, Shared>, what: String) -> Result<(), Stop> {
    let status = updates.status().await;
    let offer = status.offer.as_ref();
    let url = match what.as_str() {
        "download" => offer.and_then(|o| o.download.clone()),
        _ => offer.and_then(|o| o.page.clone()),
    };
    let url = url.filter(|url| is_release_address(url)).ok_or(Stop {
        code: "nothing",
        message: "There is no page to open.".into(),
    })?;
    open_in_browser(&url).map_err(|e| Stop {
        code: "open",
        message: format!("The browser could not be opened ({e}). Copy the address instead."),
    })
}

/// An address under the project's releases on GitHub, and nothing else.
fn is_release_address(url: &str) -> bool {
    let prefix = format!("https://github.com/{REPOSITORY}/releases/");
    url.starts_with(&prefix)
        && url.len() < 400
        && url[prefix.len()..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/'))
}

fn open_in_browser(url: &str) -> std::io::Result<()> {
    // The address is handed over as one argument; no shell reads it.
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(url);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        // Inside an AppImage these point into the bundle; the browser must not get them.
        for bundled in [
            "LD_LIBRARY_PATH",
            "GTK_PATH",
            "GIO_MODULE_DIR",
            "GDK_PIXBUF_MODULE_FILE",
        ] {
            command.env_remove(bundled);
        }
        command
    };
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_projects_own_release_pages_are_opened() {
        for good in [
            "https://github.com/quietbytehq/madrasa/releases/tag/v0.6.3-alpha",
            "https://github.com/quietbytehq/madrasa/releases/download/v0.6.3-alpha/Madrasa_0.6.3_amd64.deb",
        ] {
            assert!(is_release_address(good), "{good}");
        }
        for bad in [
            "http://github.com/quietbytehq/madrasa/releases/tag/v0.6.3",
            "https://github.com/someone-else/madrasa/releases/tag/v0.6.3",
            "https://github.com.evil.example/quietbytehq/madrasa/releases/tag/v1",
            "https://github.com/quietbytehq/madrasa/releases/tag/v1?x=$(reboot)",
            "https://github.com/quietbytehq/madrasa/releases/tag/v1 --flag",
            "file:///etc/passwd",
            "",
        ] {
            assert!(!is_release_address(bad), "{bad}");
        }
    }

    #[test]
    fn installers_are_found_on_a_stick_with_or_without_their_signature() {
        let stick = std::env::temp_dir().join(format!(
            "madrasa-stick-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        let folder = stick.join("Madrasa update");
        std::fs::create_dir_all(folder.join("deeper")).unwrap();
        for (path, sig) in [
            (stick.join("Madrasa_0.6.3_amd64.AppImage"), true),
            (folder.join("Madrasa_0.6.4_amd64.AppImage"), false),
            (folder.join("Madrasa_0.6.4_x64-setup.exe"), true),
            (folder.join("holiday photos.zip"), false),
            // Two folders down: not searched.
            (
                folder.join("deeper").join("Madrasa_0.7.0_amd64.AppImage"),
                true,
            ),
        ] {
            std::fs::write(&path, b"x").unwrap();
            if sig {
                let mut name = path.as_os_str().to_os_string();
                name.push(".sig");
                std::fs::write(name, b"s").unwrap();
            }
        }
        let missing = stick.join("not plugged in");
        let found = find_files(Install::AppImage, &[missing.clone(), stick.clone()]);
        let seen: Vec<(&str, bool)> = found.iter().map(|f| (f.name.as_str(), f.signed)).collect();
        assert_eq!(
            seen,
            [
                ("Madrasa_0.6.4_amd64.AppImage", false),
                ("Madrasa_0.6.3_amd64.AppImage", true)
            ]
        );
        let windows = find_files(Install::Nsis, std::slice::from_ref(&stick));
        assert_eq!(windows.len(), 1);
        assert!(windows[0].signed && windows[0].path.ends_with("x64-setup.exe"));
        assert!(find_files(Install::Deb, &[stick.clone(), missing]).is_empty());
        std::fs::remove_dir_all(&stick).ok();
    }
}
