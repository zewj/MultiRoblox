//! Windows of the clients: finding, closing, focusing and arranging them.

use super::ffi::{last_error, wide};
use crate::config::TileLayout;
use crate::error::{Action, BackendError};
use crate::platform::layout::{self, Rect};
use tracing::warn;
use windows_sys::Win32::Foundation::{ERROR_INVALID_WINDOW_HANDLE, HWND, LPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HWND_TOP, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    PostMessageW, SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG, SW_RESTORE, SW_SHOWNOACTIVATE,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SendMessageTimeoutW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, ShowWindowAsync, WM_CLOSE, WM_NULL,
};
use windows_sys::core::BOOL;

/// How long a client may take to answer before it counts as frozen.
const PATIENCE_MS: u32 = 200;

pub struct Window {
    pub handle: isize,
    pub pid: u32,
    pub title: String,
}

struct Search<'a> {
    pids: &'a [u32],
    found: Vec<Window>,
}

/// The visible windows of these processes that have a title and no owner.
pub fn of(pids: &[u32]) -> Vec<Window> {
    let mut search = Search {
        pids,
        found: Vec::new(),
    };
    // SAFETY: `visit` only runs during the call, while nothing else uses `search`.
    unsafe { EnumWindows(Some(visit), (&raw mut search) as LPARAM) };
    search.found
}

unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `of` passes its own search, which outlives the enumeration.
    let search = unsafe { &mut *(search as *mut Search) };
    let mut pid = 0;
    // SAFETY: all of these calls just fail when the window is gone.
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        // Titles are only read from other processes: for our own, Windows would ask the interface
        // thread and wait, even while that thread waits for this one.
        if !search.pids.contains(&pid)
            || IsWindowVisible(window) == 0
            || !GetWindow(window, GW_OWNER).is_null()
        {
            return 1;
        }
        let mut title = vec![0; GetWindowTextLengthW(window).max(0) as usize + 1];
        let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
        if length > 0 {
            search.found.push(Window {
                handle: window as isize,
                pid,
                title: String::from_utf16_lossy(&title[..length as usize]),
            });
        }
    }
    1
}

/// Asks like the window's own close button would. The client decides what happens.
pub fn request_close(window: isize) -> Result<(), BackendError> {
    let window = existing(window)?;
    // SAFETY: the message carries no pointers.
    if unsafe { PostMessageW(window, WM_CLOSE, 0, 0) } != 0 {
        return Ok(());
    }
    Err(match last_error() {
        ERROR_INVALID_WINDOW_HANDLE => BackendError::WindowGone,
        code => BackendError::Os {
            action: Action::CloseClient,
            code,
        },
    })
}

pub fn focus(window: isize) -> Result<(), BackendError> {
    let window = existing(window)?;
    // SAFETY: both calls just fail when the window is gone.
    unsafe {
        if IsIconic(window) != 0 {
            show(window, SW_RESTORE, answers(window));
        }
        if SetForegroundWindow(window) == 0 {
            return Err(BackendError::FocusRefused);
        }
    }
    Ok(())
}

/// Doesn't wait for a frozen client: Windows changes titles of other processes by itself.
pub fn set_title(window: isize, title: &str) {
    let title = wide(title);
    // SAFETY: the title is NUL-terminated and outlives the call.
    unsafe { SetWindowTextW(window as HWND, title.as_ptr()) };
}

pub fn foreground_pid() -> Option<u32> {
    let mut pid = 0;
    // SAFETY: without a window in front the second call fails and leaves `pid` alone.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    (pid != 0).then_some(pid)
}

/// Arranges the windows on the monitor of the first one, and brings them to the front without
/// taking the keyboard away from anyone.
pub fn tile(windows: &[isize], layout: TileLayout) -> Result<usize, BackendError> {
    let open: Vec<HWND> = windows
        .iter()
        .filter_map(|&window| existing(window).ok())
        .collect();
    let Some(&first) = open.first() else {
        return match windows {
            [] => Ok(0),
            _ => Err(BackendError::WindowGone),
        };
    };
    let count = open.len();
    let places = layout::rects(work_area(first)?, count, layout)
        .ok_or(BackendError::TooManyWindows { count })?;
    let refused: Vec<u32> = open
        .into_iter()
        .zip(places)
        .filter_map(|(window, place)| put(window, place).err())
        .collect();
    let moved = count - refused.len();
    match refused.first() {
        Some(&code) if moved == 0 => Err(BackendError::Os {
            action: Action::TileWindows,
            code,
        }),
        Some(code) => {
            warn!(
                "Windows left {} of {count} windows where they were (error {code})",
                refused.len()
            );
            Ok(moved)
        }
        None => Ok(moved),
    }
}

fn work_area(window: HWND) -> Result<Rect, BackendError> {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `monitor` says how large it is and outlives the call.
    let read = unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
    };
    if read == 0 {
        return Err(BackendError::Os {
            action: Action::TileWindows,
            code: last_error(),
        });
    }
    let area = monitor.rcWork;
    Ok(Rect {
        x: area.left,
        y: area.top,
        w: area.right - area.left,
        h: area.bottom - area.top,
    })
}

/// Each call goes on top of the one before, which is what makes a cascade readable.
fn put(window: HWND, place: Rect) -> Result<(), u32> {
    let answers = answers(window);
    let mut flags = SWP_NOACTIVATE;
    if !answers {
        flags |= SWP_ASYNCWINDOWPOS;
    }
    // SAFETY: all of these calls just fail when the window is gone.
    let moved = unsafe {
        if IsIconic(window) != 0 || IsZoomed(window) != 0 {
            show(window, SW_SHOWNOACTIVATE, answers);
        }
        SetWindowPos(window, HWND_TOP, place.x, place.y, place.w, place.h, flags)
    };
    if moved == 0 {
        return Err(last_error());
    }
    Ok(())
}

fn show(window: HWND, how: SHOW_WINDOW_CMD, answers: bool) {
    // SAFETY: both calls just fail when the window is gone.
    unsafe {
        if answers {
            ShowWindow(window, how);
        } else {
            ShowWindowAsync(window, how);
        }
    }
}

/// Most calls wait for the client to react, and a frozen one never does. Those get the calls that
/// don't wait, and catch up when they recover.
fn answers(window: HWND) -> bool {
    let mut reply = 0;
    // SAFETY: the message carries no pointers, and `reply` outlives the call.
    unsafe {
        SendMessageTimeoutW(
            window,
            WM_NULL,
            0,
            0,
            SMTO_ABORTIFHUNG,
            PATIENCE_MS,
            &mut reply,
        ) != 0
    }
}

fn existing(window: isize) -> Result<HWND, BackendError> {
    let window = window as HWND;
    // SAFETY: it only looks the handle up.
    if unsafe { IsWindow(window) } == 0 {
        return Err(BackendError::WindowGone);
    }
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No window ever has an odd handle.
    const NOTHING: isize = 1;

    #[test]
    fn closed_windows_are_reported_as_gone() {
        for window in [0, NOTHING] {
            assert_eq!(request_close(window), Err(BackendError::WindowGone));
            assert_eq!(focus(window), Err(BackendError::WindowGone));
            assert_eq!(
                tile(&[window], TileLayout::Grid),
                Err(BackendError::WindowGone)
            );
            assert!(!answers(window as HWND));
        }
        assert_eq!(tile(&[], TileLayout::Cascade), Ok(0));
    }

    #[test]
    fn only_the_wanted_processes_are_searched() {
        assert!(of(&[]).is_empty());
        assert!(
            of(&[std::process::id()]).is_empty(),
            "tests open no windows"
        );
        if let Some(pid) = foreground_pid() {
            assert!(
                of(&[pid])
                    .iter()
                    .all(|window| window.pid == pid && !window.title.is_empty())
            );
        }
    }
}
