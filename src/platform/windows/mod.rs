//! Windows: the backend the worker drives, and what `main` needs before the window opens.

mod ffi;
mod instance;
mod launch;
mod lock;
mod processes;
mod registry;
mod shell;
mod window;

pub use instance::{claim_tool_instance, signal_existing_instance, spawn_show_listener};
pub use shell::show_message;

use crate::backend::{
    Backend, Features, LaunchRequest, Launched, PlayerStatus, Priority, ProcessInfo,
};
use crate::config::{self, Config, TileLayout};
use crate::error::{Action, BackendError};
use lock::LockGuard;
use processes::Processes;
use std::fs;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Opens a folder or a link the way Explorer would.
pub fn open(target: &str) -> Result<(), BackendError> {
    let action = if target.contains("://") {
        Action::OpenLink
    } else {
        Action::OpenFolder
    };
    shell::open(target, action)
}

/// Built and dropped on the worker thread, because the lock belongs to the thread that took it.
pub struct WindowsBackend {
    /// `None` when the settings file must stay as it is.
    settings: Option<PathBuf>,
    lock: Option<LockGuard>,
    processes: Processes,
}

impl WindowsBackend {
    pub fn new(settings: Option<PathBuf>) -> Self {
        WindowsBackend {
            settings,
            lock: None,
            processes: Processes::default(),
        }
    }
}

impl Backend for WindowsBackend {
    fn features(&self) -> Features {
        Features {
            simulated: false,
            tiling: true,
            autostart: true,
        }
    }

    fn is_elevated(&self) -> bool {
        let mut token = null_mut();
        // SAFETY: the process handle needs no closing, and `token` outlives the call.
        let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
        if opened == 0 {
            return false;
        }
        // SAFETY: the handle is new.
        let Ok(token) = (unsafe { ffi::own(token) }) else {
            return false;
        };
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut written = 0;
        // SAFETY: the token is open, and `size` is the size of `elevation`.
        let read = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&raw mut elevation).cast(),
                size,
                &mut written,
            )
        };
        read != 0 && elevation.TokenIsElevated != 0
    }

    fn logical_processors(&self) -> u32 {
        thread::available_parallelism().map_or(1, |count| count.get() as u32)
    }

    fn acquire_lock(&mut self) -> Result<(), BackendError> {
        if self.lock.is_none() {
            self.lock = Some(lock::acquire()?);
        }
        Ok(())
    }

    fn release_lock(&mut self) {
        self.lock = None;
    }

    fn scan(&mut self, _now: Duration) -> Result<Vec<ProcessInfo>, BackendError> {
        self.processes.scan()
    }

    fn exit_code(&mut self, pid: u32) -> Option<u32> {
        self.processes.exit_code(pid)
    }

    fn launch(&mut self, request: LaunchRequest<'_>) -> Result<Launched, BackendError> {
        let child = launch::start(request)?;
        Ok(Launched {
            pid: child.map(|child| self.processes.track(child)),
        })
    }

    fn request_close(&mut self, window: isize) -> Result<(), BackendError> {
        window::request_close(window)
    }

    fn kill(&mut self, pid: u32) -> Result<(), BackendError> {
        self.processes.kill(pid)
    }

    fn focus(&mut self, window: isize) -> Result<(), BackendError> {
        window::focus(window)
    }

    fn set_title(&mut self, window: isize, title: &str) {
        window::set_title(window, title);
    }

    fn tile(&mut self, windows: &[isize], layout: TileLayout) -> Result<usize, BackendError> {
        window::tile(windows, layout)
    }

    fn foreground_pid(&self) -> Option<u32> {
        window::foreground_pid()
    }

    fn set_priority(&mut self, pid: u32, priority: Priority) -> Result<(), BackendError> {
        self.processes.set_priority(pid, priority)
    }

    fn autostart(&self) -> bool {
        registry::autostart()
    }

    fn set_autostart(&mut self, on: bool) -> Result<(), BackendError> {
        registry::set_autostart(on)
    }

    fn player(&self, chosen: Option<&Path>) -> PlayerStatus {
        if let Some(path) = chosen {
            let path = path.to_owned();
            return if path.is_file() {
                PlayerStatus::Chosen(path)
            } else {
                PlayerStatus::ChosenMissing(path)
            };
        }
        match launch::newest_player() {
            Some(path) => PlayerStatus::Found(path),
            None if registry::protocol_handler("roblox").is_some() => PlayerStatus::HandlerOnly,
            None => PlayerStatus::Missing,
        }
    }

    fn protocol_handler(&self, scheme: &str) -> Option<String> {
        registry::protocol_handler(scheme)
    }

    fn save_config(&mut self, config: &Config) -> Result<(), BackendError> {
        let saved = match &self.settings {
            Some(path) => config::save(path, config),
            None => Err(io::ErrorKind::PermissionDenied.into()),
        };
        saved.map_err(|error| BackendError::file(Action::SaveSettings, &error))
    }

    fn write_file(&mut self, path: &Path, text: &str) -> Result<(), BackendError> {
        config::write_whole(path, text)
            .map_err(|error| BackendError::file(Action::WriteBundle, &error))
    }

    fn open_config_folder(&mut self) -> Result<(), BackendError> {
        let folder = config::folder();
        fs::create_dir_all(&folder)
            .map_err(|error| BackendError::file(Action::OpenFolder, &error))?;
        shell::open(&folder, Action::OpenFolder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

    fn backend() -> WindowsBackend {
        WindowsBackend::new(None)
    }

    #[test]
    fn elevation_agrees_with_windows() {
        // SAFETY: it takes nothing and only looks at our own token.
        let admin = unsafe { IsUserAnAdmin() } != 0;
        assert_eq!(backend().is_elevated(), admin);
        assert!(backend().logical_processors() > 0);
    }

    #[test]
    fn a_chosen_player_is_only_checked_and_never_replaced() {
        let ours = std::env::current_exe().unwrap();
        let gone = ours.with_file_name("gone.exe");
        let backend = backend();
        assert_eq!(backend.player(Some(&ours)), PlayerStatus::Chosen(ours));
        assert_eq!(
            backend.player(Some(&gone)),
            PlayerStatus::ChosenMissing(gone)
        );
        assert!(!matches!(
            backend.player(None),
            PlayerStatus::Chosen(_) | PlayerStatus::ChosenMissing(_)
        ));
    }

    #[test]
    fn settings_are_saved_only_where_they_may_be() {
        let folder = std::env::temp_dir().join(format!("multiroblox-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("settings.json");
        let config = Config::default();
        WindowsBackend::new(Some(path.clone()))
            .save_config(&config)
            .unwrap();
        assert_eq!(config::load(&path).config, config);
        backend()
            .write_file(&folder.join("bundle.txt"), "report")
            .unwrap();
        assert_eq!(
            fs::read_to_string(folder.join("bundle.txt")).unwrap(),
            "report"
        );
        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(
            backend().save_config(&config),
            Err(BackendError::File {
                action: Action::SaveSettings,
                kind: io::ErrorKind::PermissionDenied,
                code: None,
            })
        );
    }
}
