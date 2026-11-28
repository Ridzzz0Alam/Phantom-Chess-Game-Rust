//! Graphical chess front-end (Slint). Run with `cargo run -p chess-gui`.

// No console window behind the GUI in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_worker;
mod bridge;
mod controller;
mod save;

fn main() -> Result<(), slint::PlatformError> {
    bridge::run()
}
