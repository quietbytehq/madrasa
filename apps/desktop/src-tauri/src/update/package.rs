//! A package and whether it is ours: every check goes through the updater plugin, against
//! the public key built into this program.
//!
//! Two ways lead here and end in the same call. Online, the manifest of a release says
//! where the package is and carries its signature. From a file (a USB stick), the signature
//! is the `.sig` beside the installer, and the version is read from the line the signature
//! itself covers, never from the file's name.

use madrasa_core::update::{Install, SignedLine, Version};
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Why a package is not installed. Each has its own message; none is "something went wrong".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Refusal {
    /// This build carries no public key, so nothing can be verified and nothing is accepted.
    NoKey,
    /// There is no signature with the package.
    Unsigned,
    /// What came as the signature is not one.
    NotASignature,
    /// Signed, but not with Madrasa's key.
    OtherKey,
    /// The signature is Madrasa's but does not match this file: changed after signing, cut
    /// short, or damaged.
    Altered,
    /// The signature does not say which version it was made for.
    NoSignedVersion,
    /// The manifest announces one version, the signature was made for another.
    VersionMismatch { signed: String, announced: String },
    /// A good package, for another kind of install.
    WrongKind { file: String },
    /// The file could not be read.
    Unreadable { detail: String },
    /// Anything the updater reported that has no name above.
    Other { detail: String },
}

impl Refusal {
    /// What happened and what to do, in plain words (the window shows its own translation,
    /// by `code`; this is what the log and a caller without one get).
    pub fn message(&self) -> String {
        match self {
            Refusal::NoKey => "This build of Madrasa has no key to check updates with, so it \
                               cannot update itself. Install the new version by hand."
                .into(),
            Refusal::Unsigned => "The update has no signature, so it was not installed. Copy \
                                  the .sig file that comes with the installer into the same \
                                  folder and try again."
                .into(),
            Refusal::NotASignature => {
                "The file that should be the update's signature is not one. Nothing was installed."
                    .into()
            }
            Refusal::OtherKey => "The update was not signed by the Madrasa project. Nothing \
                                  was installed. Download it again from the Madrasa releases \
                                  page."
                .into(),
            Refusal::Altered => "The update does not match its signature: the file was changed \
                                 or damaged after it was signed. Nothing was installed. \
                                 Download it again."
                .into(),
            Refusal::NoSignedVersion => "The update's signature does not say which version it \
                                         is, so it was not installed."
                .into(),
            Refusal::VersionMismatch { signed, announced } => format!(
                "The update was announced as version {announced} but was signed as version \
                 {signed}. Nothing was installed."
            ),
            Refusal::WrongKind { file } => format!(
                "{file} is for another kind of installation than the one on this PC. Nothing \
                 was installed."
            ),
            Refusal::Unreadable { detail } => {
                format!("The update file could not be read ({detail}). Nothing was installed.")
            }
            Refusal::Other { detail } => {
                format!("The update could not be checked ({detail}). Nothing was installed.")
            }
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for Refusal {}

/// The updater's own errors, by the name a person is told.
pub fn refusal_of(error: tauri_plugin_updater::Error) -> Refusal {
    use minisign_verify::Error as Sign;
    use tauri_plugin_updater::Error as E;
    match error {
        E::Minisign(Sign::UnexpectedKeyId) => Refusal::OtherKey,
        E::Minisign(Sign::InvalidSignature) => Refusal::Altered,
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) => Refusal::NotASignature,
        E::MissingSignedVersion => Refusal::NoSignedVersion,
        E::SignedVersionMismatch { signed, announced } => {
            Refusal::VersionMismatch { signed, announced }
        }
        other => Refusal::Other {
            detail: other.to_string(),
        },
    }
}

/// The public key built into this program (`plugins.updater.pubkey` in `tauri.conf.json`),
/// or `None` when the build has none or it cannot be read as a key: then nothing is accepted.
pub fn built_in_key(config: &tauri::Config) -> Option<String> {
    let key = config
        .plugins
        .0
        .get("updater")?
        .get("pubkey")?
        .as_str()?
        .trim();
    if key.is_empty() {
        return None;
    }
    if !is_public_key(key) {
        tracing::error!("the update key built into this program is not a minisign public key");
        return None;
    }
    Some(key.to_string())
}

/// Whether `key` is what `tauri signer generate` prints as the public key: base64 of
/// minisign's two lines.
pub fn is_public_key(key: &str) -> bool {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .is_some_and(|text| minisign_verify::PublicKey::decode(&text).is_ok())
}

/// How this program was installed, as the bundler marked it. `None` for a build that was
/// never packaged (a developer's), which cannot update itself.
pub fn installed_as() -> Option<Install> {
    use tauri::utils::config::BundleType;
    use tauri::utils::platform::bundle_type;
    match bundle_type()? {
        BundleType::Nsis => Some(Install::Nsis),
        BundleType::AppImage => Some(Install::AppImage),
        BundleType::Deb => Some(Install::Deb),
        _ => None,
    }
}

/// The processor this program was built for, as a manifest names it.
pub fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    }
}

/// What the updater needs to know about one package: the shape of a manifest that names a
/// single package. `url` is where the package is, or was read from.
pub fn metadata(version: &str, url: &str, signature: &str) -> serde_json::Value {
    serde_json::json!({
        "version": version,
        "url": url,
        "signature": signature.trim(),
    })
}

/// The one package of a release's manifest (`latest.json`) that is for `install` on this
/// processor, in the shape [`metadata`] makes. `None` when the release has none of that
/// kind.
pub fn of_manifest(manifest: &serde_json::Value, install: Install) -> Option<serde_json::Value> {
    let entry = manifest.get("platforms")?.get(install.target(arch()))?;
    Some(metadata(
        manifest.get("version")?.as_str()?,
        entry.get("url")?.as_str()?,
        entry.get("signature")?.as_str()?,
    ))
}

/// A package that the built-in key vouches for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verified {
    /// The version the package was signed as.
    pub version: Version,
    /// The name the file had when it was signed.
    pub file: String,
    /// When it was signed, in seconds since 1970.
    pub signed_at: Option<i64>,
}

/// An update rebuilt from kept metadata, without asking the network: the updater treats it
/// with the signed version required, whatever the settings say.
pub fn restore<R: Runtime>(
    app: &AppHandle<R>,
    key: &str,
    metadata: serde_json::Value,
) -> Result<Update, Refusal> {
    restore_for(app, key, metadata, None)
}

/// [`restore`], naming the program file the installer is to replace. The plugin finds it
/// by itself in an installed Madrasa; the tests have none and name a file of their own.
pub fn restore_for<R: Runtime>(
    app: &AppHandle<R>,
    key: &str,
    metadata: serde_json::Value,
    program: Option<&Path>,
) -> Result<Update, Refusal> {
    // An updater is not built without somewhere to ask; this one is never asked.
    let nowhere = format!("https://github.com/{}/releases", super::REPOSITORY)
        .parse()
        .expect("a URL");
    let mut builder = app.updater_builder().pubkey(key);
    if let Some(program) = program {
        builder = builder.executable_path(program);
    }
    let updater = builder
        .endpoints(vec![nowhere])
        .map_err(refusal_of)?
        // Whether the version may be installed here is decided by the caller, once the
        // signature has made the version worth believing.
        .version_comparator(|_, _| true)
        .build()
        .map_err(refusal_of)?;
    updater
        .restore_update(metadata)
        .map_err(refusal_of)?
        .ok_or(Refusal::Other {
            detail: "the updater made nothing of the metadata".into(),
        })
}

/// Checks `bytes` against the signature in `metadata` and the built-in key, and then that
/// the package is for `install`, this PC's kind. The order matters: the line that names the
/// file and the version is only believed after the signature holds.
pub fn verify<R: Runtime>(
    app: &AppHandle<R>,
    key: Option<&str>,
    install: Install,
    metadata: &serde_json::Value,
    bytes: &[u8],
) -> Result<Verified, Refusal> {
    let key = key.ok_or(Refusal::NoKey)?;
    let signature = metadata
        .get("signature")
        .and_then(|s| s.as_str())
        .unwrap_or_default();
    if signature.trim().is_empty() {
        return Err(Refusal::Unsigned);
    }
    let update = restore(app, key, metadata.clone())?;
    update.verify(bytes).map_err(refusal_of)?;

    // From here the signed line is the project's word.
    let line = SignedLine::of_signature(signature).ok_or(Refusal::NotASignature)?;
    let version = line
        .version
        .as_deref()
        .and_then(Version::parse)
        .ok_or(Refusal::NoSignedVersion)?;
    let file = line.file.unwrap_or_default();
    if Install::of_file(&file) != Some(install) {
        return Err(Refusal::WrongKind { file });
    }
    Ok(Verified {
        version,
        file,
        signed_at: line.timestamp,
    })
}

/// A package from a folder (a USB stick): the installer at `path` and its signature in the
/// file of the same name with `.sig` added. Returns the package and what to keep in order to
/// install it later through the same check.
pub fn verify_file<R: Runtime>(
    app: &AppHandle<R>,
    key: Option<&str>,
    install: Install,
    path: &Path,
) -> Result<(Verified, serde_json::Value, Vec<u8>), Refusal> {
    let key = key.ok_or(Refusal::NoKey)?;
    let mut sig_path = path.as_os_str().to_os_string();
    sig_path.push(".sig");
    let signature = match std::fs::read_to_string(Path::new(&sig_path)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Refusal::Unsigned),
        Err(_) => return Err(Refusal::NotASignature),
    };
    if signature.trim().is_empty() {
        return Err(Refusal::Unsigned);
    }
    // Not believed yet: only what the updater is told to expect. If someone changed the
    // line, the signature no longer holds and `verify` says so.
    let line = SignedLine::of_signature(&signature).ok_or(Refusal::NotASignature)?;
    let announced = line.version.ok_or(Refusal::NoSignedVersion)?;
    let bytes = std::fs::read(path).map_err(|e| Refusal::Unreadable {
        detail: e.to_string(),
    })?;
    let url = tauri::Url::from_file_path(path)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| "file:///".into());
    let about = metadata(&announced, &url, &signature);
    let verified = verify(app, Some(key), install, &about, &bytes)?;
    Ok((verified, about, bytes))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};
    use std::io::Cursor;
    use std::path::PathBuf;

    /// A key pair made for one test and forgotten with it. Never the project's key.
    pub(crate) struct Signer {
        pair: KeyPair,
    }

    impl Signer {
        pub(crate) fn new() -> Signer {
            Signer {
                // Ed25519, as `tauri signer generate` makes them.
                pair: KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap(),
            }
        }

        /// The public key in the form `tauri.conf.json` holds it.
        pub(crate) fn public(&self) -> String {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD
                .encode(self.pair.pk.to_box().unwrap().to_string())
        }

        /// A `.sig` file's text for `bytes`, with the signed line the Tauri signer writes.
        pub(crate) fn sign(&self, bytes: &[u8], file: &str, version: Option<&str>) -> String {
            use base64::Engine;
            let mut line = format!("timestamp:1798441584\tfile:{file}");
            if let Some(version) = version {
                line.push_str(&format!("\tversion:{version}"));
            }
            let signed = minisign::sign(
                Some(&self.pair.pk),
                &self.pair.sk,
                Cursor::new(bytes),
                Some(&line),
                Some("signature from a test key"),
            )
            .unwrap();
            base64::engine::general_purpose::STANDARD.encode(signed.to_string())
        }
    }

    /// The shell with the updater plugin and `key` built in (or none), version 0.6.2.
    pub(crate) fn app(key: Option<&str>) -> tauri::App<tauri::test::MockRuntime> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".into(),
            serde_json::json!({ "pubkey": key.unwrap_or(""), "requireSignedVersion": true }),
        );
        context.package_info_mut().version = "0.6.2".parse().unwrap();
        tauri::test::mock_builder()
            .plugin(crate::update::plugin())
            .build(context)
            .expect("the shell with the updater")
    }

    const APPIMAGE: &str = "Madrasa_0.6.3_amd64.AppImage";
    const SETUP: &str = "Madrasa_0.6.3_x64-setup.exe";

    pub(crate) fn package() -> Vec<u8> {
        let mut bytes = b"\x7fELF".to_vec();
        bytes.extend((0..4096u32).flat_map(|n| n.to_le_bytes()));
        bytes
    }

    /// A new folder for one test. Its name must not depend on the clock alone: many tests
    /// ask for theirs under the same `name` at the same moment.
    pub(crate) fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "madrasa-update-{name}-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Tests run side by side, and each needs a folder nobody else writes in. (Named by
    /// the clock alone, two tests that started within one tick of it shared a folder:
    /// on Windows one test then found the program another had "installed".)
    #[test]
    fn every_test_gets_a_folder_of_its_own() {
        let made: Vec<PathBuf> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..8)
                .map(|_| s.spawn(|| (0..400).map(|_| folder("same")).collect::<Vec<_>>()))
                .collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect()
        });
        let distinct: std::collections::HashSet<&PathBuf> = made.iter().collect();
        for dir in &distinct {
            let _ = std::fs::remove_dir_all(dir);
        }
        assert_eq!(
            distinct.len(),
            made.len(),
            "two tests were given one folder"
        );
    }

    #[test]
    fn a_package_signed_with_the_built_in_key_is_accepted() {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let bytes = package();
        let signature = signer.sign(&bytes, APPIMAGE, Some("0.6.3"));
        let about = metadata("0.6.3", "https://example.invalid/p", &signature);
        let verified = verify(
            app.handle(),
            built_in_key(app.config()).as_deref(),
            Install::AppImage,
            &about,
            &bytes,
        )
        .expect("ours");
        assert_eq!(verified.version, Version::parse("0.6.3").unwrap());
        assert_eq!(verified.file, APPIMAGE);
        assert_eq!(verified.signed_at, Some(1798441584));
    }

    #[test]
    fn an_unsigned_package_is_refused() {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let bytes = package();
        for nothing in ["", "   ", "\n"] {
            let about = metadata("0.6.3", "https://example.invalid/p", nothing);
            assert_eq!(
                verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
                Err(Refusal::Unsigned)
            );
        }
        // And something that only looks like a signature's place.
        for junk in ["not a signature", "aGVsbG8gd29ybGQ="] {
            let about = metadata("0.6.3", "https://example.invalid/p", junk);
            assert_eq!(
                verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
                Err(Refusal::NotASignature),
                "{junk}"
            );
        }
    }

    #[test]
    fn a_package_signed_with_another_key_is_refused() {
        let ours = Signer::new();
        let theirs = Signer::new();
        let key = ours.public();
        let app = app(Some(&key));
        let bytes = package();
        // A perfectly good signature, by someone else.
        let signature = theirs.sign(&bytes, APPIMAGE, Some("0.6.3"));
        let about = metadata("0.6.3", "https://example.invalid/p", &signature);
        assert_eq!(
            verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
            Err(Refusal::OtherKey)
        );
    }

    #[test]
    fn a_package_changed_after_signing_is_refused() {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let bytes = package();
        let signature = signer.sign(&bytes, APPIMAGE, Some("0.6.3"));
        let about = metadata("0.6.3", "https://example.invalid/p", &signature);

        // One byte different.
        let mut changed = bytes.clone();
        changed[2000] ^= 1;
        assert_eq!(
            verify(
                app.handle(),
                Some(&key),
                Install::AppImage,
                &about,
                &changed
            ),
            Err(Refusal::Altered)
        );
        // Cut short, as a download that stopped.
        assert_eq!(
            verify(
                app.handle(),
                Some(&key),
                Install::AppImage,
                &about,
                &bytes[..1000]
            ),
            Err(Refusal::Altered)
        );
        // Something appended.
        let mut longer = bytes.clone();
        longer.extend_from_slice(b"extra");
        assert_eq!(
            verify(app.handle(), Some(&key), Install::AppImage, &about, &longer),
            Err(Refusal::Altered)
        );
        // The untouched file still passes: the refusals above are about the bytes.
        assert!(verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes).is_ok());
    }

    #[test]
    fn a_manifest_cannot_pass_an_older_package_off_as_a_newer_version() {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let bytes = package();
        // A genuine package of 0.6.1, announced as 0.9.0 by whoever serves the manifest.
        let old = signer.sign(&bytes, "Madrasa_0.6.1_amd64.AppImage", Some("0.6.1"));
        let about = metadata("0.9.0", "https://example.invalid/p", &old);
        assert_eq!(
            verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
            Err(Refusal::VersionMismatch {
                signed: "0.6.1".into(),
                announced: "0.9.0".into()
            })
        );
        // A signature made without a version cannot be used to get around that.
        let unversioned = signer.sign(&bytes, APPIMAGE, None);
        let about = metadata("0.9.0", "https://example.invalid/p", &unversioned);
        assert_eq!(
            verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
            Err(Refusal::NoSignedVersion)
        );
    }

    #[test]
    fn the_signed_line_cannot_be_rewritten() {
        use base64::Engine;
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let bytes = package();
        let signature = signer.sign(&bytes, "Madrasa_0.6.1_amd64.AppImage", Some("0.6.1"));
        // Someone edits the version inside the signature file to match a manifest.
        let engine = base64::engine::general_purpose::STANDARD;
        let text = String::from_utf8(engine.decode(&signature).unwrap()).unwrap();
        let forged = engine.encode(text.replace("version:0.6.1", "version:0.9.0"));
        assert_ne!(forged, signature);
        let about = metadata("0.9.0", "https://example.invalid/p", &forged);
        assert_eq!(
            verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
            Err(Refusal::Altered)
        );
    }

    #[test]
    fn a_good_package_for_another_kind_of_install_is_refused() {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let bytes = package();
        let signature = signer.sign(&bytes, SETUP, Some("0.6.3"));
        let about = metadata("0.6.3", "https://example.invalid/p", &signature);
        assert_eq!(
            verify(app.handle(), Some(&key), Install::AppImage, &about, &bytes),
            Err(Refusal::WrongKind { file: SETUP.into() })
        );
        assert!(verify(app.handle(), Some(&key), Install::Nsis, &about, &bytes).is_ok());
    }

    #[test]
    fn a_build_without_a_key_accepts_nothing() {
        let signer = Signer::new();
        let app = app(None);
        assert_eq!(built_in_key(app.config()), None);
        let bytes = package();
        let signature = signer.sign(&bytes, APPIMAGE, Some("0.6.3"));
        let about = metadata("0.6.3", "https://example.invalid/p", &signature);
        assert_eq!(
            verify(
                app.handle(),
                built_in_key(app.config()).as_deref(),
                Install::AppImage,
                &about,
                &bytes
            ),
            Err(Refusal::NoKey)
        );
        // Something in the key's place that is not a key counts as none.
        for not_a_key in ["hello", "aGVsbG8gd29ybGQ=", "RWRP0FnbQ7fQ"] {
            let app = self::app(Some(not_a_key));
            assert_eq!(built_in_key(app.config()), None, "{not_a_key}");
        }
        assert!(is_public_key(&signer.public()));
    }

    #[test]
    fn a_file_from_a_usb_stick_is_checked_with_the_sig_beside_it() {
        let signer = Signer::new();
        let key = signer.public();
        let app = app(Some(&key));
        let dir = folder("file");
        let bytes = package();
        // The name on the stick is not what is believed: the signed line is.
        let path = dir.join("renamed by someone.AppImage");
        std::fs::write(&path, &bytes).unwrap();

        // No .sig beside it.
        assert_eq!(
            verify_file(app.handle(), Some(&key), Install::AppImage, &path).map(|r| r.0),
            Err(Refusal::Unsigned)
        );
        // An empty one.
        let sig_path = dir.join("renamed by someone.AppImage.sig");
        std::fs::write(&sig_path, "").unwrap();
        assert_eq!(
            verify_file(app.handle(), Some(&key), Install::AppImage, &path).map(|r| r.0),
            Err(Refusal::Unsigned)
        );
        // The real one.
        std::fs::write(&sig_path, signer.sign(&bytes, APPIMAGE, Some("0.6.3"))).unwrap();
        let (verified, about, read) =
            verify_file(app.handle(), Some(&key), Install::AppImage, &path).expect("ours");
        assert_eq!(verified.version.number(), "0.6.3");
        assert_eq!(verified.file, APPIMAGE);
        assert_eq!(read, bytes);
        // What is kept is enough to check the same bytes again later (tonight).
        assert!(verify(app.handle(), Some(&key), Install::AppImage, &about, &read).is_ok());

        // The file swapped for another after the signature was copied.
        std::fs::write(&path, b"\x7fELF something else entirely").unwrap();
        assert_eq!(
            verify_file(app.handle(), Some(&key), Install::AppImage, &path).map(|r| r.0),
            Err(Refusal::Altered)
        );
        // Another project's signature beside our file.
        std::fs::write(&path, &bytes).unwrap();
        std::fs::write(
            &sig_path,
            Signer::new().sign(&bytes, APPIMAGE, Some("0.6.3")),
        )
        .unwrap();
        assert_eq!(
            verify_file(app.handle(), Some(&key), Install::AppImage, &path).map(|r| r.0),
            Err(Refusal::OtherKey)
        );
        // No key in the build: nothing is read at all.
        assert_eq!(
            verify_file(app.handle(), None, Install::AppImage, &path).map(|r| r.0),
            Err(Refusal::NoKey)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_refusal_says_that_nothing_was_installed_or_what_to_do() {
        let all = [
            Refusal::NoKey,
            Refusal::Unsigned,
            Refusal::NotASignature,
            Refusal::OtherKey,
            Refusal::Altered,
            Refusal::NoSignedVersion,
            Refusal::VersionMismatch {
                signed: "0.6.1".into(),
                announced: "0.9.0".into(),
            },
            Refusal::WrongKind { file: SETUP.into() },
            Refusal::Unreadable {
                detail: "no such file".into(),
            },
            Refusal::Other { detail: "x".into() },
        ];
        let mut seen = std::collections::HashSet::new();
        for refusal in all {
            let message = refusal.message();
            assert!(
                message.contains("not installed")
                    || message.contains("Nothing was installed")
                    || message.contains("by hand"),
                "{message}"
            );
            assert!(seen.insert(message), "two refusals with one message");
            let json = serde_json::to_value(&refusal).unwrap();
            assert!(json.get("code").and_then(|c| c.as_str()).is_some());
        }
    }

    fn repository() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    fn run_any(program: &str, args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
        let mut command = if cfg!(windows) && program == "pnpm" {
            let mut c = std::process::Command::new("cmd");
            c.args(["/C", "pnpm"]);
            c
        } else {
            std::process::Command::new(program)
        };
        command
            .args(args)
            .envs(envs.iter().copied())
            .current_dir(repository())
            .output()
            .unwrap_or_else(|e| panic!("{program} could not be run: {e}"))
    }

    fn run(program: &str, args: &[&str], envs: &[(&str, &str)]) -> String {
        let output = run_any(program, args, envs);
        assert!(
            output.status.success(),
            "{program} {args:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// The key ID of a public key as `tauri signer generate` writes it, printed the way
    /// minisign prints it.
    fn key_id(public: &str) -> String {
        use base64::Engine;
        let engine = base64::engine::general_purpose::STANDARD;
        let text = String::from_utf8(engine.decode(public.trim()).unwrap()).unwrap();
        let key = engine.decode(text.lines().nth(1).unwrap().trim()).unwrap();
        key[2..10]
            .iter()
            .rev()
            .map(|b| format!("{b:02X}"))
            .collect()
    }

    /// The whole chain a release goes through, with a key made here and thrown away: the
    /// Tauri CLI makes the key, `scripts/check-update-key.sh` matches its halves,
    /// `scripts/sign-update.sh` signs three packages, `scripts/update-manifest.sh` writes
    /// `latest.json`, and the app takes each package out of that manifest and verifies it
    /// through the updater. What the Release workflow publishes is what an install accepts.
    ///
    /// Needs `pnpm install` done, `jq` and `minisign`. Runs when
    /// `MADRASA_TEST_RELEASE_SCRIPTS=1` (CI sets it in the Linux job); says so when not.
    #[test]
    fn what_the_release_scripts_sign_and_list_is_what_the_app_accepts() {
        if std::env::var("MADRASA_TEST_RELEASE_SCRIPTS").as_deref() != Ok("1") {
            eprintln!("skipped: set MADRASA_TEST_RELEASE_SCRIPTS=1 (needs pnpm, jq, minisign)");
            return;
        }
        let dir = folder("release");
        let dir_text = dir.to_str().unwrap();
        let key_path = dir.join("throwaway.key");
        run(
            "pnpm",
            &[
                "--dir",
                "apps/desktop",
                "exec",
                "tauri",
                "signer",
                "generate",
                "--ci",
                "-p",
                "made-for-one-test",
                "-w",
                key_path.to_str().unwrap(),
            ],
            &[],
        );
        let private = std::fs::read_to_string(&key_path).unwrap();
        let public = std::fs::read_to_string(dir.join("throwaway.key.pub")).unwrap();
        let public = public.trim();
        assert!(is_public_key(public), "what the CLI calls a public key");
        let secrets = [
            ("TAURI_SIGNING_PRIVATE_KEY", private.as_str()),
            ("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "made-for-one-test"),
            ("UPDATE_PUBLIC_KEY", public),
        ];

        // The two halves are a pair, and the script says so, with the ID they share.
        let said = run_any("bash", &["scripts/check-update-key.sh"], &secrets);
        assert!(said.status.success());
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "signing=on");
        let id = key_id(public);
        assert_eq!(id.len(), 16, "a key ID is eight bytes: {id}");
        let words = String::from_utf8_lossy(&said.stderr).into_owned();
        assert!(
            words.contains(&format!("Key ID of both halves: {id}")),
            "{words}"
        );

        // The private half of one key and the public half of another: the script stops,
        // and names both keys by their IDs so the owner can tell which file is where.
        // Nothing of the private key or its password is in what it says.
        let other_path = dir.join("another.key");
        run(
            "pnpm",
            &[
                "--dir",
                "apps/desktop",
                "exec",
                "tauri",
                "signer",
                "generate",
                "--ci",
                "-p",
                "made-for-one-test",
                "-w",
                other_path.to_str().unwrap(),
            ],
            &[],
        );
        let other_public = std::fs::read_to_string(dir.join("another.key.pub")).unwrap();
        let other_public = other_public.trim();
        let other_id = key_id(other_public);
        assert_ne!(id, other_id);
        let mismatched = [
            ("TAURI_SIGNING_PRIVATE_KEY", private.as_str()),
            ("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "made-for-one-test"),
            ("UPDATE_PUBLIC_KEY", other_public),
        ];
        let said = run_any("bash", &["scripts/check-update-key.sh"], &mismatched);
        assert!(!said.status.success(), "a mismatched pair was accepted");
        assert!(!String::from_utf8_lossy(&said.stdout).contains("signing=on"));
        let words = String::from_utf8_lossy(&said.stderr).into_owned();
        assert!(words.contains("NOT the pair"), "{words}");
        assert!(
            words.contains(&format!(
                "Key ID of the public key in tauri.conf.json: {other_id}"
            )),
            "{words}"
        );
        assert!(
            words.contains(&format!(
                "Key ID of the key in the secret (from a signature it just made): {id}"
            )),
            "{words}"
        );
        assert!(
            !words.contains(private.trim()),
            "the private key was printed"
        );
        assert!(
            !words.contains("made-for-one-test"),
            "the password was printed"
        );

        // Three packages of a version newer than any, one per kind of install.
        let packages = [
            (Install::Nsis, "Madrasa_9.9.9_x64-setup.exe"),
            (Install::AppImage, "Madrasa_9.9.9_amd64.AppImage"),
            (Install::Deb, "Madrasa_9.9.9_amd64.deb"),
        ];
        let bundle = dir.join("bundle");
        std::fs::create_dir_all(&bundle).unwrap();
        let mut args = vec!["scripts/sign-update.sh".to_string(), "9.9.9".to_string()];
        for (n, (_, name)) in packages.iter().enumerate() {
            let mut bytes = package();
            bytes.push(n as u8);
            let path = bundle.join(name);
            std::fs::write(&path, bytes).unwrap();
            args.push(path.to_str().unwrap().to_string());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run("bash", &args, &secrets);

        let manifest = run(
            "bash",
            &["scripts/update-manifest.sh", "v9.9.9-alpha", dir_text],
            &[],
        );
        let manifest: serde_json::Value = serde_json::from_str(&manifest).expect("latest.json");
        assert_eq!(manifest["version"], "9.9.9");
        assert_eq!(manifest["platforms"].as_object().unwrap().len(), 3);

        let app = app(Some(public));
        let key = built_in_key(app.config());
        assert!(key.is_some(), "the CLI's public key is one the app reads");
        if arch() == "x86_64" {
            for (install, name) in packages {
                let about = of_manifest(&manifest, install)
                    .unwrap_or_else(|| panic!("no {install:?} in the manifest"));
                assert!(about["url"]
                    .as_str()
                    .unwrap()
                    .ends_with(&format!("/releases/download/v9.9.9-alpha/{name}")));
                let bytes = std::fs::read(bundle.join(name)).unwrap();
                let verified = verify(app.handle(), key.as_deref(), install, &about, &bytes)
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(verified.version.number(), "9.9.9");
                assert_eq!(verified.file, name);
                // And the same file as it would come from a USB stick, with its .sig.
                let (from_file, _, _) =
                    verify_file(app.handle(), key.as_deref(), install, &bundle.join(name))
                        .unwrap_or_else(|e| panic!("{name} from a file: {e}"));
                assert_eq!(from_file, verified);
                // One kind's entry does not vouch for another kind's file.
                let other = std::fs::read(bundle.join(packages[0].1)).unwrap();
                if other != bytes {
                    assert_eq!(
                        verify(app.handle(), key.as_deref(), install, &about, &other),
                        Err(Refusal::Altered)
                    );
                }
            }
        }

        // An install built with a different key refuses all of it.
        let stranger = Signer::new().public();
        let other_app = self::app(Some(&stranger));
        let about = of_manifest(&manifest, Install::AppImage);
        if let Some(about) = about {
            let bytes = std::fs::read(bundle.join(packages[1].1)).unwrap();
            assert_eq!(
                verify(
                    other_app.handle(),
                    Some(&stranger),
                    Install::AppImage,
                    &about,
                    &bytes
                ),
                Err(Refusal::OtherKey)
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The key committed in `tauri.conf.json` is the owner's public key (there since
    /// 2026-12-28). A typo there would make every install refuse every update, and an
    /// empty value would build a program that can never update itself.
    #[test]
    fn the_committed_key_is_a_public_key_and_the_signed_version_is_required() {
        let text = include_str!("../../tauri.conf.json");
        let conf: serde_json::Value = serde_json::from_str(text).unwrap();
        let updater = &conf["plugins"]["updater"];
        let key = updater["pubkey"].as_str().expect("plugins.updater.pubkey");
        assert!(
            !key.is_empty(),
            "the update key is gone from tauri.conf.json"
        );
        assert!(is_public_key(key), "not a public key");
        assert_eq!(key, key.trim(), "space around the key");
        assert_eq!(updater["requireSignedVersion"], serde_json::json!(true));
        // Nothing is asked without an address chosen by the shell at the time.
        assert!(updater["endpoints"].as_array().is_none_or(|e| e.is_empty()));
        // The window may not reach the updater: only the shell's commands do.
        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
        let permissions = capability["permissions"].as_array().unwrap();
        assert!(
            permissions
                .iter()
                .all(|p| !p.as_str().unwrap_or_default().starts_with("updater:")),
            "the window must not be given the updater"
        );
    }
}
