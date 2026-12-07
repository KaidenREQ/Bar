//! Dynamic Island for Windows 11 — entry point.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod winreg_key;

#[cfg(windows)]
fn main() {
    // `dynamic-island.exe --notify "text"` pops a notification on the running island.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--notify") {
        let text = args[i + 1..].join(" ");
        if let Err(e) = app::send_notify(&text) {
            island_core::config::log_line(&format!("--notify failed (is the island running?): {e}"));
        }
        return;
    }
    if let Err(e) = app::run() {
        island_core::config::log_line(&format!("fatal: {e}"));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Dynamic Island only runs on Windows 11.");
}
