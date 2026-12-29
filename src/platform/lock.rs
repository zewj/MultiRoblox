//! The objects Roblox uses to allow one client at a time. Every client waits for the mutex and
//! keeps setting the event, and the one that owns the mutex closes itself when it sees that.
//! While we own the mutex, no client does, so every launch opens its own window.

use super::ffi::{new_mutex, own, wide};
use crate::error::{Action, BackendError};
use std::ffi::c_void;
use std::marker::PhantomData;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use tracing::warn;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{
    CreateEventW, MUTEX_MODIFY_STATE, OpenMutexW, ReleaseMutex,
};

const MUTEX: &str = "ROBLOX_singletonMutex";
const EVENT: &str = "ROBLOX_singletonEvent";

/// Asks `NtQueryMutant` for the process and the thread that own a mutex.
const OWNER: i32 = 1;

// windows-sys leaves it out.
#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtQueryMutant(
        mutex: HANDLE,
        class: i32,
        into: *mut c_void,
        size: u32,
        written: *mut u32,
    ) -> i32;
}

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

/// The process that owns the lock, if there is one and Windows tells.
pub fn owner() -> Option<u32> {
    owner_of(MUTEX)
}

fn owner_of(mutex: &str) -> Option<u32> {
    let name = wide(mutex);
    // SAFETY: the name is NUL-terminated and outlives the call, and the handle is new.
    let mutex = unsafe { own(OpenMutexW(MUTEX_MODIFY_STATE, 0, name.as_ptr())) }.ok()?;
    let mut owner = [0_usize; 2];
    // SAFETY: the handle is open, and the buffer is as large as we say.
    let status = unsafe {
        NtQueryMutant(
            mutex.as_raw_handle(),
            OWNER,
            owner.as_mut_ptr().cast(),
            size_of_val(&owner) as u32,
            null_mut(),
        )
    };
    let [process, _thread] = owner;
    (status == 0 && process != 0).then_some(process as u32)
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

        assert_eq!(owner_of(&mutex), None);
        let guard = acquire_named(&mutex, &event).expect("the name is free");
        assert_eq!(owner_of(&mutex), Some(id));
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
