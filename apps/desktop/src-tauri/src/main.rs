// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // First of all, before any other thread exists: the allocator's memory is bounded
    // (ADR 0012). The school server runs inside this process when the PC is the server.
    let memory = madrasa_runtime::memory::bound();
    madrasa_desktop_lib::run_bounded(memory)
}
