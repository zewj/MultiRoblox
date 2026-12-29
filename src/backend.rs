//! What the app may ask of the system, and the messages between the interface and the worker.

use crate::config::{Config, TileLayout};
use crate::error::{BackendError, ErrorInfo};
use crate::instance::{InstanceId, InstanceState};
use crate::logging::LogLine;
use crate::util;
use chrono::{DateTime, Local};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A Roblox client process as the last scan saw it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// Empty when Windows doesn't let us look inside the process.
    pub path: String,
    /// Working set in bytes.
    pub memory: Option<u64>,
    /// Kernel and user time used so far.
    pub cpu_time: Option<Duration>,
    pub uptime: Option<Duration>,
    /// The main top-level window, if one is open.
    pub window: Option<isize>,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Normal,
    BelowNormal,
}

/// What a launch opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Home,
    /// A `roblox://` link.
    Link(String),
}

impl Target {
    /// Safe to show and log: server codes are left out.
    pub fn describe(&self) -> String {
        match self {
            Target::Home => "Roblox home".to_owned(),
            Target::Link(link) => {
                let text = util::describe_link(link);
                let mut chars = text.chars();
                let first = chars.next().map(|c| c.to_ascii_uppercase());
                first.into_iter().chain(chars).collect()
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LaunchRequest<'a> {
    pub target: &'a Target,
    /// `None` starts the newest installed player.
    pub exe: Option<&'a Path>,
    pub args: &'a [String],
    pub use_protocol_handler: bool,
}

/// A launch that went out. The process id is only known when we started the player ourselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launched {
    pub pid: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerStatus {
    /// The path from the settings exists.
    Chosen(PathBuf),
    ChosenMissing(PathBuf),
    /// Found in one of the usual install folders.
    Found(PathBuf),
    /// No player found, but `roblox://` links open in something.
    HandlerOnly,
    Missing,
}

impl PlayerStatus {
    pub fn is_missing(&self) -> bool {
        match self {
            PlayerStatus::ChosenMissing(_) | PlayerStatus::Missing => true,
            PlayerStatus::Chosen(_) | PlayerStatus::Found(_) | PlayerStatus::HandlerOnly => false,
        }
    }
}

/// Every call may block, so only the worker thread makes them.
pub trait Backend: 'static {
    fn is_elevated(&self) -> bool;
    fn logical_processors(&self) -> u32;

    /// Fails with `LockHeldElsewhere` when the lock exists already, whoever made it.
    fn acquire_lock(&mut self) -> Result<(), BackendError>;
    fn release_lock(&mut self);
    /// The process that has the lock, if Windows tells.
    fn lock_owner(&self) -> Option<u32>;

    /// `now` is the engine's clock, which a simulated backend lives by.
    fn scan(&mut self, now: Duration) -> Result<Vec<ProcessInfo>, BackendError>;
    /// The exit code of a process that has ended, or `None` if it hasn't or can't be read.
    fn exit_code(&mut self, pid: u32) -> Option<u32>;

    fn launch(&mut self, request: LaunchRequest<'_>) -> Result<Launched, BackendError>;
    /// Asks a window to close, as its own close button would.
    fn request_close(&mut self, window: isize) -> Result<(), BackendError>;
    fn kill(&mut self, pid: u32) -> Result<(), BackendError>;

    fn focus(&mut self, window: isize) -> Result<(), BackendError>;
    fn set_title(&mut self, window: isize, title: &str);
    /// Returns how many windows moved.
    fn tile(&mut self, windows: &[isize], layout: TileLayout) -> Result<usize, BackendError>;
    fn foreground_pid(&self) -> Option<u32>;
    fn set_priority(&mut self, pid: u32, priority: Priority) -> Result<(), BackendError>;

    fn autostart(&self) -> bool;
    fn set_autostart(&mut self, on: bool) -> Result<(), BackendError>;
    fn player(&self, chosen: Option<&Path>) -> PlayerStatus;
    fn protocol_handler(&self, scheme: &str) -> Option<String>;

    fn save_config(&mut self, config: &Config) -> Result<(), BackendError>;
    fn write_file(&mut self, path: &Path, text: &str) -> Result<(), BackendError>;
    fn open_config_folder(&mut self) -> Result<(), BackendError>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchPlan {
    /// `None` names it after its number.
    pub label: Option<String>,
    pub target: Target,
    pub exe: Option<PathBuf>,
    pub args: Vec<String>,
}

/// Launches that belong together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchOrder {
    pub plans: Vec<LaunchPlan>,
    /// `None` uses the delay from the rules.
    pub stagger: Option<Duration>,
    /// Arrange the windows once they are all open.
    pub tile: bool,
    /// Wait in the queue until it is started.
    pub hold: bool,
}

/// From the interface to the worker.
#[derive(Clone, Debug, PartialEq)]
pub enum UiCommand {
    Launch(LaunchOrder),
    StartQueue,
    CancelQueue,
    /// Launches finished clients again, and closes running ones first.
    Restart(Vec<InstanceId>),
    /// Closes gracefully, then by force after the timeout.
    Stop(Vec<InstanceId>),
    /// Ends every client at once and empties the queue.
    KillAll,
    Focus(InstanceId),
    /// Takes finished clients off the list.
    Dismiss(Vec<InstanceId>),
    Rename(InstanceId, String),
    Refresh,
    SetWatching(bool),
    SetLock(bool),
    Tile(TileLayout),
    /// Applies new settings, and saves them shortly after.
    Configure(Box<Config>),
    Export(PathBuf),
    OpenConfigFolder,
    /// Tidies up as `Shutdown` does, answers with `Settled` and goes on.
    Settle,
    Shutdown,
}

/// From the worker to the interface.
#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    /// Whether MultiRoblox runs as administrator.
    Elevated(bool),
    Player(PlayerStatus),
    Snapshot(Box<Snapshot>),
    Audit(Box<Audit>),
    Log(Vec<LogLine>),
    Notice(Notice),
    /// What the startup entry really is, after a change or at launch.
    Autostart(bool),
    /// The last client closed and the settings say to quit with it.
    QuitRequested,
    /// Everything that waited to be saved when `Settle` came is saved.
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retry {
    pub attempt: u32,
    pub of: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstanceView {
    pub id: InstanceId,
    pub label: String,
    pub state: InstanceState,
    /// Found already running instead of launched from here.
    pub adopted: bool,
    /// `None` when Roblox was opened somewhere else.
    pub place: Option<String>,
    pub pid: Option<u32>,
    pub path: String,
    pub has_window: bool,
    pub uptime: Option<Duration>,
    pub memory: Option<u64>,
    /// Percent of the whole machine.
    pub cpu: Option<f32>,
    /// An automatic restart is coming.
    pub retry: Option<Retry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockStatus {
    Released,
    Held {
        since: DateTime<Local>,
    },
    /// Something else has it. We keep trying.
    Blocked(ErrorInfo),
    Failed(ErrorInfo),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub instances: Vec<InstanceView>,
    pub lock: LockStatus,
    pub watching: bool,
    /// The launches of the current batch in order, finished ones included.
    pub batch: Vec<InstanceId>,
    /// How many of them wait for "Start queue".
    pub held: usize,
}

/// What the last scan did, for the diagnostics page.
#[derive(Clone, Debug, PartialEq)]
pub struct Audit {
    pub scanned_at: DateTime<Local>,
    pub scan_took: Duration,
    pub launched: Vec<u32>,
    pub adopted: Vec<u32>,
    pub last_error: Option<ErrorInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Done(String),
    Warning(String),
    Error(ErrorInfo),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_never_show_server_codes() {
        assert_eq!(Target::Home.describe(), "Roblox home");
        let link = Target::Link("roblox://placeId=42&linkCode=987".into());
        assert_eq!(link.describe(), "Place 42 · private server");
        assert_eq!(Target::Link("roblox://x".into()).describe(), "Custom link");
    }
}
