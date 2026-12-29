#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Goes away once the interface uses every part.
#![allow(dead_code)]
//! Holds Roblox's single-instance lock so every launch opens its own window, and manages those
//! windows.

mod app;
mod backend;
mod components;
mod config;
mod diagnostics;
mod engine;
mod error;
mod instance;
mod log_view;
mod logging;
mod mock_backend;
mod motion;
mod queue;
mod redact;
mod rows;
mod scenes;
mod state;
mod theme;
mod toasts;
mod util;
mod views;
mod worker;

fn main() {
    let spec = rune::AppSpec {
        scenes: scenes::SCENES,
        ..app::spec(scenes::blank)
    };
    rune::App::new(spec).run();
}
