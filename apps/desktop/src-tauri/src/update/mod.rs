//! In-app updates (ADR 0015): the part that needs the program itself.
//!
//! The Tauri updater plugin checks, downloads, verifies and installs; nothing here does
//! any of that a second time. What this module adds is which package this PC may take
//! (`madrasa_core::update`), what a refusal is called, and the steps around an install.
//! The window has no permission to call the plugin: only the commands of this shell do.

pub mod package;

use tauri::plugin::TauriPlugin;
use tauri::Runtime;

/// The repository whose published releases are Madrasa's updates.
pub const REPOSITORY: &str = "quietbytehq/madrasa";

/// The updater plugin, as the shell registers it. Its settings are in `tauri.conf.json`
/// (`plugins.updater`): the public key every package is verified against, and
/// `requireSignedVersion`, so that a manifest cannot pair a new number with an older package.
pub fn plugin<R: Runtime>() -> TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new().build()
}
