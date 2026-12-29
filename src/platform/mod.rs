//! What MultiRoblox needs from the operating system. Only Windows can run Roblox, so other systems
//! get honest no-ops here and a simulated backend for everything else.

#[cfg(any(windows, test))]
mod layout;
#[cfg(any(not(windows), test))]
mod other;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub use other::{
    claim_tool_instance, open, show_message, signal_existing_instance, spawn_show_listener,
};
#[cfg(windows)]
pub use windows::{
    WindowsBackend, claim_tool_instance, open, show_message, signal_existing_instance,
    spawn_show_listener,
};

/// Whether this copy may run, or another one already does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Claim {
    Ours,
    Running,
}
