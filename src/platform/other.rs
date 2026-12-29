//! Stand-ins for systems without the Windows features. They do nothing and say so.

use super::Claim;
use crate::error::{Action, BackendError};

pub fn claim_tool_instance() -> Claim {
    Claim::Ours
}

pub fn signal_existing_instance() -> bool {
    false
}

pub fn spawn_show_listener(_on_show: impl Fn() + Send + 'static) {}

pub fn show_message(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}

pub fn open(_target: &str) -> Result<(), BackendError> {
    Err(BackendError::Unsupported {
        action: Action::OpenFolder,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_pretends_to_have_worked() {
        assert_eq!(claim_tool_instance(), Claim::Ours);
        assert!(!signal_existing_instance());
        assert!(open("anything").is_err());
        spawn_show_listener(|| panic!("there is nobody to ask for the window"));
        show_message("MultiRoblox", "printed instead of shown");
    }
}
