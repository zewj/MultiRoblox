#![cfg(any(test, debug_assertions, not(windows)))]
// Tests steer much more of it than a preview does.
#![cfg_attr(not(test), allow(dead_code))]
//! A simulated system for tests, headless scenes and previews on other platforms.
//!
//! Its clock only moves when the engine scans, so the same commands always play out the same way.

use crate::backend::{
    Backend, Features, LaunchRequest, Launched, PlayerStatus, Priority, ProcessInfo, Target,
};
use crate::config::{Config, TileLayout};
use crate::error::{Action, BackendError, ERROR_ACCESS_DENIED};
use crate::queue::CancelFlag;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

const PLAYER: &str =
    r"C:\Program Files (x86)\Roblox\Versions\version-7c2f0e41a9b84d36\RobloxPlayerBeta.exe";
const PROCESSORS: u32 = 16;
const FIRST_PID: u32 = 11_204;
/// Between a close request and the process ending.
const CLOSING: Duration = Duration::from_millis(600);

/// What happens to one launch. Times count from the first scan that sees its process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Its window opens after this long. `Duration::MAX` means it runs without ever opening one.
    Opens(Duration),
    /// Opens as usual, then ends by itself with an exit code.
    Crashes {
        after: Duration,
        code: u32,
    },
    /// Ends before a window opens.
    ClosesEarly {
        after: Duration,
        code: u32,
    },
    /// An updater runs first and starts the real client when it is done.
    Updates(Duration),
    /// Windows accepts the launch, but no process ever shows up.
    NeverStarts,
    Refused(BackendError),
}

/// One accepted or refused launch request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub target: Target,
    pub exe: Option<PathBuf>,
    pub args: Vec<String>,
}

#[derive(Debug)]
struct Client {
    pid: u32,
    /// Set by the first scan that sees it.
    born: Option<Duration>,
    /// Its age when it was born, for clients that were open before we started.
    age: Duration,
    opens_after: Duration,
    ends_at: Option<(Duration, u32)>,
    ends_after: Option<(Duration, u32)>,
    updater: bool,
    title: String,
    /// Runs as administrator, so we may look but not touch.
    denied: bool,
    ignores_close: bool,
    ignores_kill: bool,
}

impl Client {
    fn uptime(&self, now: Duration) -> Duration {
        self.age + now.saturating_sub(self.born.unwrap_or(now))
    }

    fn window(&self, now: Duration) -> Option<isize> {
        (self.uptime(now) >= self.opens_after).then_some(window_of(self.pid))
    }

    fn info(&self, now: Duration) -> ProcessInfo {
        let uptime = self.uptime(now);
        let seconds = uptime.as_secs_f64();
        // A different but fixed weight per client.
        let weight = f64::from(self.pid / 4 % 11) / 10.0;
        let megabytes = 540.0 + 620.0 * weight;
        let settled = 1.0 - (-seconds / 6.0).exp();
        let drift = 14.0 * (seconds / 9.0 + weight * 6.0).sin();
        let share = 0.018 + 0.05 * weight;
        let busy = share * f64::from(PROCESSORS) * (seconds + 1.5 * (seconds / 5.0).sin());
        ProcessInfo {
            pid: self.pid,
            name: "RobloxPlayerBeta.exe".into(),
            path: PLAYER.into(),
            memory: Some(((90.0 + megabytes * settled + drift) * 1024.0 * 1024.0) as u64),
            cpu_time: Some(Duration::from_secs_f64(busy.max(0.0))),
            uptime: Some(uptime),
            window: self.window(now),
            title: if self.window(now).is_some() {
                self.title.clone()
            } else {
                String::new()
            },
        }
    }
}

fn window_of(pid: u32) -> isize {
    pid as isize * 16
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Lock {
    Free,
    Ours,
    Foreign,
    Failing(u32),
}

pub struct MockBackend {
    now: Duration,
    clients: Vec<Client>,
    script: VecDeque<Outcome>,
    exit_codes: HashMap<u32, u32>,
    lock: Lock,

    pub next_pid: u32,
    pub features: Features,
    pub elevated: bool,
    pub player: PlayerStatus,
    pub autostart: bool,
    /// The client whose window has the keyboard.
    pub front: Option<u32>,
    /// Raised by the next launch, as if someone cancelled while it was starting.
    pub cancel_on_launch: Option<CancelFlag>,
    pub scan_error: Option<BackendError>,
    pub save_error: Option<BackendError>,
    pub write_error: Option<BackendError>,
    pub autostart_error: Option<BackendError>,
    pub focus_error: Option<BackendError>,

    pub launches: Vec<Launch>,
    pub focused: Vec<u32>,
    pub tiled: Vec<(Vec<isize>, TileLayout)>,
    pub priorities: HashMap<u32, Priority>,
    pub saved: Vec<Config>,
    pub files: Vec<(PathBuf, String)>,
}

impl MockBackend {
    /// An idle system with Roblox installed and nothing running.
    pub fn new() -> Self {
        Self {
            now: Duration::ZERO,
            clients: Vec::new(),
            next_pid: FIRST_PID,
            script: VecDeque::new(),
            exit_codes: HashMap::new(),
            lock: Lock::Free,
            features: Features {
                simulated: true,
                tiling: true,
                autostart: true,
            },
            elevated: false,
            player: PlayerStatus::Found(PLAYER.into()),
            autostart: false,
            front: None,
            cancel_on_launch: None,
            scan_error: None,
            save_error: None,
            write_error: None,
            autostart_error: None,
            focus_error: None,
            launches: Vec::new(),
            focused: Vec::new(),
            tiled: Vec::new(),
            priorities: HashMap::new(),
            saved: Vec::new(),
            files: Vec::new(),
        }
    }

    /// For running the app where Roblox can't. Windows-only controls are off, as they would be.
    pub fn preview() -> Self {
        let mut mock = Self::new();
        mock.features.tiling = false;
        mock.features.autostart = false;
        mock.open_client(Duration::from_secs(12 * 60 + 40));
        mock
    }

    /// Adds a client that has been open for `age`. Returns its process id.
    pub fn open_client(&mut self, age: Duration) -> u32 {
        let pid = self.add(Duration::ZERO);
        if let Some(client) = self.clients.last_mut() {
            client.age = age;
        }
        pid
    }

    /// Decides the next launch that isn't scripted yet. Without a script they all open.
    pub fn script(&mut self, outcome: Outcome) {
        self.script.push_back(outcome);
    }

    pub fn lock_elsewhere(&mut self) {
        self.lock = Lock::Foreign;
    }

    pub fn lock_failing(&mut self, code: u32) {
        self.lock = Lock::Failing(code);
    }

    pub fn free_lock(&mut self) {
        self.lock = Lock::Free;
    }

    pub fn holds_lock(&self) -> bool {
        self.lock == Lock::Ours
    }

    /// Makes a client refuse everything, as one started as administrator does.
    pub fn deny(&mut self, pid: u32) {
        self.change(pid, |client| client.denied = true);
    }

    pub fn ignore_close(&mut self, pid: u32) {
        self.change(pid, |client| client.ignores_close = true);
    }

    pub fn ignore_kill(&mut self, pid: u32) {
        self.change(pid, |client| client.ignores_kill = true);
    }

    /// Ends a client from the outside at the next scan.
    pub fn exit(&mut self, pid: u32, code: u32) {
        let now = self.now;
        self.change(pid, |client| client.ends_at = Some((now, code)));
    }

    /// Ends a client and gives its process id to a new one, as Windows sometimes does.
    pub fn reuse_pid(&mut self, pid: u32) {
        self.exit_codes.insert(pid, 0);
        self.clients.retain(|client| client.pid != pid);
        self.add(Duration::ZERO);
        if let Some(client) = self.clients.last_mut() {
            client.pid = pid;
        }
    }

    pub fn is_open(&self, pid: u32) -> bool {
        self.clients.iter().any(|client| client.pid == pid)
    }

    pub fn title(&self, pid: u32) -> Option<&str> {
        let client = self.clients.iter().find(|client| client.pid == pid)?;
        Some(&client.title)
    }

    fn change(&mut self, pid: u32, change: impl FnOnce(&mut Client)) {
        if let Some(client) = self.clients.iter_mut().find(|client| client.pid == pid) {
            change(client);
        }
    }

    fn add(&mut self, opens_after: Duration) -> u32 {
        let pid = self.next_pid;
        self.next_pid += 1_348;
        self.clients.push(Client {
            pid,
            born: None,
            age: Duration::ZERO,
            opens_after,
            ends_at: None,
            ends_after: None,
            updater: false,
            title: "Roblox".into(),
            denied: false,
            ignores_close: false,
            ignores_kill: false,
        });
        pid
    }

    /// Between two and three and a half seconds, depending on the client.
    fn usual_wait(&self) -> Duration {
        Duration::from_millis(2_000 + u64::from(self.next_pid / 4 % 4) * 500)
    }

    fn by_window(&mut self, window: isize) -> Result<&mut Client, BackendError> {
        let now = self.now;
        self.clients
            .iter_mut()
            .find(|client| client.window(now) == Some(window))
            .ok_or(BackendError::WindowGone)
    }

    fn by_pid(&mut self, pid: u32) -> Result<&mut Client, BackendError> {
        self.clients
            .iter_mut()
            .find(|client| client.pid == pid)
            .ok_or(BackendError::ProcessGone)
    }
}

fn denied(action: Action) -> BackendError {
    BackendError::Os {
        action,
        code: ERROR_ACCESS_DENIED,
    }
}

impl Backend for MockBackend {
    fn features(&self) -> Features {
        self.features
    }

    fn is_elevated(&self) -> bool {
        self.elevated
    }

    fn logical_processors(&self) -> u32 {
        PROCESSORS
    }

    fn acquire_lock(&mut self) -> Result<(), BackendError> {
        match self.lock {
            Lock::Free | Lock::Ours => {
                self.lock = Lock::Ours;
                Ok(())
            }
            Lock::Foreign => Err(BackendError::LockHeldElsewhere),
            Lock::Failing(code) => Err(BackendError::Os {
                action: Action::CreateLock,
                code,
            }),
        }
    }

    fn release_lock(&mut self) {
        if self.lock == Lock::Ours {
            self.lock = Lock::Free;
        }
    }

    fn scan(&mut self, now: Duration) -> Result<Vec<ProcessInfo>, BackendError> {
        self.now = now;
        if let Some(error) = &self.scan_error {
            return Err(error.clone());
        }
        for client in &mut self.clients {
            let born = *client.born.get_or_insert(now);
            if let Some((after, code)) = client.ends_after.take() {
                client.ends_at = Some((born + after, code));
            }
        }
        let mut updated = 0;
        self.clients.retain(|client| match client.ends_at {
            Some((at, code)) if at <= now => {
                self.exit_codes.insert(client.pid, code);
                updated += usize::from(client.updater);
                false
            }
            _ => true,
        });
        for _ in 0..updated {
            let wait = self.usual_wait();
            self.add(wait);
            if let Some(client) = self.clients.last_mut() {
                client.born = Some(now);
            }
        }
        Ok(self.clients.iter().map(|client| client.info(now)).collect())
    }

    fn exit_code(&mut self, pid: u32) -> Option<u32> {
        self.exit_codes.get(&pid).copied()
    }

    fn launch(&mut self, request: LaunchRequest<'_>) -> Result<Launched, BackendError> {
        self.launches.push(Launch {
            target: request.target.clone(),
            exe: request.exe.map(Path::to_owned),
            args: request.args.to_vec(),
        });
        if let Some(flag) = self.cancel_on_launch.take() {
            flag.raise();
        }
        let outcome = self
            .script
            .pop_front()
            .unwrap_or_else(|| Outcome::Opens(self.usual_wait()));
        let pid = match outcome {
            Outcome::Opens(after) => self.add(after),
            Outcome::Crashes { after, code } => {
                let wait = self.usual_wait();
                let pid = self.add(wait);
                self.change(pid, |client| client.ends_after = Some((after, code)));
                pid
            }
            Outcome::ClosesEarly { after, code } => {
                let pid = self.add(Duration::MAX);
                self.change(pid, |client| client.ends_after = Some((after, code)));
                pid
            }
            Outcome::Updates(after) => {
                let pid = self.add(Duration::MAX);
                self.change(pid, |client| {
                    client.ends_after = Some((after, 0));
                    client.updater = true;
                });
                pid
            }
            Outcome::NeverStarts => return Ok(Launched { pid: None }),
            Outcome::Refused(error) => return Err(error),
        };
        // A protocol handler doesn't say which process it started.
        let direct = *request.target == Target::Home || !request.use_protocol_handler;
        Ok(Launched {
            pid: direct.then_some(pid),
        })
    }

    fn request_close(&mut self, window: isize) -> Result<(), BackendError> {
        let at = self.now + CLOSING;
        let client = self.by_window(window)?;
        if client.denied {
            return Err(denied(Action::CloseClient));
        }
        if !client.ignores_close {
            client.ends_at = Some((at, 0));
        }
        Ok(())
    }

    fn kill(&mut self, pid: u32) -> Result<(), BackendError> {
        let now = self.now;
        let client = self.by_pid(pid)?;
        if client.denied {
            return Err(denied(Action::CloseClient));
        }
        if !client.ignores_kill {
            client.ends_at = Some((now, 1));
            client.ends_after = None;
            client.updater = false;
        }
        Ok(())
    }

    fn focus(&mut self, window: isize) -> Result<(), BackendError> {
        if let Some(error) = &self.focus_error {
            return Err(error.clone());
        }
        let pid = self.by_window(window)?.pid;
        self.focused.push(pid);
        self.front = Some(pid);
        Ok(())
    }

    fn set_title(&mut self, window: isize, title: &str) {
        if let Ok(client) = self.by_window(window) {
            client.title = title.to_owned();
        }
    }

    fn tile(&mut self, windows: &[isize], layout: TileLayout) -> Result<usize, BackendError> {
        if !self.features.tiling {
            return Err(BackendError::Unsupported {
                action: Action::TileWindows,
            });
        }
        self.tiled.push((windows.to_vec(), layout));
        Ok(windows.len())
    }

    fn foreground_pid(&self) -> Option<u32> {
        self.front
    }

    fn set_priority(&mut self, pid: u32, priority: Priority) -> Result<(), BackendError> {
        if self.by_pid(pid)?.denied {
            return Err(denied(Action::ChangePriority));
        }
        self.priorities.insert(pid, priority);
        Ok(())
    }

    fn autostart(&self) -> bool {
        self.autostart
    }

    fn set_autostart(&mut self, on: bool) -> Result<(), BackendError> {
        match &self.autostart_error {
            Some(error) => Err(error.clone()),
            None => {
                self.autostart = on;
                Ok(())
            }
        }
    }

    fn player(&self, chosen: Option<&Path>) -> PlayerStatus {
        match (chosen, &self.player) {
            (None, player) => player.clone(),
            (Some(path), PlayerStatus::Missing | PlayerStatus::ChosenMissing(_)) => {
                PlayerStatus::ChosenMissing(path.to_owned())
            }
            (Some(path), _) => PlayerStatus::Chosen(path.to_owned()),
        }
    }

    fn protocol_handler(&self, _scheme: &str) -> Option<String> {
        Some(format!("\"{PLAYER}\" %1"))
    }

    fn save_config(&mut self, config: &Config) -> Result<(), BackendError> {
        match &self.save_error {
            Some(error) => Err(error.clone()),
            None => {
                self.saved.push(config.clone());
                Ok(())
            }
        }
    }

    fn write_file(&mut self, path: &Path, text: &str) -> Result<(), BackendError> {
        match &self.write_error {
            Some(error) => Err(error.clone()),
            None => {
                self.files.push((path.to_owned(), text.to_owned()));
                Ok(())
            }
        }
    }

    fn open_config_folder(&mut self) -> Result<(), BackendError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn launch(mock: &mut MockBackend, target: &Target) -> Result<Launched, BackendError> {
        mock.launch(LaunchRequest {
            target,
            exe: None,
            args: &[],
            use_protocol_handler: true,
        })
    }

    #[test]
    fn a_launched_client_opens_a_window_and_grows() {
        let mut mock = MockBackend::new();
        let pid = launch(&mut mock, &Target::Home).unwrap().pid.unwrap();
        let first = mock.scan(secs(1)).unwrap().remove(0);
        assert_eq!((first.pid, first.window), (pid, None));
        assert_eq!(first.uptime, Some(Duration::ZERO));
        let later = mock.scan(secs(9)).unwrap().remove(0);
        assert_eq!(later.uptime, Some(secs(8)));
        assert!(later.window.is_some() && later.title == "Roblox");
        assert!(later.memory > first.memory && later.cpu_time > first.cpu_time);
    }

    #[test]
    fn links_opened_by_the_handler_hide_their_process() {
        let mut mock = MockBackend::new();
        let link = Target::Link("roblox://placeId=1".into());
        assert_eq!(launch(&mut mock, &link), Ok(Launched { pid: None }));
        assert_eq!(mock.scan(secs(1)).unwrap().len(), 1);
    }

    #[test]
    fn scripted_clients_end_with_their_code() {
        let mut mock = MockBackend::new();
        mock.script(Outcome::ClosesEarly {
            after: secs(2),
            code: 7,
        });
        let pid = launch(&mut mock, &Target::Home).unwrap().pid.unwrap();
        mock.scan(secs(1)).unwrap();
        assert_eq!(mock.exit_code(pid), None);
        assert!(mock.scan(secs(3)).unwrap().is_empty());
        assert_eq!(mock.exit_code(pid), Some(7));
    }

    #[test]
    fn an_updater_is_replaced_by_the_real_client() {
        let mut mock = MockBackend::new();
        mock.script(Outcome::Updates(secs(2)));
        let updater = launch(&mut mock, &Target::Home).unwrap().pid.unwrap();
        mock.scan(secs(1)).unwrap();
        let after = mock.scan(secs(3)).unwrap();
        assert_eq!(after.len(), 1);
        assert_ne!(after[0].pid, updater);
    }

    #[test]
    fn clients_started_as_administrator_refuse_everything() {
        let mut mock = MockBackend::new();
        let pid = mock.open_client(secs(60));
        mock.deny(pid);
        let window = mock.scan(secs(0)).unwrap()[0].window.unwrap();
        assert_eq!(mock.kill(pid), Err(denied(Action::CloseClient)));
        assert_eq!(mock.request_close(window), Err(denied(Action::CloseClient)));
        assert!(mock.is_open(pid));
    }

    #[test]
    fn the_preview_starts_with_an_open_client_and_no_windows_features() {
        let mut mock = MockBackend::preview();
        assert_eq!(mock.scan(secs(0)).unwrap().len(), 1);
        assert!(!mock.features().tiling && !mock.features().autostart);
    }
}
