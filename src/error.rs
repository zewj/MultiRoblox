//! Typed backend failures, and what the interface shows for each of them.

use crate::instance::InstanceId;
use std::fmt;
use std::io;

/// What was being attempted when something failed. Reads as "Couldn't {action}".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CreateLock,
    ListProcesses,
    StartClient,
    OpenLink,
    CloseClient,
    TileWindows,
    ChangePriority,
    ChangeAutostart,
    OpenFolder,
    SaveSettings,
    WriteBundle,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Action::CreateLock => "create the Roblox lock",
            Action::ListProcesses => "list running processes",
            Action::StartClient => "start Roblox",
            Action::OpenLink => "open the Roblox link",
            Action::CloseClient => "close that client",
            Action::TileWindows => "tile the windows",
            Action::ChangePriority => "change a client's priority",
            Action::ChangeAutostart => "change the Windows startup entry",
            Action::OpenFolder => "open the folder",
            Action::SaveSettings => "save your settings",
            Action::WriteBundle => "write the diagnostic bundle",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("Couldn't {action}")]
    Os { action: Action, code: u32 },
    #[error("Couldn't {action}")]
    File {
        action: Action,
        kind: io::ErrorKind,
        code: Option<i32>,
    },
    #[error("A running Roblox client owns the lock")]
    LockHeldByRoblox,
    #[error("Another program owns the Roblox lock")]
    LockHeldElsewhere,
    #[error("That client has already closed")]
    ProcessGone,
    #[error("That window is no longer open")]
    WindowGone,
    #[error("Windows kept that window in the background")]
    FocusRefused,
    #[error("The Roblox player wasn't found at that path")]
    ClientMissing,
    #[error("The player chosen in its profile wasn't found")]
    ProfilePlayerMissing,
    #[error("Roblox closed before its window opened")]
    ClosedEarly { code: Option<u32> },
    #[error("No Roblox window opened within {seconds} seconds")]
    NoWindow { seconds: u64 },
    #[error("That client is still running")]
    StillRunning,
    #[error("{count} windows are too many to tile on this monitor")]
    TooManyWindows { count: usize },
}

pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_NO_ASSOCIATION: u32 = 1155;

impl BackendError {
    pub fn file(action: Action, error: &io::Error) -> Self {
        BackendError::File {
            action,
            kind: error.kind(),
            code: error.raw_os_error(),
        }
    }

    fn cause(&self) -> &'static str {
        match self {
            BackendError::Os { action, code } => match (*code, action) {
                (ERROR_ACCESS_DENIED, Action::CreateLock) => {
                    "A program running as administrator owns the lock. Close it, and MultiRoblox takes the lock by itself."
                }
                (
                    ERROR_ACCESS_DENIED,
                    Action::CloseClient | Action::TileWindows | Action::ChangePriority,
                ) => {
                    "Windows denied access. The client was probably started as administrator, so MultiRoblox needs to run as administrator too."
                }
                (ERROR_ACCESS_DENIED, _) => {
                    "Windows denied access. A security program or a rule on this PC is probably blocking it."
                }
                (ERROR_FILE_NOT_FOUND | ERROR_NO_ASSOCIATION, Action::OpenLink) => {
                    "Windows has no program registered for it. Reinstalling Roblox usually fixes this."
                }
                _ => "Windows reported an error. The code says which one.",
            },
            BackendError::File { kind, .. } => match kind {
                io::ErrorKind::PermissionDenied => {
                    "Windows denied access to that file or folder. It may be read-only or open in another program."
                }
                io::ErrorKind::NotFound => "The file or folder doesn't exist anymore.",
                io::ErrorKind::StorageFull => "The drive is full.",
                _ => "The drive or folder didn't accept the request. The code says why.",
            },
            BackendError::LockHeldByRoblox => {
                "Roblox was open while MultiRoblox didn't have the lock, and another launch would close it. Close every Roblox window, and MultiRoblox takes the lock by itself."
            }
            BackendError::LockHeldElsewhere => {
                "This is probably a second multi-instance tool. Close it and MultiRoblox takes the lock by itself."
            }
            BackendError::ProcessGone => {
                "It closed between the last scan and this action. Refresh to update the list."
            }
            BackendError::WindowGone => {
                "Roblox closed or replaced that window. Refresh to find the new one."
            }
            BackendError::FocusRefused => {
                "Windows blocks focus changes while another program has the keyboard. Click the window in the taskbar instead."
            }
            BackendError::ClientMissing => {
                "Roblox updates move the player to a new folder, so a fixed path stops working. Choose it again, or press \"Find automatically\" in Settings."
            }
            BackendError::ProfilePlayerMissing => {
                "Roblox updates move the player to a new folder, so a fixed path stops working. Edit the profile and choose the player again, or go back to the one from Settings."
            }
            BackendError::ClosedEarly { .. } => {
                "Roblox was updating, crashed on start, or handed over to a client that was already open."
            }
            BackendError::NoWindow { .. } => {
                "Roblox may still be updating, or the link opened in a client that was already running."
            }
            BackendError::StillRunning => {
                "Windows accepted the request, but the process hasn't ended. Try again in a moment."
            }
            BackendError::TooManyWindows { .. } => {
                "Each window would be smaller than 200 by 150 pixels. Close some clients or use the cascade layout."
            }
        }
    }

    /// The raw code people can search for or paste into a bug report.
    pub fn code(&self) -> String {
        match self {
            BackendError::Os { code, .. } => win32_code(*code),
            BackendError::File {
                code: Some(code), ..
            } => win32_code(code.unsigned_abs()),
            BackendError::File { kind, .. } => format!("{kind:?}"),
            BackendError::LockHeldByRoblox | BackendError::LockHeldElsewhere => {
                "ERROR_ALREADY_EXISTS (183)".into()
            }
            BackendError::ProcessGone => "PROCESS_GONE".into(),
            BackendError::WindowGone => "ERROR_INVALID_WINDOW_HANDLE (1400)".into(),
            BackendError::FocusRefused => "FOCUS_REFUSED".into(),
            BackendError::ClientMissing | BackendError::ProfilePlayerMissing => {
                "CLIENT_MISSING".into()
            }
            BackendError::ClosedEarly { code: Some(code) } => {
                format!("CLOSED_EARLY exit {}", exit_code(*code))
            }
            BackendError::ClosedEarly { code: None } => "CLOSED_EARLY".into(),
            BackendError::NoWindow { seconds } => format!("NO_WINDOW after {seconds}s"),
            BackendError::StillRunning => "STILL_RUNNING".into(),
            BackendError::TooManyWindows { count } => format!("TOO_MANY_WINDOWS {count}"),
        }
    }

    pub fn info(&self, recovery: Option<Recovery>) -> ErrorInfo {
        ErrorInfo {
            summary: self.to_string(),
            cause: self.cause().to_owned(),
            code: self.code(),
            recovery,
        }
    }
}

fn win32_code(code: u32) -> String {
    let name = match code {
        2 => "ERROR_FILE_NOT_FOUND",
        3 => "ERROR_PATH_NOT_FOUND",
        5 => "ERROR_ACCESS_DENIED",
        6 => "ERROR_INVALID_HANDLE",
        32 => "ERROR_SHARING_VIOLATION",
        87 => "ERROR_INVALID_PARAMETER",
        112 => "ERROR_DISK_FULL",
        183 => "ERROR_ALREADY_EXISTS",
        740 => "ERROR_ELEVATION_REQUIRED",
        1155 => "ERROR_NO_ASSOCIATION",
        1400 => "ERROR_INVALID_WINDOW_HANDLE",
        _ => return format!("Win32 error {code}"),
    };
    format!("{name} ({code})")
}

/// Crashes exit with an NTSTATUS, which is only recognizable in hex.
pub fn exit_code(code: u32) -> String {
    if code > 0xFFFF {
        format!("0x{code:08X}")
    } else {
        code.to_string()
    }
}

/// The step that may get someone past an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    Relaunch(InstanceId),
    Stop(InstanceId),
    TakeLock,
    SaveSettings,
    Refresh,
    OpenLogs,
    ChoosePlayer,
    OpenProfiles,
    ExportAgain,
}

/// Everything the interface shows about one failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorInfo {
    pub summary: String,
    pub cause: String,
    pub code: String,
    pub recovery: Option<Recovery>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_a_summary_cause_and_code() {
        let errors = [
            BackendError::Os {
                action: Action::CloseClient,
                code: 5,
            },
            BackendError::File {
                action: Action::SaveSettings,
                kind: io::ErrorKind::PermissionDenied,
                code: None,
            },
            BackendError::LockHeldByRoblox,
            BackendError::LockHeldElsewhere,
            BackendError::ProcessGone,
            BackendError::WindowGone,
            BackendError::FocusRefused,
            BackendError::ClientMissing,
            BackendError::ProfilePlayerMissing,
            BackendError::ClosedEarly { code: None },
            BackendError::NoWindow { seconds: 60 },
            BackendError::StillRunning,
            BackendError::TooManyWindows { count: 40 },
        ];
        for error in errors {
            let info = error.info(None);
            assert!(!info.summary.is_empty() && !info.summary.contains("Win32"));
            assert!(info.cause.ends_with('.'), "{}", info.cause);
            // A message shows four lines of it.
            assert!(info.cause.len() <= 165, "{}", info.cause);
            assert!(!info.code.is_empty());
        }
    }

    #[test]
    fn codes_keep_the_raw_number() {
        let denied = BackendError::Os {
            action: Action::CloseClient,
            code: 5,
        };
        assert_eq!(denied.code(), "ERROR_ACCESS_DENIED (5)");
        assert_eq!(denied.to_string(), "Couldn't close that client");
        let odd = BackendError::Os {
            action: Action::StartClient,
            code: 1234,
        };
        assert_eq!(odd.code(), "Win32 error 1234");
        assert_eq!(exit_code(1), "1");
        assert_eq!(exit_code(0xC000_0005), "0xC0000005");
    }

    #[test]
    fn only_actions_on_a_client_blame_the_client() {
        let blames = |action| {
            let code = ERROR_ACCESS_DENIED;
            let cause = BackendError::Os { action, code }.info(None).cause;
            cause.contains("The client was probably started as administrator")
        };
        for action in [
            Action::CloseClient,
            Action::TileWindows,
            Action::ChangePriority,
        ] {
            assert!(blames(action), "{action:?}");
        }
        for action in [
            Action::StartClient,
            Action::OpenLink,
            Action::OpenFolder,
            Action::ChangeAutostart,
            Action::ListProcesses,
        ] {
            assert!(!blames(action), "{action:?}");
        }
    }
}
