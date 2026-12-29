//! The settings file: its current schema, upgrades from older ones, and crash-safe saving.

use crate::error::{Action, BackendError};
use crate::redact;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SCHEMA_VERSION: u32 = 2;
pub const MAX_WINDOWS: u32 = 10;
pub const MAX_STAGGER_MS: u64 = 20_000;
pub const MAX_CONCURRENT: u32 = 10;
pub const MAX_STOP_TIMEOUT_MS: u64 = 60_000;
pub const MAX_RETRIES: u32 = 10;
pub const MAX_BACKOFF: f32 = 5.0;
const MAX_RECENT: usize = 8;
const SHORTEST_RETRY_WAIT: Duration = Duration::from_secs(1);
const LONGEST_RETRY_WAIT: Duration = Duration::from_secs(5 * 60);

/// A place joined before: a name and the `roblox://` link it opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Game {
    pub name: String,
    pub link: String,
}

pub type ProfileId = u64;

/// A saved launch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub id: ProfileId,
    pub alias: String,
    /// `None` opens the Roblox home screen.
    pub link: Option<String>,
    pub windows: u32,
    /// `None` uses the delay from the rules.
    pub stagger_ms: Option<u64>,
    /// Arrange the windows once they are all open.
    pub tile: bool,
    /// A specific player to start instead of the newest one.
    pub exe: Option<PathBuf>,
    /// Extra command line arguments, split like a shell would.
    pub args: String,
    pub tags: Vec<String>,
    pub notes: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: 0,
            alias: String::new(),
            link: None,
            windows: 1,
            stagger_ms: None,
            tile: false,
            exe: None,
            args: String::new(),
            tags: Vec::new(),
            notes: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TileLayout {
    #[default]
    Grid,
    Cascade,
    SideBySide,
}

impl TileLayout {
    pub const ALL: [TileLayout; 3] = [
        TileLayout::Grid,
        TileLayout::Cascade,
        TileLayout::SideBySide,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TileLayout::Grid => "Grid",
            TileLayout::Cascade => "Cascade",
            TileLayout::SideBySide => "Side by side",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoRestart {
    pub enabled: bool,
    pub max_retries: u32,
    /// Each retry waits this many times longer than the one before.
    pub backoff: f32,
}

impl AutoRestart {
    /// How long to wait before starting a client again that has had `retries` of them already.
    pub fn wait(&self, stagger: Duration, retries: u32) -> Duration {
        let first = stagger.max(SHORTEST_RETRY_WAIT).as_secs_f64();
        let wait = first * f64::from(self.backoff).powi(retries as i32);
        // Growth soon passes what a `Duration` can hold.
        Duration::try_from_secs_f64(wait)
            .unwrap_or(LONGEST_RETRY_WAIT)
            .min(LONGEST_RETRY_WAIT)
    }
}

impl Default for AutoRestart {
    fn default() -> Self {
        Self {
            enabled: false,
            max_retries: 3,
            backoff: 2.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub stagger_ms: u64,
    pub max_concurrent: u32,
    pub stop_timeout_ms: u64,
    pub auto_restart: AutoRestart,
    pub tile_layout: TileLayout,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            stagger_ms: 2000,
            max_concurrent: 4,
            stop_timeout_ms: 5000,
            auto_restart: AutoRestart::default(),
            tile_layout: TileLayout::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    pub density: Density,
    pub rail_collapsed: bool,
    pub reduce_motion: bool,
    pub always_on_top: bool,
    /// How many windows the launch dialog last started.
    pub launch_count: u32,
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            density: Density::default(),
            rail_collapsed: false,
            reduce_motion: false,
            always_on_top: false,
            launch_count: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Behavior {
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub quit_with_roblox: bool,
    /// Name the Roblox windows "Roblox #1", "Roblox #2" and so on.
    pub number_windows: bool,
    pub lower_background_priority: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_minimized: false,
            close_to_tray: true,
            quit_with_roblox: false,
            number_windows: false,
            lower_background_priority: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Client {
    /// `None` finds the newest installed player.
    pub exe: Option<PathBuf>,
    /// Open links through the registered `roblox://` handler, so bootstrappers keep working.
    pub use_protocol_handler: bool,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            exe: None,
            use_protocol_handler: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema_version: u32,
    pub profiles: Vec<Profile>,
    /// The last few places joined, newest first.
    pub recent: Vec<Game>,
    pub rules: Rules,
    pub interface: Interface,
    /// The first builds of 2.0 spelled it the British way.
    #[serde(alias = "behaviour")]
    pub behavior: Behavior,
    pub client: Client,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            profiles: Vec::new(),
            recent: Vec::new(),
            rules: Rules::default(),
            interface: Interface::default(),
            behavior: Behavior::default(),
            client: Client::default(),
        }
    }
}

impl Config {
    /// Moves a game to the top of the recent list.
    pub fn remember(&mut self, game: Game) {
        self.recent.retain(|known| known.link != game.link);
        self.recent.insert(0, game);
        self.recent.truncate(MAX_RECENT);
    }

    /// Adds a profile, or replaces the one with the same id. Returns its id.
    pub fn put_profile(&mut self, mut profile: Profile) -> ProfileId {
        if let Some(known) = self
            .profiles
            .iter_mut()
            .find(|known| known.id == profile.id && profile.id != 0)
        {
            let id = profile.id;
            *known = profile;
            return id;
        }
        profile.id = self.profiles.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let id = profile.id;
        self.profiles.push(profile);
        id
    }

    pub fn profile(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    /// Default options again, keeping what the user made: profiles and recent places.
    pub fn reset_options(&mut self) {
        *self = Config {
            profiles: std::mem::take(&mut self.profiles),
            recent: std::mem::take(&mut self.recent),
            ..Config::default()
        };
    }

    /// Hand-edited files can hold anything, so bring every value back into range.
    fn tidy(mut self) -> Self {
        self.schema_version = SCHEMA_VERSION;
        self.recent.retain(|game| is_safe_link(&game.link));
        self.recent.truncate(MAX_RECENT);
        for profile in &mut self.profiles {
            profile.windows = profile.windows.clamp(1, MAX_WINDOWS);
            profile.stagger_ms = profile.stagger_ms.map(|ms| ms.min(MAX_STAGGER_MS));
            if profile
                .link
                .as_deref()
                .is_some_and(|link| !is_safe_link(link))
            {
                profile.link = None;
            }
            for text in [&mut profile.alias, &mut profile.args, &mut profile.notes] {
                if redact::login_secret(text).is_some() {
                    text.clear();
                }
            }
            let is_safe = |tag: &String| redact::login_secret(tag).is_none();
            profile.tags.retain(is_safe);
            if profile.alias.trim().is_empty() {
                profile.alias = "Unnamed profile".into();
            }
        }
        // Ids are how the interface tells profiles apart, so they must be unique.
        let mut seen = std::collections::HashSet::new();
        let mut next = self.profiles.iter().map(|p| p.id).max().unwrap_or(0);
        for profile in &mut self.profiles {
            if profile.id == 0 || !seen.insert(profile.id) {
                next += 1;
                profile.id = next;
                seen.insert(next);
            }
        }
        let rules = &mut self.rules;
        rules.stagger_ms = rules.stagger_ms.min(MAX_STAGGER_MS);
        rules.max_concurrent = rules.max_concurrent.clamp(1, MAX_CONCURRENT);
        rules.stop_timeout_ms = rules.stop_timeout_ms.min(MAX_STOP_TIMEOUT_MS);
        let restart = &mut rules.auto_restart;
        restart.max_retries = restart.max_retries.clamp(1, MAX_RETRIES);
        restart.backoff = if restart.backoff.is_finite() {
            restart.backoff.clamp(1.0, MAX_BACKOFF)
        } else {
            AutoRestart::default().backoff
        };
        self.interface.launch_count = self.interface.launch_count.clamp(1, MAX_WINDOWS);
        self
    }
}

/// Windows opens whatever a link names, so one that isn't for Roblox could start any program.
fn is_safe_link(link: &str) -> bool {
    const SCHEME: &str = "roblox://";
    link.get(..SCHEME.len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case(SCHEME))
        && redact::login_secret(link).is_none()
}

/// The file MultiRoblox 1.x wrote. It had no version number.
#[derive(Default, Deserialize)]
#[serde(default)]
struct V1 {
    games: Vec<Game>,
    recent: Vec<Game>,
    presets: Vec<V1Preset>,
    start_with_windows: bool,
    start_minimized: bool,
    close_to_tray: Option<bool>,
    always_on_top: bool,
    exit_with_roblox: bool,
    tag_window_titles: bool,
    use_protocol_handler: Option<bool>,
    deprioritize_background: bool,
    launch_delay_ms: Option<u64>,
    launch_count: Option<u32>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct V1Preset {
    name: String,
    count: Option<u32>,
    delay_ms: Option<u64>,
    game: Option<String>,
    tile: Option<bool>,
}

impl From<V1> for Config {
    fn from(old: V1) -> Self {
        let mut new = Config {
            recent: old.recent,
            ..Config::default()
        };
        for preset in old.presets {
            new.put_profile(Profile {
                alias: named(preset.name, "Preset"),
                link: preset.game,
                windows: preset.count.unwrap_or(2),
                stagger_ms: Some(preset.delay_ms.unwrap_or(3000)),
                tile: preset.tile.unwrap_or(true),
                ..Profile::default()
            });
        }
        for game in old.games {
            if !is_safe_link(&game.link) {
                continue;
            }
            new.put_profile(Profile {
                alias: named(game.name, &util::describe_link(&game.link)),
                link: Some(game.link),
                ..Profile::default()
            });
        }
        let defaults = Config::default();
        new.rules.stagger_ms = old.launch_delay_ms.unwrap_or(defaults.rules.stagger_ms);
        new.interface.always_on_top = old.always_on_top;
        new.interface.launch_count = old.launch_count.unwrap_or(1);
        new.behavior = Behavior {
            start_with_windows: old.start_with_windows,
            start_minimized: old.start_minimized,
            close_to_tray: old.close_to_tray.unwrap_or(true),
            quit_with_roblox: old.exit_with_roblox,
            number_windows: old.tag_window_titles,
            lower_background_priority: old.deprioritize_background,
        };
        new.client.use_protocol_handler = old.use_protocol_handler.unwrap_or(true);
        new
    }
}

fn named(name: String, fallback: &str) -> String {
    if name.trim().is_empty() {
        fallback.to_owned()
    } else {
        name
    }
}

/// What someone should know about how their settings were read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadNote {
    Upgraded {
        from: u32,
        backup: PathBuf,
    },
    /// Written by a newer MultiRoblox. We use what we understand of it.
    Newer {
        version: u32,
        backup: PathBuf,
    },
    Unreadable {
        backup: PathBuf,
    },
    /// The file is there but can't be read or backed up, so it must not be replaced.
    Locked(BackendError),
}

#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub note: Option<LoadNote>,
}

pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("MultiRoblox")
}

pub fn file() -> PathBuf {
    folder().join("config.json")
}

pub fn load(path: &Path) -> Loaded {
    // Version 1 saves over this one without looking what is in it, so we only read it.
    let old = path.with_file_name("settings.json");
    let is_first_start = path.try_exists().is_ok_and(|found| !found) && old.exists();
    match read(if is_first_start { &old } else { path }) {
        Ok((config, note)) => Loaded { config, note },
        Err(error) => Loaded {
            config: Config::default(),
            note: Some(LoadNote::Locked(BackendError::file(
                Action::SaveSettings,
                &error,
            ))),
        },
    }
}

fn read(path: &Path) -> io::Result<(Config, Option<LoadNote>)> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok((Config::default(), None));
        }
        // Not UTF-8, so not something we wrote.
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            let backup = free_name(path, "unreadable");
            fs::copy(path, &backup)?;
            return Ok((Config::default(), Some(LoadNote::Unreadable { backup })));
        }
        Err(error) => return Err(error),
    };
    let parsed = serde_json::from_str::<Value>(&text)
        .and_then(|value| Ok((version_of(&value), upgrade(value.clone())?, value)));
    let Ok((version, config, mut value)) = parsed else {
        let backup = free_name(path, "unreadable");
        fs::copy(path, &backup)?;
        return Ok((Config::default(), Some(LoadNote::Unreadable { backup })));
    };
    let config = config.tidy();
    if version == SCHEMA_VERSION {
        return Ok((config, None));
    }
    let backup = free_name(path, &format!("v{version}"));
    drop_secrets(&mut value);
    write_whole(&backup, &serde_json::to_string_pretty(&value)?)?;
    let note = if version < SCHEMA_VERSION {
        LoadNote::Upgraded {
            from: version,
            backup,
        }
    } else {
        LoadNote::Newer { version, backup }
    };
    Ok((config, Some(note)))
}

fn version_of(value: &Value) -> u32 {
    value
        .get("schema_version")
        .and_then(Value::as_u64)
        .and_then(|version| u32::try_from(version).ok())
        .unwrap_or(1)
}

fn upgrade(value: Value) -> serde_json::Result<Config> {
    match version_of(&value) {
        0 | 1 => serde_json::from_value::<V1>(value).map(Config::from),
        _ => serde_json::from_value(value),
    }
}

/// Version 1 could store login links, and a backup must not keep them.
fn drop_secrets(value: &mut Value) {
    match value {
        Value::String(text) if redact::login_secret(text).is_some() => text.clear(),
        Value::Array(items) => items.iter_mut().for_each(drop_secrets),
        Value::Object(fields) => fields.values_mut().for_each(drop_secrets),
        _ => {}
    }
}

/// `settings.v1.json`, or `settings.v1-2.json` when that is taken.
fn free_name(path: &Path, tag: &str) -> PathBuf {
    let first = path.with_extension(format!("{tag}.json"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| path.with_extension(format!("{tag}-{n}.json")))
        .find(|name| !name.exists())
        .unwrap_or(first)
}

/// A crash at any point leaves either the old file or the new one, never half of one.
pub fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    let temp = path.with_file_name(name);
    let mut file = fs::File::create(&temp)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let done = written.and_then(|()| fs::rename(&temp, path));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    write_whole(path, &serde_json::to_string_pretty(config)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own that is removed again.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("multiroblox-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn settings(&self, text: &str) -> PathBuf {
            let path = self.0.join("settings.json");
            fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const V1_FILE: &str = r#"{
        "games": [
            {"name": "Obby", "link": "roblox://placeId=1"},
            {"name": "", "link": "roblox://placeId=2&linkCode=77"},
            {"name": "Ticket", "link": "roblox-player:1+gameinfo:SECRET"}
        ],
        "recent": [
            {"name": "Obby", "link": "roblox://placeId=1"},
            {"name": "Bad", "link": "roblox-player:1+gameinfo:SECRET"}
        ],
        "presets": [
            {"name": "Farm", "count": 4, "delay_ms": 1500, "game": "roblox://placeId=1", "tile": false},
            {"name": "Home"}
        ],
        "start_with_windows": true, "close_to_tray": false, "always_on_top": true,
        "exit_with_roblox": true, "tag_window_titles": true, "use_protocol_handler": false,
        "deprioritize_background": true, "launch_delay_ms": 900, "launch_count": 3,
        "last_join_input": "roblox-player:1+gameinfo:SECRET"
    }"#;

    #[test]
    fn a_missing_file_gives_defaults() {
        let dir = Scratch::new("missing");
        let loaded = load(&dir.0.join("settings.json"));
        assert_eq!((loaded.config, loaded.note), (Config::default(), None));
    }

    #[test]
    fn saving_and_loading_gives_the_same_config() {
        let dir = Scratch::new("roundtrip");
        let path = dir.0.join("deeper").join("settings.json");
        let mut config = Config::default();
        config.put_profile(Profile {
            alias: "Farm".into(),
            link: Some("roblox://placeId=9".into()),
            windows: 4,
            stagger_ms: Some(800),
            exe: Some(PathBuf::from("player.exe")),
            args: "--fps 30".into(),
            tags: vec!["alts".into()],
            notes: "Second monitor".into(),
            ..Profile::default()
        });
        config.rules.auto_restart.enabled = true;
        config.rules.tile_layout = TileLayout::SideBySide;
        config.interface.density = Density::Compact;
        save(&path, &config).unwrap();
        save(&path, &config).unwrap();
        let loaded = load(&path);
        assert_eq!((loaded.config, loaded.note), (config, None));
        let left: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "no temporary file is left behind");
    }

    #[test]
    fn version_1_becomes_profiles_and_keeps_every_option() {
        let dir = Scratch::new("v1");
        let path = dir.settings(V1_FILE);
        let loaded = load(&path);
        let config = &loaded.config;

        let aliases: Vec<_> = config.profiles.iter().map(|p| p.alias.as_str()).collect();
        assert_eq!(
            aliases,
            ["Farm", "Home", "Obby", "place 2 · private server"]
        );
        let farm = &config.profiles[0];
        assert_eq!(farm.link.as_deref(), Some("roblox://placeId=1"));
        assert_eq!(
            (farm.windows, farm.stagger_ms, farm.tile),
            (4, Some(1500), false)
        );
        let home = &config.profiles[1];
        assert_eq!(
            (home.windows, home.stagger_ms, home.tile),
            (2, Some(3000), true)
        );
        assert_eq!(home.link, None);

        assert_eq!(config.recent.len(), 1, "login links are dropped");
        assert_eq!(config.schema_version, SCHEMA_VERSION);
        assert_eq!(config.rules.stagger_ms, 900);
        assert_eq!(config.interface.launch_count, 3);
        assert!(config.interface.always_on_top);
        assert_eq!(
            config.behavior,
            Behavior {
                start_with_windows: true,
                start_minimized: false,
                close_to_tray: false,
                quit_with_roblox: true,
                number_windows: true,
                lower_background_priority: true,
            }
        );
        assert!(!config.client.use_protocol_handler);
    }

    #[test]
    fn upgrading_keeps_the_old_file_without_its_login_links() {
        let dir = Scratch::new("backup");
        let path = dir.settings(V1_FILE);
        let backup = dir.0.join("settings.v1.json");
        let note = LoadNote::Upgraded {
            from: 1,
            backup: backup.clone(),
        };
        assert_eq!(load(&path).note, Some(note));
        let kept = fs::read_to_string(&backup).unwrap();
        assert!(kept.contains("roblox://placeId=2&linkCode=77"));
        assert!(!kept.contains("SECRET"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            V1_FILE,
            "untouched until a save"
        );

        load(&path);
        assert!(
            dir.0.join("settings.v1-2.json").exists(),
            "never overwrites a backup"
        );
    }

    #[test]
    fn version_1_cant_replace_what_version_2_saved() {
        let dir = Scratch::new("turns");
        let old = dir.settings(V1_FILE);
        let path = dir.0.join(file().file_name().unwrap());
        let mut config = load(&path).config;
        assert_eq!(config.profiles.len(), 4, "taken over from version 1");
        config.put_profile(Profile {
            alias: "New".into(),
            ..Profile::default()
        });
        save(&path, &config).unwrap();
        // What version 1 writes after it found none of its own fields.
        fs::write(&old, r#"{"games": [], "presets": []}"#).unwrap();
        let loaded = load(&path);
        assert_eq!((loaded.config, loaded.note), (config, None));
    }

    #[test]
    fn newer_files_are_backed_up_and_read_as_far_as_possible() {
        let dir = Scratch::new("newer");
        let path = dir
            .settings(r#"{"schema_version": 9, "rules": {"stagger_ms": 700}, "hologram": true}"#);
        let loaded = load(&path);
        assert_eq!(loaded.config.rules.stagger_ms, 700);
        let Some(LoadNote::Newer { version: 9, backup }) = loaded.note else {
            panic!("{:?}", loaded.note);
        };
        assert!(fs::read_to_string(backup).unwrap().contains("hologram"));
    }

    #[test]
    fn damaged_files_are_kept_aside() {
        for (name, bytes) in [
            ("json", b"{ nope".as_slice()),
            ("bytes", &[0xFF, 0xFE, 0x00]),
        ] {
            let dir = Scratch::new(&format!("damaged-{name}"));
            let path = dir.0.join("settings.json");
            fs::write(&path, bytes).unwrap();
            let loaded = load(&path);
            assert_eq!(loaded.config, Config::default());
            let backup = dir.0.join("settings.unreadable.json");
            assert_eq!(
                loaded.note,
                Some(LoadNote::Unreadable {
                    backup: backup.clone()
                })
            );
            assert_eq!(fs::read(backup).unwrap(), bytes);
        }
    }

    #[test]
    fn a_file_that_cant_be_read_is_reported_instead_of_replaced() {
        let dir = Scratch::new("locked");
        // Reading a folder fails the way a locked file does.
        let path = dir.0.join("settings.json");
        fs::create_dir(&path).unwrap();
        assert!(matches!(load(&path).note, Some(LoadNote::Locked(_))));
    }

    #[test]
    fn values_out_of_range_are_brought_back() {
        let dir = Scratch::new("ranges");
        let path = dir.settings(
            r#"{
                "schema_version": 2,
                "profiles": [
                    {"id": 1, "alias": "a", "windows": 500, "stagger_ms": 999999},
                    {"id": 1, "alias": "password=hunter2", "windows": 0,
                     "notes": "password=hunter2", "tags": ["alt", "password=hunter2"]}
                ],
                "rules": {
                    "stagger_ms": 999999, "max_concurrent": 0, "stop_timeout_ms": 999999,
                    "auto_restart": {"enabled": true, "max_retries": 0, "backoff": 0.1}
                },
                "interface": {"launch_count": 0}
            }"#,
        );
        let config = load(&path).config;
        assert_eq!(config.profiles[0].windows, MAX_WINDOWS);
        assert_eq!(config.profiles[0].stagger_ms, Some(MAX_STAGGER_MS));
        assert_eq!(config.profiles[1].windows, 1);
        assert_eq!(config.profiles[1].notes, "");
        assert_eq!(config.profiles[1].alias, "Unnamed profile");
        assert_eq!(config.profiles[1].tags, ["alt"]);
        assert_ne!(config.profiles[0].id, config.profiles[1].id);
        assert_eq!(config.rules.stagger_ms, MAX_STAGGER_MS);
        assert_eq!(config.rules.max_concurrent, 1);
        assert_eq!(config.rules.stop_timeout_ms, MAX_STOP_TIMEOUT_MS);
        assert_eq!(config.rules.auto_restart.max_retries, 1);
        assert_eq!(config.rules.auto_restart.backoff, 1.0);
        assert_eq!(config.interface.launch_count, 1);
    }

    #[test]
    fn recent_places_move_to_the_front_without_duplicates() {
        let mut config = Config::default();
        let game = |n: usize| Game {
            name: format!("Game {n}"),
            link: format!("roblox://placeId={n}"),
        };
        for n in 0..12 {
            config.remember(game(n));
        }
        assert_eq!(config.recent.len(), MAX_RECENT);
        config.remember(game(8));
        assert_eq!(config.recent[0], game(8));
        assert_eq!(config.recent.len(), MAX_RECENT);
    }

    #[test]
    fn profiles_get_unique_ids_and_are_replaced_in_place() {
        let mut config = Config::default();
        let a = config.put_profile(Profile::default());
        let b = config.put_profile(Profile::default());
        assert_ne!(a, b);
        let renamed = Profile {
            id: a,
            alias: "Renamed".into(),
            ..Profile::default()
        };
        assert_eq!(config.put_profile(renamed), a);
        assert_eq!(config.profiles.len(), 2);
        assert_eq!(config.profile(a).unwrap().alias, "Renamed");
    }

    #[test]
    fn resetting_options_keeps_profiles_and_recent_places() {
        let mut config = Config::default();
        config.put_profile(Profile::default());
        config.remember(Game::default());
        config.behavior.number_windows = true;
        config.rules.stagger_ms = 5;
        config.reset_options();
        assert_eq!((config.profiles.len(), config.recent.len()), (1, 1));
        assert_eq!(config.behavior, Behavior::default());
        assert_eq!(config.rules, Rules::default());
    }

    #[test]
    fn the_older_spelling_is_still_read() {
        let dir = Scratch::new("spelling");
        let path = dir.settings(r#"{"schema_version": 2, "behaviour": {"number_windows": true}}"#);
        assert!(load(&path).config.behavior.number_windows);
    }

    #[test]
    fn a_stored_link_can_only_open_roblox() {
        for link in [
            r"C:\Windows\notepad.exe",
            "https://example.com",
            "file:///C:/x",
            "",
        ] {
            assert!(!is_safe_link(link), "{link}");
        }
        assert!(is_safe_link("roblox://placeId=1") && is_safe_link("Roblox://placeId=1"));
    }
}
