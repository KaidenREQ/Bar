//! Dynamic Island for Windows 11 — entry point.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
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
    if let Err(e) = app::run() {
        island_core::config::log_line(&format!("fatal: {e}"));
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Dynamic Island only runs on Windows 11.");
}
