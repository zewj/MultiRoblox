//! The command line.

use crate::state::Page;

/// Shown in a message box, which has no fixed-width font to line columns up with.
pub const HELP: &str = concat!(
    "MultiRoblox ",
    env!("CARGO_PKG_VERSION"),
    "\n\n",
    "--minimized\nStart in the tray, without a window.\n\n",
    "--tab <page>\nOpen on instances, profiles, queue, diagnostics or settings.\n\n",
    "--doctor\nSave a diagnostic report and open it, without starting MultiRoblox.\n\n",
    "--help\nShow this text."
);

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    Help,
    Doctor,
    App { hidden: bool, page: Page },
}

/// Ignores what it doesn't know, so a shortcut made for another version still opens the app.
pub fn parse(args: impl IntoIterator<Item = String>) -> Start {
    let mut args = args.into_iter();
    let (mut hidden, mut page) = (false, Page::default());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Start::Help,
            "--doctor" => return Start::Doctor,
            "--minimized" | "--tray" | "--hidden" => hidden = true,
            "--tab" => page = args.next().map_or(page, |name| named(&name)),
            _ => {}
        }
    }
    Start::App { hidden, page }
}

/// Also knows the names version 1 used.
fn named(page: &str) -> Page {
    match page.to_ascii_lowercase().as_str() {
        "profiles" | "games" | "presets" => Page::Profiles,
        "queue" => Page::Queue,
        "diagnostics" | "log" => Page::Diagnostics,
        "settings" => Page::Settings,
        _ => Page::Instances,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(line: &str) -> Start {
        parse(line.split_whitespace().map(str::to_owned))
    }

    fn app(hidden: bool, page: Page) -> Start {
        Start::App { hidden, page }
    }

    #[test]
    fn options_do_what_the_help_says() {
        assert_eq!(start(""), app(false, Page::Instances));
        assert_eq!(start("--minimized"), app(true, Page::Instances));
        assert_eq!(start("--tab queue"), app(false, Page::Queue));
        assert_eq!(
            start("--tab Settings --minimized"),
            app(true, Page::Settings)
        );
        assert_eq!(start("--minimized --doctor"), Start::Doctor);
        assert_eq!(start("-h"), Start::Help);
        for page in ["instances", "profiles", "queue", "diagnostics", "settings"] {
            assert!(HELP.contains(page));
        }
    }

    #[test]
    fn shortcuts_from_version_1_still_work() {
        assert_eq!(start("--tray"), app(true, Page::Instances));
        assert_eq!(start("--tab windows"), app(false, Page::Instances));
        assert_eq!(start("--tab presets"), app(false, Page::Profiles));
        assert_eq!(start("--tab log"), app(false, Page::Diagnostics));
    }

    #[test]
    fn mistakes_open_the_app_anyway() {
        for line in ["--tab", "--tab nowhere", "--unknown", "file.txt"] {
            assert_eq!(start(line), app(false, Page::Instances), "{line}");
        }
    }
}
