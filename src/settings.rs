//! Persistent user settings, stored as JSON in the per-user config folder.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A place the user can join: a display name and the `roblox://` link it resolves to.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Game {
    pub name: String,
    pub link: String,
}

/// A named launch recipe: how many windows, how far apart, into which game, then tile.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    pub count: u32,
    pub delay_ms: u64,
    /// `Game::link` of a saved game, or `None` to open the Roblox home screen.
    pub game: Option<String>,
    pub tile: bool,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            name: "New preset".into(),
            count: 2,
            delay_ms: 3000,
            game: None,
            tile: true,
        }
    }
}

const MAX_RECENT: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Games the user saved by hand.
    pub games: Vec<Game>,
    /// The last few games joined, newest first.
    pub recent: Vec<Game>,
    pub presets: Vec<Preset>,
    /// Register in HKCU\...\Run so the tool starts with Windows (minimised).
    pub start_with_windows: bool,
    /// Start hidden in the tray instead of showing the window.
    pub start_minimized: bool,
    /// The window close button hides to the tray instead of quitting.
    pub close_to_tray: bool,
    /// Keep the window above other windows.
    pub always_on_top: bool,
    /// Quit automatically once every Roblox instance has exited.
    pub exit_with_roblox: bool,
    /// Rename Roblox windows to "Roblox #1", "Roblox #2", ...
    pub tag_window_titles: bool,
    /// Join links go through the registered `roblox://` handler (Bloxstrap friendly)
    /// instead of starting RobloxPlayerBeta.exe directly.
    pub use_protocol_handler: bool,
    /// Drop CPU priority of Roblox windows that aren't in the foreground.
    pub deprioritize_background: bool,
    /// Pause between launches when starting several instances at once.
    pub launch_delay_ms: u64,
    /// Last value of the "launch N instances" spinner.
    pub launch_count: u32,
    /// Last thing typed in the join box.
    pub last_join_input: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            games: Vec::new(),
            recent: Vec::new(),
            presets: Vec::new(),
            start_with_windows: false,
            start_minimized: false,
            close_to_tray: true,
            always_on_top: false,
            exit_with_roblox: false,
            tag_window_titles: false,
            use_protocol_handler: true,
            deprioritize_background: false,
            launch_delay_ms: 2000,
            launch_count: 1,
            last_join_input: String::new(),
        }
    }
}

impl Settings {
    pub fn dir() -> PathBuf {
        if cfg!(windows) {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata).join("MultiRoblox");
            }
        }
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("multiroblox");
        }
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join(".config").join("multiroblox")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                // Keep the unreadable file: the next save would otherwise erase saved games.
                let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = Self::dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let path = Self::path();
        // Write beside the file and rename, so a crash mid-write can't truncate it.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("replace {}: {e}", path.display()))
    }

    /// Put a game at the top of the recent list, without duplicates.
    pub fn remember_recent(&mut self, game: Game) {
        self.recent.retain(|g| g.link != game.link);
        self.recent.insert(0, game);
        self.recent.truncate(MAX_RECENT);
    }

    /// Save a game by hand. Returns false when that link is already saved.
    pub fn save_game(&mut self, game: Game) -> bool {
        if self.games.iter().any(|g| g.link == game.link) {
            return false;
        }
        self.games.push(game);
        true
    }

    /// Back to default options, keeping everything the user built (games, recents, presets).
    pub fn reset_options(&mut self) {
        let keep = (
            std::mem::take(&mut self.games),
            std::mem::take(&mut self.recent),
            std::mem::take(&mut self.presets),
        );
        *self = Self::default();
        (self.games, self.recent, self.presets) = keep;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let s = Settings {
            launch_delay_ms: 1234,
            tag_window_titles: true,
            ..Default::default()
        };
        let text = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(s, back);
        // Unknown / missing fields fall back to defaults instead of failing.
        let partial: Settings = serde_json::from_str(r#"{"launch_count": 4, "bogus": 1}"#).unwrap();
        assert_eq!(partial.launch_count, 4);
        assert!(partial.close_to_tray);
        assert!(partial.games.is_empty() && partial.presets.is_empty());
    }

    fn game(n: &str, link: &str) -> Game {
        Game {
            name: n.into(),
            link: link.into(),
        }
    }

    #[test]
    fn recent_dedupes_moves_to_front_and_caps() {
        let mut s = Settings::default();
        for i in 0..12 {
            s.remember_recent(game("g", &format!("roblox://placeId={i}")));
        }
        assert_eq!(s.recent.len(), MAX_RECENT);
        s.remember_recent(game("again", "roblox://placeId=8"));
        assert_eq!(s.recent[0].name, "again");
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(
            s.recent.iter().filter(|g| g.link.ends_with("=8")).count(),
            1
        );
    }

    #[test]
    fn save_game_refuses_duplicate_links() {
        let mut s = Settings::default();
        assert!(s.save_game(game("a", "roblox://placeId=1")));
        assert!(!s.save_game(game("b", "roblox://placeId=1")));
        assert_eq!(s.games.len(), 1);
    }

    #[test]
    fn reset_options_keeps_the_users_lists() {
        let mut s = Settings {
            tag_window_titles: true,
            launch_delay_ms: 99,
            ..Default::default()
        };
        s.save_game(game("a", "roblox://placeId=1"));
        s.remember_recent(game("a", "roblox://placeId=1"));
        s.presets.push(Preset::default());
        s.reset_options();
        assert!(!s.tag_window_titles);
        assert_eq!(s.launch_delay_ms, Settings::default().launch_delay_ms);
        assert_eq!((s.games.len(), s.recent.len(), s.presets.len()), (1, 1, 1));
    }

    #[test]
    fn preset_missing_fields_use_defaults() {
        let p: Preset = serde_json::from_str(r#"{"name":"x","count":4}"#).unwrap();
        assert_eq!((p.count, p.delay_ms, p.tile), (4, 3000, true));
    }
}
