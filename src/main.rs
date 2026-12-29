#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Goes away once the interface uses every part.
#![allow(dead_code)]
//! Holds Roblox's single-instance lock so every launch opens its own window, and manages those
//! windows.

mod backend;
mod config;
mod diagnostics;
mod engine;
mod error;
mod instance;
mod logging;
mod mock_backend;
mod queue;
mod redact;
mod util;
mod worker;

fn main() {}
