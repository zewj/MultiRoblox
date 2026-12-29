//! One module per page, dialog and part of the window's frame.

pub mod client_actions;
pub mod confirm;
pub mod diagnostics;
pub mod drawer;
pub mod error_inspector;
pub mod inspector;
pub mod instance_table;
pub mod instances;
pub mod kpi;
pub mod launch;
pub mod profile_editor;
pub mod profiles;
pub mod queue;
pub mod rail;
pub mod settings;
pub mod toasts;
pub mod top_bar;

use crate::backend::LockStatus;
use crate::theme::Tone;

/// Keys of the fields Ctrl+F goes to.
pub const CLIENT_SEARCH: &str = "client-search";
pub const LOG_SEARCH: &str = "log-search";

const RAIL_WIDE: f32 = 200.0;
const RAIL_NARROW: f32 = 56.0;
/// Below this width the rail always shows only its icons.
const RAIL_FOLDS_BELOW: f32 = 960.0;

/// What the window has room for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub width: f32,
    pub height: f32,
    /// How wide the rail is.
    pub rail: f32,
    pub rail_collapsed: bool,
    /// The window is too narrow to unfold the rail.
    pub rail_forced: bool,
}

impl Room {
    pub fn new((width, height): (f32, f32), collapsed: bool) -> Self {
        let rail_forced = width < RAIL_FOLDS_BELOW;
        let rail_collapsed = collapsed || rail_forced;
        Self {
            width,
            height,
            rail: if rail_collapsed {
                RAIL_NARROW
            } else {
                RAIL_WIDE
            },
            rail_collapsed,
            rail_forced,
        }
    }

    /// The width beside the rail.
    pub fn content(self) -> f32 {
        self.width - self.rail
    }

    /// Columns and words that aren't essential have to go.
    pub fn narrow(self) -> bool {
        self.content() < 820.0
    }
}

pub fn lock_words(lock: &LockStatus) -> (Tone, &'static str) {
    match lock {
        LockStatus::Held { .. } => (Tone::Mutex, "Mutex active"),
        LockStatus::Released => (Tone::Stopped, "Mutex idle"),
        LockStatus::Blocked(_) => (Tone::Launching, "Mutex blocked"),
        LockStatus::Failed(_) => (Tone::Failed, "Mutex error"),
    }
}
