use std::path::PathBuf;

fn main() {
    let mut attributes = tauri_build::Attributes::new();

    // On Windows a program that uses Tauri must declare that it wants version 6 of the
    // common controls (windows-app-manifest.xml, the same text tauri-build uses). By
    // itself tauri-build gives that manifest to the app's binary only. The test programs
    // of this crate start a (mock) Tauri app since the in-app updates (ADR 0015), and
    // without the manifest Windows does not load them at all: every test "fails" with
    // STATUS_ENTRYPOINT_NOT_FOUND before it runs. So the manifest is handed to the linker
    // here, for every program of this crate, the app included, and tauri-build is told not
    // to add its own copy (two manifests do not link). This is what Tauri does for its own
    // tests (`embed_manifest_for_tests` in tauri's build.rs). CI checks that the built
    // Madrasa.exe still carries the manifest.
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if windows && msvc {
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"))
            .join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }

    if let Err(error) = tauri_build::try_build(attributes) {
        println!("{error:#}");
        std::process::exit(1);
    }
}
