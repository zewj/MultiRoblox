//! The entry that starts MultiRoblox with Windows, and the programs that open Roblox links.

use super::ffi::{from_wide, wide};
use crate::error::{Action, BackendError};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_NOEXPAND, RRF_RT_ANY, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegGetValueW, RegSetValueExW,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "MultiRoblox";

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: we opened it, and nobody else closes it.
        unsafe { RegCloseKey(self.0) };
    }
}

pub fn autostart() -> bool {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    // SAFETY: both names are NUL-terminated, and the null pointers mean that we want no data.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    code == ERROR_SUCCESS
}

pub fn set_autostart(on: bool) -> Result<(), BackendError> {
    let action = Action::ChangeAutostart;
    let checked = |code| match code {
        ERROR_SUCCESS => Ok(()),
        code => Err(BackendError::Os { action, code }),
    };
    let name = wide(RUN_KEY);
    let mut key = null_mut();
    // SAFETY: the name is NUL-terminated, and `key` outlives the call.
    checked(unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        )
    })?;
    let key = Key(key);
    let value = wide(RUN_VALUE);
    if !on {
        // SAFETY: the key is open, and the name is NUL-terminated.
        return match unsafe { RegDeleteValueW(key.0, value.as_ptr()) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            code => checked(code),
        };
    }
    let exe = std::env::current_exe().map_err(|error| BackendError::file(action, &error))?;
    let mut command: Vec<u16> = vec![u16::from(b'"')];
    command.extend(exe.as_os_str().encode_wide());
    command.extend("\" --minimized\0".encode_utf16());
    let bytes = size_of_val(command.as_slice()) as u32;
    // SAFETY: the key is open, and `bytes` is the size of the command.
    checked(unsafe {
        RegSetValueExW(
            key.0,
            value.as_ptr(),
            0,
            REG_SZ,
            command.as_ptr().cast(),
            bytes,
        )
    })
}

/// The command that opens links such as `roblox://` or `roblox-player:`.
pub fn protocol_handler(scheme: &str) -> Option<String> {
    let key = format!(r"{scheme}\shell\open\command");
    text(HKEY_CLASSES_ROOT, &key, None)
}

/// A text value, or the unnamed one of the key.
fn text(root: HKEY, key: &str, value: Option<&str>) -> Option<String> {
    let key = wide(key);
    let value = value.map(wide);
    let value = value.as_ref().map_or(null(), |name| name.as_ptr());
    let kinds = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut bytes = 0;
    // SAFETY: the names are NUL-terminated, and without a buffer only the size is read.
    let code = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value,
            kinds,
            null_mut(),
            null_mut(),
            &mut bytes,
        )
    };
    if code != ERROR_SUCCESS {
        return None;
    }
    let mut text = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: as above, and the buffer has at least `bytes` bytes.
    let code = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            value,
            kinds,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (code == ERROR_SUCCESS).then(|| from_wide(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

    const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

    #[test]
    fn text_values_are_read_whole() {
        let name = text(HKEY_LOCAL_MACHINE, WINDOWS, Some("ProductName")).unwrap();
        assert!(name.starts_with("Windows"), "{name}");
        let root = text(HKEY_LOCAL_MACHINE, WINDOWS, Some("SystemRoot")).unwrap();
        assert!(!root.contains('\0'));
    }

    #[test]
    fn missing_or_other_values_are_none() {
        assert_eq!(
            text(HKEY_LOCAL_MACHINE, WINDOWS, Some("No such value")),
            None
        );
        // A number, not text.
        let version = Some("CurrentMajorVersionNumber");
        assert_eq!(text(HKEY_LOCAL_MACHINE, WINDOWS, version), None);
        assert_eq!(protocol_handler("multiroblox-no-such-scheme"), None);
    }

    #[test]
    fn a_registered_command_is_found() {
        // Windows starts programs through this entry, so it exists everywhere.
        let command = protocol_handler("exefile").unwrap();
        assert!(command.contains("%1"), "{command}");
    }

    #[test]
    fn looking_at_the_startup_entry_changes_nothing() {
        assert_eq!(autostart(), autostart());
    }
}
