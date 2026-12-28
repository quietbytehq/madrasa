//! The program as it was before an update, kept so that it can be put back (ADR 0015 §3).
//!
//! When the new program cannot bring the school's records to its version, the records go
//! back as they were (`madrasa_db::guard`). That alone would leave a program that cannot
//! open them. So before the installer runs, the running program is copied into the data
//! folder, and the new program, when it has to give up, puts that copy back in its own
//! place and starts it.
//!
//! What "the program" is depends on how Madrasa was installed: one file (the AppImage) or
//! the folder the Windows installer filled. A `.deb` is the system's and is not kept: the
//! app cannot replace it either way.

use madrasa_api::private;
use madrasa_core::update::Install;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// Under the updates folder.
pub const FOLDER: &str = "kept";
/// Written last when keeping: a kept program without it was cut short and is not used.
const MARK: &str = "kept.json";
/// Where the files themselves go, beside the mark.
const FILES: &str = "program";
/// A file of the new program moved out of the way while the old one was put back. Windows
/// does not let a running program be deleted, only renamed; these are swept at a later start.
const REPLACED: &str = "madrasa-replaced";
const INCOMING: &str = "madrasa-incoming";

/// The program on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// One file is the whole program: the AppImage.
    File(PathBuf),
    /// A folder is the program: where the Windows installer put it.
    Folder(PathBuf),
}

impl Program {
    /// The running program, for an install that replaces itself. `appimage` is the path the
    /// AppImage runtime gives (`$APPIMAGE`), `exe` the running executable.
    pub fn installed(install: Install, appimage: Option<&Path>, exe: &Path) -> Option<Program> {
        match install {
            Install::AppImage => appimage.map(|p| Program::File(p.to_path_buf())),
            Install::Nsis => exe.parent().map(|dir| Program::Folder(dir.to_path_buf())),
            Install::Deb => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct KeptFile {
    /// Relative to the program's folder, with `/` between the parts.
    path: String,
    size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    version: String,
    /// `file` or `folder`.
    kind: String,
    files: Vec<KeptFile>,
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// Every file under `dir`, relative to it. Links are not followed and not kept; files this
/// module set aside earlier are left out.
fn files_under(dir: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(root: &Path, dir: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, found)?;
            } else if kind.is_file() {
                let ours = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e == REPLACED || e == INCOMING);
                if !ours {
                    found.push(path.strip_prefix(root).unwrap_or(&path).to_path_buf());
                }
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found)?;
    found.sort();
    Ok(found)
}

fn slashed(relative: &Path) -> String {
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// A relative path out of a mark, refused if it could point outside the program's folder.
fn inside(relative: &str) -> io::Result<PathBuf> {
    let path = PathBuf::from(relative);
    let plain = path
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if relative.is_empty() || !plain {
        return Err(other(format!(
            "the kept program names a file outside its folder: {relative}"
        )));
    }
    Ok(path)
}

/// Copy the running program into `<updates>/kept/<version>` and return that folder. A
/// program kept earlier is removed first: only the one before the update under way is
/// ever needed.
pub fn keep(program: &Program, version: &str, updates: &Path) -> io::Result<PathBuf> {
    let all = updates.join(FOLDER);
    if all.exists() {
        std::fs::remove_dir_all(&all)?;
    }
    let kept = all.join(version);
    let files_dir = kept.join(FILES);
    private::create_private_dir(updates)?;
    std::fs::create_dir_all(&files_dir)?;
    let (kind, root, relative) = match program {
        Program::File(file) => {
            let name = file
                .file_name()
                .ok_or_else(|| other("the program has no file name"))?;
            let root = file
                .parent()
                .ok_or_else(|| other("the program has no folder"))?
                .to_path_buf();
            ("file", root, vec![PathBuf::from(name)])
        }
        Program::Folder(dir) => ("folder", dir.clone(), files_under(dir)?),
    };
    let mut files = Vec::new();
    for rel in relative {
        let to = files_dir.join(&rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let size = std::fs::copy(root.join(&rel), &to)?;
        files.push(KeptFile {
            path: slashed(&rel),
            size,
        });
    }
    if files.is_empty() {
        return Err(other("there is no program to keep"));
    }
    let mark = Mark {
        version: version.to_string(),
        kind: kind.to_string(),
        files,
    };
    private::write_private(
        &kept.join(MARK),
        &serde_json::to_vec_pretty(&mark).map_err(io::Error::other)?,
    )?;
    Ok(kept)
}

/// The version of the program kept in `kept`, when it was kept whole.
pub fn version_of(kept: &Path) -> io::Result<String> {
    Ok(read_mark(kept)?.version)
}

fn read_mark(kept: &Path) -> io::Result<Mark> {
    let text = std::fs::read(kept.join(MARK)).map_err(|e| {
        other(format!(
            "the program kept before the update is not complete ({e})"
        ))
    })?;
    let mark: Mark = serde_json::from_slice(&text).map_err(io::Error::other)?;
    for file in &mark.files {
        let path = kept.join(FILES).join(inside(&file.path)?);
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size != file.size {
            return Err(other(format!(
                "the program kept before the update is not complete: {} is {size} bytes, not {}",
                file.path, file.size
            )));
        }
    }
    Ok(mark)
}

fn with_extension_added(path: &Path, extension: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".");
    name.push(extension);
    PathBuf::from(name)
}

/// Put one file in place of another that may be running. The new bytes are written beside
/// it and moved in with a rename; what was there is renamed away first where the system
/// will not let it be replaced directly (Windows, for a program that is running).
fn swap_in(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let incoming = with_extension_added(to, INCOMING);
    std::fs::copy(from, &incoming)?;
    #[cfg(unix)]
    {
        // `copy` carries the permissions; a rename over a running program is allowed.
        std::fs::rename(&incoming, to)
    }
    #[cfg(not(unix))]
    {
        let replaced = with_extension_added(to, REPLACED);
        let was_there = to.exists();
        if was_there {
            let _ = std::fs::remove_file(&replaced);
            std::fs::rename(to, &replaced)?;
        }
        match std::fs::rename(&incoming, to) {
            Ok(()) => {
                // Gone at once when nothing runs it; otherwise swept later.
                let _ = std::fs::remove_file(&replaced);
                Ok(())
            }
            Err(e) => {
                if was_there {
                    let _ = std::fs::rename(&replaced, to);
                }
                let _ = std::fs::remove_file(&incoming);
                Err(e)
            }
        }
    }
}

/// Put the kept program back where `program` is, and return its version. Nothing is
/// touched unless the kept program is whole. Files the newer program added are left where
/// they are: an older program does not look for them.
pub fn put_back(kept: &Path, program: &Program) -> io::Result<String> {
    let mark = read_mark(kept)?;
    let files = kept.join(FILES);
    match program {
        Program::File(target) => {
            let [only] = mark.files.as_slice() else {
                return Err(other("the kept program is not a single file"));
            };
            if mark.kind != "file" {
                return Err(other(
                    "the kept program is a folder, and this install is one file",
                ));
            }
            swap_in(&files.join(inside(&only.path)?), target)?;
        }
        Program::Folder(dir) => {
            if mark.kind != "folder" {
                return Err(other(
                    "the kept program is one file, and this install is a folder",
                ));
            }
            for file in &mark.files {
                let rel = inside(&file.path)?;
                swap_in(&files.join(&rel), &dir.join(&rel))?;
            }
        }
    }
    Ok(mark.version)
}

/// Remove what a put-back left set aside (see [`REPLACED`]), where it can be removed now.
pub fn sweep(program: &Program) {
    fn sweep_dir(dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                sweep_dir(&path);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e == REPLACED || e == INCOMING)
            {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    match program {
        Program::Folder(dir) => sweep_dir(dir),
        Program::File(file) => {
            for extension in [REPLACED, INCOMING] {
                let _ = std::fs::remove_file(with_extension_added(file, extension));
            }
        }
    }
}

/// Forget the kept program: the update is done, there is nothing to go back to.
pub fn discard(updates: &Path) {
    let all = updates.join(FOLDER);
    if all.exists() {
        if let Err(e) = std::fs::remove_dir_all(&all) {
            tracing::warn!(error = %e, "the program kept before the update could not be removed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "madrasa-kept-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn which_program_is_kept_depends_on_the_install() {
        let exe = Path::new("/opt/Madrasa/madrasa");
        let image = Path::new("/home/a/Madrasa.AppImage");
        assert_eq!(
            Program::installed(Install::AppImage, Some(image), exe),
            Some(Program::File(image.to_path_buf()))
        );
        // An AppImage that does not know where its file is cannot be kept.
        assert_eq!(Program::installed(Install::AppImage, None, exe), None);
        assert_eq!(
            Program::installed(Install::Nsis, None, exe),
            Some(Program::Folder(PathBuf::from("/opt/Madrasa")))
        );
        // The system's package is the system's.
        assert_eq!(Program::installed(Install::Deb, Some(image), exe), None);
    }

    #[test]
    fn a_single_file_program_is_kept_and_put_back_as_it_was() {
        let dir = temp("file");
        let updates = dir.join("data").join("updates");
        let image = dir.join("apps").join("Madrasa.AppImage");
        write(&image, "the program of 0.6.2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let program = Program::File(image.clone());

        let kept = keep(&program, "0.6.2", &updates).unwrap();
        assert_eq!(kept, updates.join("kept").join("0.6.2"));
        assert_eq!(version_of(&kept).unwrap(), "0.6.2");

        // The installer replaces the program.
        write(
            &image,
            "the program of 0.6.3, which cannot open the records",
        );
        assert_eq!(put_back(&kept, &program).unwrap(), "0.6.2");
        assert_eq!(read(&image), "the program of 0.6.2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&image).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755, "still a program that can be started");
        }
        // Nothing is left lying beside it.
        let beside: Vec<_> = std::fs::read_dir(image.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(beside, ["Madrasa.AppImage"]);

        // Done with: the next update keeps its own.
        discard(&updates);
        assert!(!updates.join("kept").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_folder_program_is_kept_and_put_back_file_by_file() {
        let dir = temp("folder");
        let updates = dir.join("data").join("updates");
        let install = dir.join("Programs").join("Madrasa");
        write(&install.join("Madrasa.exe"), "exe 0.6.2");
        write(&install.join("uninstall.exe"), "uninstaller 0.6.2");
        write(
            &install.join("resources").join("fonts").join("a.ttf"),
            "font 0.6.2",
        );
        let program = Program::Folder(install.clone());
        let kept = keep(&program, "0.6.2", &updates).unwrap();

        // The newer program: every file changed, one added.
        write(&install.join("Madrasa.exe"), "exe 0.6.3");
        write(&install.join("uninstall.exe"), "uninstaller 0.6.3");
        write(
            &install.join("resources").join("fonts").join("a.ttf"),
            "font 0.6.3",
        );
        write(&install.join("resources").join("new.dat"), "only in 0.6.3");

        assert_eq!(put_back(&kept, &program).unwrap(), "0.6.2");
        assert_eq!(read(&install.join("Madrasa.exe")), "exe 0.6.2");
        assert_eq!(read(&install.join("uninstall.exe")), "uninstaller 0.6.2");
        assert_eq!(
            read(&install.join("resources").join("fonts").join("a.ttf")),
            "font 0.6.2"
        );
        // What the newer program added stays; the older one does not look for it.
        assert_eq!(
            read(&install.join("resources").join("new.dat")),
            "only in 0.6.3"
        );
        sweep(&program);
        let left = files_under(&install).unwrap();
        assert_eq!(left.len(), 4, "{left:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn keeping_again_replaces_what_was_kept_before() {
        let dir = temp("again");
        let updates = dir.join("updates");
        let image = dir.join("Madrasa.AppImage");
        write(&image, "0.6.2");
        keep(&Program::File(image.clone()), "0.6.2", &updates).unwrap();
        write(&image, "0.6.3");
        let kept = keep(&Program::File(image.clone()), "0.6.3", &updates).unwrap();
        assert!(!updates.join("kept").join("0.6.2").exists());
        write(&image, "0.6.4");
        put_back(&kept, &Program::File(image.clone())).unwrap();
        assert_eq!(read(&image), "0.6.3");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A PC that lost power while the program was being kept must not later "put back" half
    /// a program over a whole one.
    #[test]
    fn a_program_that_was_not_kept_whole_is_never_put_back() {
        let dir = temp("partial");
        let updates = dir.join("updates");
        let install = dir.join("Madrasa");
        write(&install.join("Madrasa.exe"), "exe 0.6.2, all of it");
        write(&install.join("resources").join("a.dat"), "data 0.6.2");
        let program = Program::Folder(install.clone());
        let kept = keep(&program, "0.6.2", &updates).unwrap();
        write(&install.join("Madrasa.exe"), "exe 0.6.3");

        // Cut while copying: a file is shorter than the mark says.
        let copy = kept.join(FILES).join("Madrasa.exe");
        write(&copy, "exe 0.6");
        let refused = put_back(&kept, &program).unwrap_err().to_string();
        assert!(refused.contains("not complete"), "{refused}");
        assert_eq!(read(&install.join("Madrasa.exe")), "exe 0.6.3", "untouched");

        // Cut before the mark was written.
        write(&copy, "exe 0.6.2, all of it");
        std::fs::remove_file(kept.join(MARK)).unwrap();
        let refused = put_back(&kept, &program).unwrap_err().to_string();
        assert!(refused.contains("not complete"), "{refused}");
        assert_eq!(read(&install.join("Madrasa.exe")), "exe 0.6.3", "untouched");

        // A mark that points outside the program's folder is not followed.
        let mark = Mark {
            version: "0.6.2".into(),
            kind: "folder".into(),
            files: vec![KeptFile {
                path: "../../elsewhere.exe".into(),
                size: 0,
            }],
        };
        std::fs::write(kept.join(MARK), serde_json::to_vec(&mark).unwrap()).unwrap();
        let refused = put_back(&kept, &program).unwrap_err().to_string();
        assert!(refused.contains("outside its folder"), "{refused}");

        // The wrong kind for this install.
        let image = dir.join("Madrasa.AppImage");
        write(&image, "0.6.3");
        let folder_kept = keep(&program, "0.6.2", &updates).unwrap();
        assert!(put_back(&folder_kept, &Program::File(image.clone())).is_err());
        assert_eq!(read(&image), "0.6.3");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The real difficulty: the program being replaced is the one that is running. A system
    /// program stands in for Madrasa here; it is started from the "installed" place, and the
    /// kept one is put back while it runs.
    #[test]
    fn the_program_is_put_back_while_it_is_running() {
        let dir = temp("running");
        let updates = dir.join("updates");
        #[cfg(unix)]
        let (stand_in, name, args) = (PathBuf::from("/bin/sleep"), "madrasa", vec!["30"]);
        #[cfg(windows)]
        let (stand_in, name, args) = (
            PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
                .join("System32")
                .join("ping.exe"),
            "Madrasa.exe",
            vec!["-n", "30", "127.0.0.1"],
        );
        if !stand_in.exists() {
            eprintln!("skipped: no {} on this machine", stand_in.display());
            return;
        }
        let install = dir.join("Madrasa");
        let exe = install.join(name);
        std::fs::create_dir_all(&install).unwrap();

        // "0.6.2" is kept: a marker file stands for its bytes.
        write(&exe, "the program of 0.6.2");
        for program in [Program::Folder(install.clone()), Program::File(exe.clone())] {
            let kept = keep(&program, "0.6.2", &updates).unwrap();

            // "0.6.3" is installed and running from the installed place.
            std::fs::remove_file(&exe).ok();
            std::fs::copy(&stand_in, &exe).unwrap();
            let mut running = std::process::Command::new(&exe)
                .args(&args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("the stand-in starts from the installed place");
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert!(running.try_wait().unwrap().is_none(), "it is running");

            let version = put_back(&kept, &program).expect("put back under a running program");
            assert_eq!(version, "0.6.2");
            assert_eq!(read(&exe), "the program of 0.6.2");
            assert!(
                running.try_wait().unwrap().is_none(),
                "what was running was not cut off"
            );
            running.kill().ok();
            running.wait().ok();
            sweep(&program);
            assert_eq!(
                files_under(&install).unwrap(),
                [PathBuf::from(name)],
                "nothing is left beside the program once it has stopped"
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
