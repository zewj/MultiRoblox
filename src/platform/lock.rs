//! The objects Roblox uses to allow one client at a time. While we own them, every launch opens
//! its own window.

use super::ffi::{new_mutex, own, wide};
use crate::error::{Action, BackendError};
use std::marker::PhantomData;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr::null;
use tracing::warn;
use windows_sys::Win32::System::Threading::{CreateEventW, ReleaseMutex};

const MUTEX: &str = "ROBLOX_singletonMutex";
const EVENT: &str = "ROBLOX_singletonEvent";

#[derive(Debug)]
pub struct LockGuard {
    mutex: OwnedHandle,
    _event: Option<OwnedHandle>,
    /// Only the thread that made the mutex can release it, so the guard can't be sent away.
    _here: PhantomData<*const ()>,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        // SAFETY: the handle is open, and this thread owns the mutex.
        unsafe { ReleaseMutex(self.mutex.as_raw_handle()) };
    }
}

pub fn acquire() -> Result<LockGuard, BackendError> {
    acquire_named(MUTEX, EVENT)
}

fn acquire_named(mutex: &str, event: &str) -> Result<LockGuard, BackendError> {
    let mutex = new_mutex(mutex)
        .map_err(|code| BackendError::Os {
            action: Action::CreateLock,
            code,
        })?
        .ok_or(BackendError::LockHeldElsewhere)?;
    let name = wide(event);
    // SAFETY: the name is NUL-terminated and outlives the call, and the handle is new.
    let created = unsafe { own(CreateEventW(null(), 1, 0, name.as_ptr())) };
    if let Err(code) = created {
        warn!(
            "Couldn't create {event} next to the lock (error {code}), so a new client may close an older one"
        );
    }
    Ok(LockGuard {
        mutex,
        _event: created.ok(),
        _here: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW};

    fn event_exists(name: &str) -> bool {
        let name = wide(name);
        // SAFETY: the name is NUL-terminated and outlives the call, and the handle is new.
        unsafe { own(OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr())) }.is_ok()
    }

    #[test]
    fn the_lock_has_one_owner_until_it_is_released() {
        // Names of our own, so a real Roblox never notices.
        let id = std::process::id();
        let (mutex, event) = (
            format!("MultiRoblox-test-m{id}"),
            format!("MultiRoblox-test-e{id}"),
        );

        let guard = acquire_named(&mutex, &event).expect("the name is free");
        assert!(event_exists(&event));
        assert_eq!(
            acquire_named(&mutex, &event).err(),
            Some(BackendError::LockHeldElsewhere)
        );
        assert!(event_exists(&event), "a refused attempt leaves ours alone");

        drop(guard);
        assert!(!event_exists(&event));
        assert!(acquire_named(&mutex, &event).is_ok());
    }

    #[test]
    fn a_taken_event_name_only_costs_the_event() {
        let id = std::process::id();
        let name = format!("MultiRoblox-test-taken{id}");
        // A mutex under that name makes creating an event fail.
        let _taken = new_mutex(&name).unwrap();
        let guard = acquire_named(&format!("MultiRoblox-test-free{id}"), &name);
        assert!(guard.is_ok_and(|guard| guard._event.is_none()));
    }

    #[test]
    fn other_failures_keep_their_code() {
        let error = acquire_named(r"Local\bad\name", "unused").err();
        assert!(
            matches!(
                error,
                Some(BackendError::Os {
                    action: Action::CreateLock,
                    ..
                })
            ),
            "{error:?}"
        );
    }
}
