//! One copy of MultiRoblox at a time. A second one asks the first to show its window.

use super::ffi::{last_error, new_mutex, own, wide};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr::null;
use std::thread;
use tracing::warn;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

const TOOL_MUTEX: &str = "MultiRoblox.SingleInstance";
const SHOW_EVENT: &str = "MultiRoblox.ShowWindow";

/// Whether this copy may run, or another one already does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    Ours,
    Running,
}

/// Holds the claim until the process ends.
pub fn claim_tool_instance() -> Claim {
    let (claim, mutex) = claim(TOOL_MUTEX);
    std::mem::forget(mutex);
    claim
}

fn claim(name: &str) -> (Claim, Option<OwnedHandle>) {
    match new_mutex(name) {
        Ok(Some(mutex)) => (Claim::Ours, Some(mutex)),
        // Denied means that the other copy runs as administrator.
        Ok(None) | Err(ERROR_ACCESS_DENIED) => (Claim::Running, None),
        Err(_) => (Claim::Ours, None),
    }
}

/// Asks the running copy for its window. Fails when that copy runs as administrator.
pub fn signal_existing_instance() -> bool {
    // Windows only lets the program in front hand the focus on, and right now that is us.
    // SAFETY: a plain call without pointers.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    signal(SHOW_EVENT)
}

fn signal(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and outlives the call, and the handle is new.
    let event = unsafe { own(OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr())) };
    // SAFETY: the handle is open and allows this.
    event.is_ok_and(|event| unsafe { SetEvent(event.as_raw_handle()) } != 0)
}

/// Calls `on_show` on a thread of its own whenever another copy asks for the window.
pub fn spawn_show_listener(on_show: impl Fn() + Send + 'static) {
    listen(SHOW_EVENT, on_show);
}

fn listen(name: &str, on_show: impl Fn() + Send + 'static) {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and outlives the call, and the handle is new.
    let event = match unsafe { own(CreateEventW(null(), 0, 0, name.as_ptr())) } {
        Ok(event) => event,
        Err(code) => {
            warn!("Opening MultiRoblox twice won't show this window (error {code})");
            return;
        }
    };
    let wait = move || {
        // SAFETY: the thread owns the handle, so it stays open.
        while unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
            on_show();
        }
        warn!(
            "Stopped listening for other copies of MultiRoblox (error {})",
            last_error()
        );
    };
    if let Err(error) = thread::Builder::new()
        .name("show-window".into())
        .spawn(wait)
    {
        warn!("Opening MultiRoblox twice won't show this window: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn the_second_copy_sees_the_first() {
        let name = format!("MultiRoblox-test-claim{}", std::process::id());
        let (first, held) = claim(&name);
        assert_eq!(first, Claim::Ours);
        assert_eq!(claim(&name).0, Claim::Running);
        drop(held);
        assert_eq!(claim(&name).0, Claim::Ours);
    }

    #[test]
    fn a_second_copy_reaches_the_first_one() {
        let name = format!("MultiRoblox-test-show{}", std::process::id());
        assert!(!signal(&name), "nobody listens yet");
        let (asked, asks) = mpsc::channel();
        listen(&name, move || asked.send(()).unwrap());
        for _ in 0..2 {
            assert!(signal(&name));
            asks.recv_timeout(Duration::from_secs(10)).unwrap();
        }
    }
}
