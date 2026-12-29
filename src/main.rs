#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Goes away once the interface uses every part.
#![allow(dead_code)]
//! Holds Roblox's single-instance lock so every launch opens its own window, and manages those
//! windows.

mod app;
mod backend;
mod cli;
mod components;
mod config;
mod diagnostics;
mod engine;
mod error;
mod instance;
mod log_view;
mod logging;
#[cfg(any(test, debug_assertions, not(windows)))]
mod mock_backend;
mod motion;
mod platform;
mod queue;
mod redact;
mod rows;
#[cfg(any(test, debug_assertions))]
mod scenes;
mod state;
mod theme;
mod toasts;
mod tray;
mod util;
mod views;
mod worker;

use crate::app::NAME;
use crate::cli::Start;
use crate::engine::Engine;
use crate::logging::LogRing;
use crate::platform::Claim;
use crate::queue::CancelFlag;
use crate::state::{Modal, Page, Ui};
use crate::tray::TrayCommand;
use rune::{App, AppHandle, QuitReason};
use std::panic;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;
use tracing::{info, warn};

/// For saving settings and handing the lock back. Windows cleans up after anything slower.
const QUIT_PATIENCE: Duration = Duration::from_secs(3);

fn main() -> ExitCode {
    #[cfg(debug_assertions)]
    if rune::is_headless() {
        scenes::render();
        return ExitCode::SUCCESS;
    }
    let log = LogRing::default();
    // Only a second subscriber would be refused.
    let _ = tracing::subscriber::set_global_default(log.clone());
    explain_crashes();
    let args = std::env::args_os().skip(1);
    match cli::parse(args.map(|arg| arg.to_string_lossy().into_owned())) {
        Start::Help => {
            platform::show_message(NAME, cli::HELP);
            ExitCode::SUCCESS
        }
        Start::Doctor => doctor(log),
        Start::App { hidden, page } => run(hidden, page, log),
    }
}

/// A crash ends the app at once and takes the log with it, so this leaves a note behind.
fn explain_crashes() {
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |crash| {
        usual(crash);
        let note = format!("{NAME} {}\n{crash}\n", env!("CARGO_PKG_VERSION"));
        let note = redact::line(&note);
        let path = config::folder().join("crash.txt");
        let text = match config::write_whole(&path, &note) {
            Ok(()) => format!(
                "MultiRoblox crashed. The details are saved as\n{}",
                path.display()
            ),
            Err(_) => format!("MultiRoblox crashed.\n\n{note}"),
        };
        // From another thread, because a message box here would run the crashed window's code.
        let message = thread::Builder::new().spawn(move || platform::show_message(NAME, &text));
        if let Ok(message) = message {
            let _ = message.join();
        }
    }));
}

fn run(hidden: bool, page: Page, log: LogRing) -> ExitCode {
    if platform::claim_tool_instance() == Claim::Running {
        if !platform::signal_existing_instance() {
            platform::show_message(
                NAME,
                "MultiRoblox is already running, probably as administrator. Click its icon next to the clock to open it.",
            );
        }
        return ExitCode::SUCCESS;
    }
    rune::set_app_id("io.github.zewj.multiroblox");
    #[cfg(windows)]
    rune::set_app_icon_resource(1);

    let app = App::new(app::spec()).args([]);
    let window = app.handle();
    let settings = config::file();
    let loaded = config::load(&settings);
    let config = loaded.config.clone();
    let hidden = hidden || config.behaviour.start_minimized;
    let wake = window.clone();
    let worker = worker::start(
        move || backend(Some(settings)),
        loaded,
        log,
        move || wake.wake(),
    );
    let (link, finished) = match worker {
        Ok(worker) => worker,
        Err(error) => {
            platform::show_message(NAME, &format!("MultiRoblox couldn't start: {error}"));
            return ExitCode::FAILURE;
        }
    };

    let mut ui = Ui::new(link, config);
    ui.page = page;
    ui.worker = Some(finished);
    let on_tray = window.clone();
    match tray::install(move |command| obey(&on_tray, command)) {
        Ok(tray) => ui.tray = Some(tray),
        Err(why) => {
            warn!("Windows didn't show the tray icon, so closing the window quits: {why}");
            ui.tray_error = Some(why);
        }
    }
    // Without the icon, nothing on screen would say that it runs.
    let hidden = hidden && ui.tray.is_some();
    let on_show = window.clone();
    platform::spawn_show_listener(move || on_show.open());

    let app = lifecycle(app.with_state(ui)).on_window(move |native| {
        let native = native.clone();
        window.update_if(move |ui, _| {
            ui.attach(native);
            false
        });
    });
    // On Windows this ends the process, so nothing may be left to do after it.
    if hidden { app.windowless() } else { app }.run();
    ExitCode::SUCCESS
}

/// What closing the window and quitting do.
fn lifecycle(app: App<Ui>) -> App<Ui> {
    app.centered()
        .keep_running()
        .release_gpu_when_closed()
        .on_close(|ui, tx| {
            if rune::quitting() {
                return;
            }
            if ui.stays_in_tray() {
                info!("The window is closed. MultiRoblox keeps running next to the clock.");
            } else {
                tx.quit();
            }
        })
        .on_quit(|ui, _| {
            // Windows may end the process as soon as this returns.
            if rune::quit_reason() == Some(QuitReason::SessionEnd)
                && let Some(worker) = ui.shut_down()
            {
                worker.wait(QUIT_PATIENCE);
            }
        })
        .on_quit_cleanup(QUIT_PATIENCE, |ui, done, _| {
            let worker = ui.shut_down();
            // If no thread can start, dropping `done` lets the app end at once.
            let _ = thread::Builder::new().spawn(move || {
                if let Some(worker) = worker {
                    worker.wait(QUIT_PATIENCE);
                }
                done.finish();
            });
        })
}

/// Runs on the tray's thread.
fn obey(window: &AppHandle<Ui>, command: TrayCommand) {
    match command {
        TrayCommand::Open => window.open(),
        TrayCommand::Launch => window.update(|ui, tx| ui.launch_one(tx)),
        TrayCommand::KillAll => {
            window.update(|ui, _| ui.modal = Some(Modal::KillAll));
            window.open();
        }
        TrayCommand::Quit => window.update(|_, tx| tx.quit()),
    }
}

/// Saves a report without opening the window, for when the window is the problem.
fn doctor(log: LogRing) -> ExitCode {
    if platform::claim_tool_instance() == Claim::Running {
        warn!("Another copy of MultiRoblox is running, and it owns the lock");
    }
    let mut loaded = config::load(&config::file());
    // Otherwise the startup entry would move to this copy. The report shows what is really set.
    loaded.config.behaviour.start_with_windows = false;
    let report = Engine::new(backend(None), loaded, log, CancelFlag::default()).survey();

    let path = config::folder().join("doctor-report.txt");
    let place = path.display().to_string();
    if let Err(error) = config::write_whole(&path, &report) {
        let text = format!("The report couldn't be saved as\n{place}\n\n{error}");
        platform::show_message(NAME, &text);
        return ExitCode::FAILURE;
    }
    if platform::open(&place).is_err() {
        platform::show_message(NAME, &format!("The report is saved as\n{place}"));
    }
    ExitCode::SUCCESS
}

#[cfg(windows)]
fn backend(settings: Option<PathBuf>) -> platform::WindowsBackend {
    platform::WindowsBackend::new(settings)
}

/// Roblox only runs on Windows, so elsewhere the app is a preview with simulated clients.
#[cfg(not(windows))]
fn backend(_: Option<PathBuf>) -> mock_backend::MockBackend {
    mock_backend::MockBackend::preview()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::UiCommand;
    use crate::config::Config;
    use crate::worker::{WorkerEnd, channel};
    use rune::{CloseResponse, Env, QuitCleanupStatus, Runtime, Shell};

    fn window(setup: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, WorkerEnd) {
        let (link, end) = channel();
        let mut ui = Ui::new(link, Config::default());
        setup(&mut ui);
        let app = lifecycle(app::spec().with_state(ui));
        let mut rt = app.headless_runtime(app::MIN_SIZE, Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        (rt, end)
    }

    #[test]
    fn closing_the_window_quits_unless_the_tray_keeps_it() {
        for (close_to_tray, tray_error, stays) in [
            (false, None, false),
            (true, None, true),
            (true, Some("no tray".to_owned()), false),
        ] {
            let (mut rt, _end) = window(|ui| {
                ui.config.behaviour.close_to_tray = close_to_tray;
                ui.tray_error = tray_error;
            });
            assert_eq!(rt.request_close(), CloseResponse::Close);
            let quits = rt.take_shell_request() == Some(Shell::Quit);
            assert_eq!(quits, !stays, "to the tray: {close_to_tray}");
        }
    }

    #[test]
    fn quitting_tells_the_worker_and_halts_waiting_launches() {
        for reason in [QuitReason::User, QuitReason::SessionEnd] {
            let (mut rt, end) = window(|ui| ui.config.behaviour.close_to_tray = true);
            rt.request_quit(reason);
            // The cleanup finishes on a thread of its own, but its limit counts frames.
            for _ in 0..100 {
                if rt.window_closed() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
                rt.frame(1.0 / 60.0);
            }
            assert!(rt.window_closed(), "{reason:?}");
            assert_ne!(rt.quit_cleanup_status(), QuitCleanupStatus::Waiting);
            assert!(end.cancel.is_raised());
            let told: Vec<_> = end.commands.try_iter().collect();
            assert_eq!(told, [UiCommand::Shutdown], "{reason:?}");
        }
    }
}
