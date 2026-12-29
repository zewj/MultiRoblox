//! The tray icon, which keeps MultiRoblox within reach while its window is hidden.

use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

const NAME: &str = "MultiRoblox";
const ICON: &[u8] = include_bytes!("../assets/icon-32.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    Open,
    Launch,
    /// Only asks: the window confirms before anything closes.
    KillAll,
    Quit,
}

impl TrayCommand {
    const ALL: [TrayCommand; 4] = [
        TrayCommand::Open,
        TrayCommand::Launch,
        TrayCommand::KillAll,
        TrayCommand::Quit,
    ];

    const fn id(self) -> &'static str {
        match self {
            TrayCommand::Open => "open",
            TrayCommand::Launch => "launch",
            TrayCommand::KillAll => "kill-all",
            TrayCommand::Quit => "quit",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            TrayCommand::Open => "Open MultiRoblox",
            TrayCommand::Launch => "Launch Roblox",
            TrayCommand::KillAll => "Kill all clients...",
            TrayCommand::Quit => "Quit MultiRoblox",
        }
    }

    fn from_event(event: &TrayEvent) -> Option<Self> {
        match event {
            TrayEvent::Activate { .. } => Some(TrayCommand::Open),
            TrayEvent::Menu(id) => Self::ALL.into_iter().find(|command| command.id() == id),
            _ => None,
        }
    }
}

/// Shows the icon for as long as the returned `Tray` lives. `on` runs on the tray's own thread.
pub fn install(on: impl Fn(TrayCommand) + Send + Sync + 'static) -> Result<Tray, String> {
    let icon = TrayIcon::from_png(ICON).map_err(|error| error.to_string())?;
    let spec = TraySpec::new("multiroblox", NAME, icon)
        .tooltip(NAME)
        .menu(menu());
    Tray::new(spec, move |event| {
        if let Some(command) = TrayCommand::from_event(&event) {
            on(command);
        }
    })
    .map_err(|error| error.to_string())
}

fn menu() -> Vec<TrayItem> {
    let item = |command: TrayCommand| TrayItem::action(command.id(), command.label());
    vec![
        item(TrayCommand::Open),
        TrayItem::Separator,
        item(TrayCommand::Launch),
        item(TrayCommand::KillAll),
        TrayItem::Separator,
        item(TrayCommand::Quit),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_item_does_what_it_says() {
        let actions: Vec<(String, String)> = menu()
            .into_iter()
            .filter_map(|item| match item {
                TrayItem::Action { id, label, .. } => Some((id, label)),
                _ => None,
            })
            .collect();
        assert_eq!(actions.len(), TrayCommand::ALL.len());
        for ((id, label), command) in actions.into_iter().zip(TrayCommand::ALL) {
            assert_eq!(label, command.label());
            let clicked = TrayCommand::from_event(&TrayEvent::Menu(id));
            assert_eq!(clicked, Some(command));
        }
    }

    #[test]
    fn a_click_on_the_icon_opens_the_window() {
        let click = TrayEvent::Activate { token: None };
        assert_eq!(TrayCommand::from_event(&click), Some(TrayCommand::Open));
        for ignored in [
            TrayEvent::MenuOpened,
            TrayEvent::ThemeChanged(true),
            TrayEvent::Menu("unknown".into()),
        ] {
            assert_eq!(TrayCommand::from_event(&ignored), None);
        }
    }

    #[test]
    fn the_icon_can_be_read() {
        assert!(TrayIcon::from_png(ICON).is_ok());
    }
}
