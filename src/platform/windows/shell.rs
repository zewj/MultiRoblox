//! Things Windows itself does for us: opening folders and links, and plain message boxes.

use super::ffi::{last_error, wide};
use crate::error::{Action, BackendError};
use std::ffi::OsStr;
use std::ptr::null_mut;
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONINFORMATION, MB_OK, MessageBoxW, SW_SHOWNORMAL,
};

/// Opens a folder, a file or a link with the program registered for it.
pub fn open(target: impl AsRef<OsStr>, action: Action) -> Result<(), BackendError> {
    let (verb, target) = (wide("open"), wide(target));
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // The worker thread has no message loop, and errors are ours to show.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: target.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the texts are NUL-terminated and outlive the call, and `request` says how large it is.
    if unsafe { ShellExecuteExW(&mut request) } != 0 {
        return Ok(());
    }
    Err(BackendError::Os {
        action,
        code: last_error(),
    })
}

/// For the time before there is a window. Returns when it is closed.
pub fn show_message(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both texts are NUL-terminated and outlive the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ERROR_FILE_NOT_FOUND;

    #[test]
    fn a_missing_target_fails_quietly_with_its_code() {
        let missing = std::env::temp_dir().join("multiroblox-no-such-file.txt");
        assert_eq!(
            open(&missing, Action::OpenFolder),
            Err(BackendError::Os {
                action: Action::OpenFolder,
                code: ERROR_FILE_NOT_FOUND,
            })
        );
    }
}
