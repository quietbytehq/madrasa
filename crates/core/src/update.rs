//! In-app updates: the rules that need no network, no disk and no database (ADR 0015).
//!
//! Which version is newer, which published releases an install is offered, what a client PC
//! may run beside its school server, and how the signed line of a package is read. The desktop
//! shell, the API and the hub all decide with these functions, so they cannot disagree.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

/// The file of a release that says what its packages are and how they are signed.
pub const MANIFEST: &str = "latest.json";

/// A Madrasa version: the number, and the label a release may carry after it
/// (`0.6.3-alpha`).
///
/// **The number decides order; the label never does.** `0.6.3-alpha`, `0.6.3-beta` and
/// `0.6.3` are the same version to the updater, because the installers, the manifest and the
/// signature all carry the number alone. Every release gets a new number
/// (docs/RELEASING.md).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub label: Option<String>,
}

impl Version {
    /// `0.6.3`, `v0.6.3`, `0.6.3-alpha`, `v0.6.3-alpha.2`, with or without build data after
    /// `+`. Anything else is not a version.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split('+').next().unwrap_or(text);
        let (numbers, label) = match text.split_once('-') {
            Some((numbers, label)) if !label.is_empty() => (numbers, Some(label.to_string())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut parts = numbers.split('.');
        let mut next = || -> Option<u64> {
            let part = parts.next()?;
            // "01" and "+1" are not numbers of a version.
            if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            if part.len() > 1 && part.starts_with('0') {
                return None;
            }
            part.parse().ok()
        };
        let (major, minor, patch) = (next()?, next()?, next()?);
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            label,
        })
    }

    /// The number alone, as the installers and the manifest carry it: `0.6.3`.
    pub fn number(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    /// The tag of the release that carries this version: `v0.6.3-alpha`.
    pub fn tag(&self) -> String {
        format!("v{self}")
    }

    /// Whether the version carries a label (`-alpha`, `-beta`).
    pub fn has_label(&self) -> bool {
        self.label.is_some()
    }

    /// Order by number. The label is not looked at.
    pub fn order(&self, other: &Version) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch))
    }

    pub fn is_newer_than(&self, other: &Version) -> bool {
        self.order(other) == Ordering::Greater
    }

    pub fn is_older_than(&self, other: &Version) -> bool {
        self.order(other) == Ordering::Less
    }

    /// The same number, whatever the labels.
    pub fn same_number(&self, other: &Version) -> bool {
        self.order(other) == Ordering::Equal
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(label) = &self.label {
            write!(f, "-{label}")?;
        }
        Ok(())
    }
}

/// A file attached to a release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// A published release, as much of it as the updater needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    /// Marked "pre-release" on GitHub.
    pub prerelease: bool,
    pub published_at: Option<String>,
    /// The release's text: what is shown before installing.
    pub notes: String,
    /// The release's page, for a person to open.
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    /// Where the release's manifest is, when it has one. A release without one was made
    /// without the signing key and is offered to no install.
    pub fn manifest(&self) -> Option<&str> {
        self.asset(MANIFEST)
    }

    pub fn asset(&self, name: &str) -> Option<&str> {
        self.assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.url.as_str())
    }

    /// The package of this release for one kind of install, by its file name.
    pub fn package(&self, install: Install) -> Option<&Asset> {
        self.assets
            .iter()
            .find(|a| Install::of_file(&a.name) == Some(install))
    }
}

/// Reads GitHub's list of a repository's releases (`GET /repos/{owner}/{repo}/releases`).
/// Drafts and releases whose tag is not a version are left out; the order is GitHub's.
pub fn releases(github_json: &str) -> Result<Vec<Release>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Listed {
        tag_name: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
        #[serde(default)]
        published_at: Option<String>,
        #[serde(default)]
        body: Option<String>,
        #[serde(default)]
        html_url: String,
        #[serde(default)]
        assets: Vec<ListedAsset>,
    }
    #[derive(Deserialize)]
    struct ListedAsset {
        name: String,
        browser_download_url: String,
        #[serde(default)]
        size: u64,
    }
    let listed: Vec<Listed> = serde_json::from_str(github_json)?;
    Ok(listed
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(&r.tag_name)?;
            Some(Release {
                tag: r.tag_name,
                version,
                prerelease: r.prerelease,
                published_at: r.published_at,
                notes: r.body.unwrap_or_default(),
                page: r.html_url,
                assets: r
                    .assets
                    .into_iter()
                    .map(|a| Asset {
                        name: a.name,
                        url: a.browser_download_url,
                        size: a.size,
                    })
                    .collect(),
            })
        })
        .collect())
}

/// Whether an install of `current` is offered `release` at all, before asking which is
/// newer: an install whose own version carries a label (a tester's build) is offered every
/// published release; an install of a plain version is offered plain releases only.
pub fn offered(current: &Version, release: &Release) -> bool {
    current.has_label() || (!release.prerelease && !release.version.has_label())
}

/// The newest release an install of `current` is offered, whether or not it can be installed
/// from inside the app. `None` when there is nothing newer.
pub fn newest_release<'a>(current: &Version, releases: &'a [Release]) -> Option<&'a Release> {
    releases
        .iter()
        .filter(|r| offered(current, r) && r.version.is_newer_than(current))
        .reduce(|best, r| {
            if r.version.is_newer_than(&best.version) {
                r
            } else {
                best
            }
        })
}

/// The newest release an install of `current` can update itself to: offered, newer, and
/// with a manifest.
pub fn newest_update<'a>(current: &Version, releases: &'a [Release]) -> Option<&'a Release> {
    let with_manifest: Vec<&Release> = releases.iter().filter(|r| r.manifest().is_some()).collect();
    with_manifest
        .into_iter()
        .filter(|r| offered(current, r) && r.version.is_newer_than(current))
        .reduce(|best, r| {
            if r.version.is_newer_than(&best.version) {
                r
            } else {
                best
            }
        })
}

/// The release that carries exactly this number and has a manifest: what a client PC needs
/// to match its school server.
pub fn release_of<'a>(version: &Version, releases: &'a [Release]) -> Option<&'a Release> {
    releases
        .iter()
        .find(|r| r.version.same_number(version) && r.manifest().is_some())
}

/// A client PC's version beside its school server's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agreement {
    Same,
    /// The client is behind: it is asked to update, and keeps working.
    ClientOlder,
    /// The client is ahead: it must not talk to the server until the two agree.
    ClientNewer,
}

pub fn agreement(client: &Version, server: &Version) -> Agreement {
    match client.order(server) {
        Ordering::Equal => Agreement::Same,
        Ordering::Less => Agreement::ClientOlder,
        Ordering::Greater => Agreement::ClientNewer,
    }
}

/// Where this PC stands: it holds the records (a school server, or a PC on its own), or it
/// is a client of a school server whose version is known or not yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Records,
    Client { server: Option<Version> },
}

/// What an install is offered after looking at the published releases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer<'a> {
    /// Nothing newer that this PC may run.
    UpToDate,
    /// This release, now.
    Update(&'a Release),
    /// Client: a newer release exists, but the school server does not run it yet. The
    /// server goes first.
    AfterServer(&'a Release),
    /// Client: the school server runs a newer version, and no published release with a
    /// manifest carries it (a build made by hand). Only a file can update this PC.
    NoPackage { server: Version },
    /// Client: the school server has not been reached, so its version is not known.
    ServerUnknown,
}

/// The one place that decides what a PC is offered.
///
/// A PC that holds the records is offered the newest release it can update itself to. A
/// client is offered exactly its server's version and nothing newer: **a client never runs
/// ahead of its server.**
pub fn offer<'a>(place: &Place, current: &Version, releases: &'a [Release]) -> Offer<'a> {
    match place {
        Place::Records => match newest_update(current, releases) {
            Some(release) => Offer::Update(release),
            None => Offer::UpToDate,
        },
        Place::Client { server: None } => Offer::ServerUnknown,
        Place::Client {
            server: Some(server),
        } => {
            if server.is_newer_than(current) {
                return match release_of(server, releases) {
                    Some(release) => Offer::Update(release),
                    None => Offer::NoPackage {
                        server: server.clone(),
                    },
                };
            }
            // Level with the server (or ahead of it, which the proxy refuses): say when
            // something newer is waiting for the server, offer nothing.
            match newest_update(server, releases) {
                Some(release) if release.version.is_newer_than(current) => {
                    Offer::AfterServer(release)
                }
                _ => Offer::UpToDate,
            }
        }
    }
}

/// Why a package is not installed on this PC although its signature is good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotThisVersion {
    /// The package is this version or an older one.
    NotNewer,
    /// Client: the package is newer than the school server.
    AheadOfServer { server: Version },
    /// Client: the school server's version is not known yet.
    ServerUnknown,
}

/// Whether a verified package of `package` may be installed here. Used for a file from a
/// USB stick, and once more at the moment of installing, when a planned update's time has
/// come.
pub fn may_install(
    place: &Place,
    current: &Version,
    package: &Version,
) -> Result<(), NotThisVersion> {
    if !package.is_newer_than(current) {
        return Err(NotThisVersion::NotNewer);
    }
    match place {
        Place::Records => Ok(()),
        Place::Client { server: None } => Err(NotThisVersion::ServerUnknown),
        Place::Client {
            server: Some(server),
        } => {
            if package.is_newer_than(server) {
                Err(NotThisVersion::AheadOfServer {
                    server: server.clone(),
                })
            } else {
                Ok(())
            }
        }
    }
}

/// How Madrasa was installed on a PC, which decides what replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Install {
    /// The Windows installer.
    Nsis,
    /// The Linux AppImage.
    AppImage,
    /// The Debian package: replaced by the system, not by the app.
    Deb,
}

impl Install {
    pub const ALL: [Install; 3] = [Install::Nsis, Install::AppImage, Install::Deb];

    /// The name of this kind in a manifest's `platforms` (the part after the processor).
    pub fn name(self) -> &'static str {
        match self {
            Install::Nsis => "nsis",
            Install::AppImage => "appimage",
            Install::Deb => "deb",
        }
    }

    pub fn os(self) -> &'static str {
        match self {
            Install::Nsis => "windows",
            Install::AppImage | Install::Deb => "linux",
        }
    }

    /// The key of this kind in a manifest's `platforms`: `windows-x86_64-nsis`.
    pub fn target(self, arch: &str) -> String {
        format!("{}-{arch}-{}", self.os(), self.name())
    }

    /// Whether the app replaces itself (the Windows installer, the AppImage) or shows a
    /// link (the `.deb`).
    pub fn updates_itself(self) -> bool {
        !matches!(self, Install::Deb)
    }

    /// The kind of install a package file is for, by the ending of its name:
    /// `Madrasa_0.6.3_x64-setup.exe`, `Madrasa_0.6.3_amd64.AppImage`,
    /// `Madrasa_0.6.3_amd64.deb`.
    pub fn of_file(name: &str) -> Option<Install> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with("-setup.exe") {
            Some(Install::Nsis)
        } else if lower.ends_with(".appimage") {
            Some(Install::AppImage)
        } else if lower.ends_with(".deb") {
            Some(Install::Deb)
        } else {
            None
        }
    }
}

/// The processor of a package, as a manifest names it, from the installer's file name
/// (`x64`, `amd64` → `x86_64`; `arm64`, `aarch64` → `aarch64`).
pub fn arch_of_file(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let has = |part: &str| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|piece| piece == part)
    };
    if has("x64") || has("amd64") || has("x86_64") || lower.contains("x86_64") {
        Some("x86_64")
    } else if has("arm64") || has("aarch64") {
        Some("aarch64")
    } else {
        None
    }
}

/// The line of a package's signature that the signature itself covers (minisign's "trusted
/// comment"), as the Tauri signer writes it: `timestamp:…<TAB>file:…<TAB>version:…`.
///
/// **Reading it proves nothing.** It is only to be believed after the signature has been
/// verified against the built-in key, which checks this line too.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignedLine {
    /// The name the file had when it was signed.
    pub file: Option<String>,
    /// The version it was signed for.
    pub version: Option<String>,
    /// When, in seconds since 1970.
    pub timestamp: Option<i64>,
}

impl SignedLine {
    pub fn parse(trusted_comment: &str) -> SignedLine {
        let mut line = SignedLine::default();
        for field in trusted_comment.trim().split('\t') {
            if let Some(file) = field.strip_prefix("file:") {
                line.file = Some(file.to_string());
            } else if let Some(version) = field.strip_prefix("version:") {
                line.version = Some(version.to_string());
            } else if let Some(timestamp) = field.strip_prefix("timestamp:") {
                line.timestamp = timestamp.parse().ok();
            }
        }
        line
    }

    /// Out of the text of a `.sig` file (base64 of minisign's four lines), without checking
    /// anything. `None` when the text is not a signature at all.
    pub fn of_signature(sig_text: &str) -> Option<SignedLine> {
        use base64::Engine;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(sig_text.trim())
            .ok()?;
        let text = String::from_utf8(decoded).ok()?;
        let mut lines = text.lines();
        let untrusted = lines.next()?;
        let _signature = lines.next()?;
        let trusted = lines.next()?;
        let _global = lines.next()?;
        if !untrusted.starts_with("untrusted comment:") {
            return None;
        }
        let trusted = trusted.strip_prefix("trusted comment: ")?;
        Some(SignedLine::parse(trusted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap_or_else(|| panic!("{text} is a version"))
    }

    fn release(tag: &str, prerelease: bool, manifest: bool) -> Release {
        let version = v(tag);
        let mut assets = vec![Asset {
            name: format!("Madrasa_{}_x64-setup.exe", version.number()),
            url: format!("https://example.invalid/{tag}/setup.exe"),
            size: 1,
        }];
        if manifest {
            assets.push(Asset {
                name: MANIFEST.into(),
                url: format!("https://example.invalid/{tag}/latest.json"),
                size: 1,
            });
        }
        Release {
            tag: tag.into(),
            version,
            prerelease,
            published_at: None,
            notes: String::new(),
            page: format!("https://example.invalid/{tag}"),
            assets,
        }
    }

    #[test]
    fn versions_are_read_with_and_without_v_and_label() {
        assert_eq!(v("0.6.3").number(), "0.6.3");
        assert_eq!(v("v0.6.3").label, None);
        assert_eq!(v("v0.6.3-alpha").label.as_deref(), Some("alpha"));
        assert_eq!(v("0.6.3-alpha.2").to_string(), "0.6.3-alpha.2");
        assert_eq!(v("0.6.3-alpha").tag(), "v0.6.3-alpha");
        assert_eq!(v("1.10.0+build.5").number(), "1.10.0");
        assert_eq!(v(" 12.0.1 ").major, 12);
        for not_a_version in [
            "",
            "v",
            "0.6",
            "0.6.3.1",
            "0.6.x",
            "0.06.3",
            "0.6.3-",
            "-0.6.3",
            "nexus",
            "0.6.-3",
            "0..3",
            "1.2.3456789012",
        ] {
            assert_eq!(Version::parse(not_a_version), None, "{not_a_version:?}");
        }
    }

    #[test]
    fn the_number_decides_order_and_the_label_never_does() {
        assert!(v("0.6.3").is_newer_than(&v("0.6.2")));
        assert!(v("0.10.0").is_newer_than(&v("0.9.9")), "numbers, not text");
        assert!(v("1.0.0").is_newer_than(&v("0.99.99")));
        assert!(v("0.6.2").is_older_than(&v("0.6.3-alpha")));
        // The label is not looked at, in either direction.
        assert!(v("0.6.3-alpha").same_number(&v("0.6.3")));
        assert!(v("0.6.3-alpha").same_number(&v("0.6.3-beta")));
        assert!(!v("0.6.3").is_newer_than(&v("0.6.3-alpha")));
        assert!(!v("0.6.3-beta").is_newer_than(&v("0.6.3-alpha")));
        assert!(!v("0.6.3-alpha").is_older_than(&v("0.6.3")));
        // Nothing is newer than itself.
        assert!(!v("0.6.3").is_newer_than(&v("0.6.3")));
    }

    #[test]
    fn github_releases_are_read_and_drafts_and_other_tags_left_out() {
        let json = r#"[
          {"tag_name":"v0.6.4-alpha","draft":true,"prerelease":true,"published_at":null,
           "body":"not out yet","html_url":"https://github.com/o/r/releases/tag/untagged",
           "assets":[]},
          {"tag_name":"v0.6.3-alpha","draft":false,"prerelease":true,
           "published_at":"2027-01-05T06:00:00Z","body":"What is new\n- updates",
           "html_url":"https://github.com/o/r/releases/tag/v0.6.3-alpha",
           "assets":[
             {"name":"latest.json","browser_download_url":"https://github.com/o/r/releases/download/v0.6.3-alpha/latest.json","size":900},
             {"name":"Madrasa_0.6.3_x64-setup.exe","browser_download_url":"https://github.com/o/r/releases/download/v0.6.3-alpha/Madrasa_0.6.3_x64-setup.exe","size":70000000},
             {"name":"Madrasa_0.6.3_amd64.deb","browser_download_url":"https://github.com/o/r/releases/download/v0.6.3-alpha/Madrasa_0.6.3_amd64.deb","size":70000000}
           ]},
          {"tag_name":"manual-2026","draft":false,"prerelease":false,"assets":[]},
          {"tag_name":"v0.6.0-alpha","draft":false,"prerelease":true,"body":null,"assets":[]}
        ]"#;
        let list = releases(json).unwrap();
        let tags: Vec<&str> = list.iter().map(|r| r.tag.as_str()).collect();
        assert_eq!(tags, ["v0.6.3-alpha", "v0.6.0-alpha"]);
        let newest = &list[0];
        assert_eq!(newest.notes, "What is new\n- updates");
        assert!(newest.manifest().unwrap().ends_with("/latest.json"));
        assert_eq!(
            newest.package(Install::Nsis).unwrap().name,
            "Madrasa_0.6.3_x64-setup.exe"
        );
        assert_eq!(
            newest.package(Install::Deb).unwrap().name,
            "Madrasa_0.6.3_amd64.deb"
        );
        assert!(newest.package(Install::AppImage).is_none());
        assert_eq!(list[1].notes, "");
        assert!(list[1].manifest().is_none());
        assert!(releases("{\"message\":\"rate limited\"}").is_err());
    }

    #[test]
    fn a_testers_build_is_offered_every_release_and_a_plain_one_only_plain_releases() {
        let list = [
            release("v0.7.0-beta", true, true),
            release("v0.6.5", false, true),
            release("v0.6.4-alpha", true, true),
        ];
        // A tester's build: the newest of all.
        assert_eq!(
            newest_update(&v("0.6.3-alpha"), &list).unwrap().tag,
            "v0.7.0-beta"
        );
        // A plain build: the newest plain release, never a pre-release.
        assert_eq!(newest_update(&v("0.6.3"), &list).unwrap().tag, "v0.6.5");
        assert_eq!(newest_update(&v("0.6.5"), &list), None);
        // A release marked pre-release on GitHub is not offered to a plain build even when
        // its tag carries no label, and neither is a labelled tag someone forgot to mark.
        let mislabelled = [
            release("v0.8.0", true, true),
            release("v0.9.0-rc", false, true),
        ];
        assert_eq!(newest_update(&v("0.6.5"), &mislabelled), None);
        assert_eq!(
            newest_update(&v("0.6.5-alpha"), &mislabelled).unwrap().tag,
            "v0.9.0-rc"
        );
    }

    #[test]
    fn the_newest_is_chosen_by_number_whatever_the_order_of_the_list() {
        let list = [
            release("v0.6.4-alpha", true, true),
            release("v0.10.0-alpha", true, true),
            release("v0.9.0-alpha", true, true),
            release("v0.6.3-alpha", true, true),
        ];
        let current = v("0.6.3-alpha");
        assert_eq!(newest_update(&current, &list).unwrap().tag, "v0.10.0-alpha");
        assert_eq!(newest_update(&v("0.10.0-alpha"), &list), None);
        assert_eq!(
            newest_update(&v("0.11.0-alpha"), &list),
            None,
            "no way back"
        );
    }

    #[test]
    fn a_release_without_a_manifest_is_not_an_update_but_is_still_a_release() {
        let list = [
            release("v0.6.5-alpha", true, false),
            release("v0.6.4-alpha", true, true),
        ];
        let current = v("0.6.3-alpha");
        assert_eq!(newest_update(&current, &list).unwrap().tag, "v0.6.4-alpha");
        assert_eq!(newest_release(&current, &list).unwrap().tag, "v0.6.5-alpha");
        assert_eq!(release_of(&v("0.6.5"), &list), None);
        assert_eq!(release_of(&v("0.6.4"), &list).unwrap().tag, "v0.6.4-alpha");
    }

    #[test]
    fn a_pc_with_the_records_is_offered_the_newest() {
        let list = [
            release("v0.6.5-alpha", true, true),
            release("v0.6.4-alpha", true, true),
        ];
        assert_eq!(
            offer(&Place::Records, &v("0.6.3-alpha"), &list),
            Offer::Update(&list[0])
        );
        assert_eq!(
            offer(&Place::Records, &v("0.6.5-alpha"), &list),
            Offer::UpToDate
        );
    }

    #[test]
    fn a_client_is_offered_its_servers_version_and_never_a_newer_one() {
        let list = [
            release("v0.6.5-alpha", true, true),
            release("v0.6.4-alpha", true, true),
            release("v0.6.3-alpha", true, true),
        ];
        let client = |server: &str| Place::Client {
            server: Some(v(server)),
        };
        // Behind its server: exactly the server's version, though a newer one is out.
        assert_eq!(
            offer(&client("0.6.4-alpha"), &v("0.6.3-alpha"), &list),
            Offer::Update(&list[1])
        );
        // Two behind: still the server's, not the one in between and not the newest.
        assert_eq!(
            offer(&client("0.6.5-alpha"), &v("0.6.3-alpha"), &list),
            Offer::Update(&list[0])
        );
        // Level with its server while a newer release is out: the server goes first.
        assert_eq!(
            offer(&client("0.6.4-alpha"), &v("0.6.4-alpha"), &list),
            Offer::AfterServer(&list[0])
        );
        // Level with its server on the newest: nothing to do.
        assert_eq!(
            offer(&client("0.6.5-alpha"), &v("0.6.5-alpha"), &list),
            Offer::UpToDate
        );
        // Ahead of its server (the proxy refuses it elsewhere): still nothing to install;
        // what is newer waits for the server like everything else.
        assert_eq!(
            offer(&client("0.6.3-alpha"), &v("0.6.4-alpha"), &list),
            Offer::AfterServer(&list[0])
        );
        assert_eq!(
            offer(&client("0.6.3-alpha"), &v("0.6.5-alpha"), &list),
            Offer::UpToDate
        );
        // The server has not been reached: nothing is offered on a guess.
        assert_eq!(
            offer(&Place::Client { server: None }, &v("0.6.3-alpha"), &list),
            Offer::ServerUnknown
        );
        // The server runs a build no release carries.
        assert_eq!(
            offer(&client("0.6.9"), &v("0.6.3-alpha"), &list),
            Offer::NoPackage { server: v("0.6.9") }
        );
    }

    #[test]
    fn a_client_beside_its_server() {
        assert_eq!(agreement(&v("0.6.3"), &v("0.6.3-alpha")), Agreement::Same);
        assert_eq!(
            agreement(&v("0.6.2-alpha"), &v("0.6.3-alpha")),
            Agreement::ClientOlder
        );
        assert_eq!(
            agreement(&v("0.6.4-alpha"), &v("0.6.3-alpha")),
            Agreement::ClientNewer
        );
        assert_eq!(agreement(&v("0.10.0"), &v("0.9.0")), Agreement::ClientNewer);
    }

    #[test]
    fn a_package_is_installed_only_when_newer_and_on_a_client_not_ahead_of_the_server() {
        let current = v("0.6.3-alpha");
        assert_eq!(may_install(&Place::Records, &current, &v("0.6.4")), Ok(()));
        assert_eq!(
            may_install(&Place::Records, &current, &v("0.6.3")),
            Err(NotThisVersion::NotNewer),
            "the same number under another label is not an update"
        );
        assert_eq!(
            may_install(&Place::Records, &current, &v("0.6.2")),
            Err(NotThisVersion::NotNewer),
            "never backwards"
        );
        let client = Place::Client {
            server: Some(v("0.6.4-alpha")),
        };
        assert_eq!(may_install(&client, &current, &v("0.6.4")), Ok(()));
        assert_eq!(
            may_install(&client, &current, &v("0.6.5")),
            Err(NotThisVersion::AheadOfServer {
                server: v("0.6.4-alpha")
            })
        );
        assert_eq!(
            may_install(&Place::Client { server: None }, &current, &v("0.6.4")),
            Err(NotThisVersion::ServerUnknown)
        );
    }

    #[test]
    fn kinds_of_install_and_their_names_in_a_manifest() {
        assert_eq!(Install::Nsis.target("x86_64"), "windows-x86_64-nsis");
        assert_eq!(Install::AppImage.target("x86_64"), "linux-x86_64-appimage");
        assert_eq!(Install::Deb.target("aarch64"), "linux-aarch64-deb");
        assert!(Install::Nsis.updates_itself());
        assert!(Install::AppImage.updates_itself());
        assert!(!Install::Deb.updates_itself());
        assert_eq!(
            Install::of_file("Madrasa_0.6.3_x64-setup.exe"),
            Some(Install::Nsis)
        );
        assert_eq!(
            Install::of_file("Madrasa_0.6.3_amd64.AppImage"),
            Some(Install::AppImage)
        );
        assert_eq!(
            Install::of_file("Madrasa_0.6.3_amd64.deb"),
            Some(Install::Deb)
        );
        for other in [
            "Madrasa_0.6.3_amd64.AppImage.sig",
            "latest.json",
            "madrasa-parent-0.6.3.apk",
            "setup.exe",
            "Madrasa-User-Manual-EN.pdf",
        ] {
            assert_eq!(Install::of_file(other), None, "{other}");
        }
        assert_eq!(arch_of_file("Madrasa_0.6.3_x64-setup.exe"), Some("x86_64"));
        assert_eq!(arch_of_file("Madrasa_0.6.3_amd64.AppImage"), Some("x86_64"));
        assert_eq!(arch_of_file("Madrasa_0.6.3_arm64.deb"), Some("aarch64"));
        assert_eq!(arch_of_file("Madrasa_0.6.3.deb"), None);
    }

    #[test]
    fn the_signed_line_is_read_field_by_field() {
        let line = SignedLine::parse(
            "timestamp:1798441584\tfile:Madrasa_0.6.3_amd64.AppImage\tversion:0.6.3",
        );
        assert_eq!(line.file.as_deref(), Some("Madrasa_0.6.3_amd64.AppImage"));
        assert_eq!(line.version.as_deref(), Some("0.6.3"));
        assert_eq!(line.timestamp, Some(1798441584));
        // A signature made without a version (an older signer) has none: it is refused
        // later, not guessed from the file's name.
        let old = SignedLine::parse("timestamp:1\tfile:Madrasa_0.6.3_amd64.AppImage");
        assert_eq!(old.version, None);
        assert_eq!(SignedLine::parse(""), SignedLine::default());
    }

    #[test]
    fn the_signed_line_is_found_in_the_text_of_a_sig_file() {
        // Made with `tauri signer sign --app-version 0.6.3` and a key thrown away afterwards.
        let sig = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSUDBGbmJRN2ZRK3ArVTAycjJvR2NQM3BRaTd2QUxRSjFGTmR5YzVja3JzVkVsSXExckg0dXA5MWZETDBYenRNNDRwRGVleTg4L2l6czllbHNXazBBNmo1MmI5dDZYTHc0PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NDQxNTg0CWZpbGU6TWFkcmFzYV8wLjYuM19hbWQ2NC5BcHBJbWFnZQl2ZXJzaW9uOjAuNi4zCi9hUk1vZzl2a09ueTdxVFhJVnlGaVYwdkFuSVlWYmdidkV3RXdKWGFnMXk5VFd2T2ZUQTlQRjA3RWJSS0JrN2VJaFdPeGc5WEJSaVB2M3RoSU82VEJnPT0K";
        let line = SignedLine::of_signature(sig).expect("a signature");
        assert_eq!(line.file.as_deref(), Some("Madrasa_0.6.3_amd64.AppImage"));
        assert_eq!(line.version.as_deref(), Some("0.6.3"));
        // With the line breaks an editor or a download may add around it.
        assert!(SignedLine::of_signature(&format!("\n{sig}\r\n")).is_some());
        for not_a_signature in ["", "hello", "aGVsbG8=", "dW50cnVzdGVkIGNvbW1lbnQ6IHg="] {
            assert_eq!(SignedLine::of_signature(not_a_signature), None);
        }
    }
}
