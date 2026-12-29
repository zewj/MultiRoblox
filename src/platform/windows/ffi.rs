//! Small helpers for calling Windows.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::null;
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// NUL-terminated UTF-16, the way Windows takes text.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// The text up to the first NUL.
pub fn from_wide(text: &[u16]) -> String {
    let end = text
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

/// The code of the call that just failed. Any other call to Windows may overwrite it.
pub fn last_error() -> u32 {
    // SAFETY: it only reads a value of this thread.
    unsafe { GetLastError() }
}

/// Owns the handle a call returned, or gives that call's error.
///
/// # Safety
/// The handle must be new, so nobody else closes it.
pub unsafe fn own(handle: HANDLE) -> Result<OwnedHandle, u32> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    // SAFETY: it is valid, and the caller says it is new.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// A named mutex that belongs to this thread, or `None` when the name is taken.
pub fn new_mutex(name: &str) -> Result<Option<OwnedHandle>, u32> {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and outlives the call.
    let handle = unsafe { CreateMutexW(null(), 1, name.as_ptr()) };
    let code = last_error();
    // SAFETY: Windows gives every caller a handle of its own.
    let mutex = unsafe { own(handle) }?;
    Ok((code != ERROR_ALREADY_EXISTS).then_some(mutex))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_survives_the_trip_and_stops_at_the_end() {
        let name = wide("Röblox #1 🎮");
        assert_eq!(name.last(), Some(&0));
        assert_eq!(from_wide(&name), "Röblox #1 🎮");
        assert_eq!(from_wide(&[82, 0, 98]), "R");
        assert_eq!(from_wide(&[82, 98]), "Rb");
        assert_eq!(from_wide(&[]), "");
    }
}
