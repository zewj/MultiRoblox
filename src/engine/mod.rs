//! Owns every client: launches them, watches them and closes them.
//!
//! It runs on the worker thread, but only commands and a clock drive it, so tests need neither a
//! thread nor real time.

mod launch;
mod stop;
#[cfg(test)]
mod tests;
mod watch;

use crate::backend::{
    Audit, Backend, InstanceView, LaunchPlan, LockStatus, Notice, PlayerStatus, ProcessInfo, Retry,
    Snapshot, SystemInfo, UiCommand, UiEvent,
};
use crate::config::{Config, LoadNote, Loaded, Rules, TileLayout};
use crate::diagnostics::{self, Facts};
use crate::error::{BackendError, ErrorInfo, Recovery};
use crate::instance::{InstanceId, InstanceState, Step};
use crate::logging::{self, LogRing};
use crate::queue::{CancelFlag, LaunchQueue};
use crate::redact;
use crate::util;
use launch::{Batch, Preparing};
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::time::Duration;
use stop::Stopping;
use tracing::{error, info, warn};
use watch::Lost;

/// After an action that is about to change the process list.
const SCAN_SOON: Duration = Duration::from_millis(400);
/// Dragging a slider sends many changes, which end up in one write.
const SAVE_AFTER: Duration = Duration::from_millis(300);
/// How long the worker may sleep when nothing is planned.
const IDLE: Duration = Duration::from_secs(60 * 60);
const MAX_FINISHED: usize = 50;
const MAX_NOTICES: usize = 20;
const MAX_LABEL: usize = 60;

/// One client, or one that is planned or gone.
struct Row {
    id: InstanceId,
    /// Lowest number no other row uses.
    number: u32,
    label: String,
    state: InstanceState,
    /// When it entered this state.
    since: Duration,
    /// What launching it again opens.
    plan: LaunchPlan,
    /// Found running instead of launched from here.
    adopted: bool,
    /// The delay its order asked for. `None` follows the rules.
    stagger: Option<Duration>,
    /// Counts up with every launch, so the oldest one gets the next new process.
    launch: u64,
    /// The process we started, until a scan sees it.
    child: Option<u32>,
    process: Option<ProcessInfo>,
    /// When its CPU time was last measured, and how much it was.
    sampled: (Duration, Option<Duration>),
    cpu: Option<f32>,
    lost: Option<Lost>,
    stop: Option<Stopping>,
    retries: u32,
    retry_at: Option<Duration>,
}

impl Row {
    /// Moves to the next state. A step that can't follow is a bug, and the row stays as it is.
    fn step(&mut self, step: Step, now: Duration) -> bool {
        match self.state.next(step) {
            Ok(next) => {
                self.state = next;
                self.since = now;
                true
            }
            Err(refused) => {
                error!(instance = self.id, "Internal error: {refused}");
                debug_assert!(false, "{refused}");
                false
            }
        }
    }

    /// How long the launch after this one waits.
    fn delay(&self, rules: &Rules) -> Duration {
        self.stagger
            .unwrap_or(Duration::from_millis(rules.stagger_ms))
    }

    fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(|process| process.pid)
    }

    fn window(&self) -> Option<isize> {
        self.process.as_ref().and_then(|process| process.window)
    }

    fn view(&self, max_retries: u32) -> InstanceView {
        let process = self.process.as_ref();
        InstanceView {
            id: self.id,
            label: self.label.clone(),
            state: self.state.clone(),
            adopted: self.adopted,
            place: (!self.adopted).then(|| self.plan.target.describe()),
            pid: self.pid(),
            path: process.map(|p| p.path.clone()).unwrap_or_default(),
            has_window: self.window().is_some(),
            uptime: process
                .and_then(|p| p.uptime)
                .map(|uptime| Duration::from_secs(uptime.as_secs())),
            memory: process.and_then(|p| p.memory),
            cpu: self.cpu,
            retry: self.retry_at.map(|_| Retry {
                attempt: self.retries,
                of: max_retries,
            }),
        }
    }
}

fn find(rows: &mut [Row], id: InstanceId) -> Option<&mut Row> {
    rows.iter_mut().find(|row| row.id == id)
}

/// An error as one log line, with what to do about it.
fn details(info: &ErrorInfo) -> String {
    format!("{}. {} Code: {}", info.summary, info.cause, info.code)
}

pub struct Engine<B: Backend> {
    backend: B,
    system: SystemInfo,
    config: Config,
    log: LogRing,
    cancel: CancelFlag,
    /// Time since the worker started.
    now: Duration,

    rows: Vec<Row>,
    next_id: InstanceId,

    queue: LaunchQueue,
    batch: Batch,
    launches: u64,
    preparing: Option<Preparing>,
    tile_at: Option<Duration>,

    lock: LockStatus,
    lock_wanted: bool,
    watching: bool,
    next_scan: Option<Duration>,
    scan_error: Option<BackendError>,
    /// A client was open since we last asked to quit.
    seen_client: bool,
    /// Clients whose priority we lowered.
    lowered: HashSet<u32>,
    priority_warned: bool,

    player: Option<PlayerStatus>,
    audit: Option<Audit>,
    last_error: Option<ErrorInfo>,
    unsaved: bool,
    save_at: Option<Duration>,
    /// The settings file couldn't be read, so writing would destroy what is in it.
    settings_locked: Option<ErrorInfo>,

    outbox: VecDeque<UiEvent>,
    sent: Option<Snapshot>,
    log_sent: u64,
}

impl<B: Backend> Engine<B> {
    pub fn new(backend: B, loaded: Loaded, log: LogRing, cancel: CancelFlag) -> Self {
        let system = SystemInfo {
            elevated: backend.is_elevated(),
            features: backend.features(),
        };
        let mut engine = Engine {
            backend,
            system,
            config: loaded.config,
            log,
            cancel,
            now: Duration::ZERO,
            rows: Vec::new(),
            next_id: 1,
            queue: LaunchQueue::default(),
            batch: Batch::default(),
            launches: 0,
            preparing: None,
            tile_at: None,
            lock: LockStatus::Released,
            lock_wanted: true,
            watching: true,
            next_scan: Some(Duration::ZERO),
            scan_error: None,
            seen_client: false,
            lowered: HashSet::new(),
            priority_warned: false,
            player: None,
            audit: None,
            last_error: None,
            unsaved: false,
            save_at: None,
            settings_locked: None,
            outbox: VecDeque::new(),
            sent: None,
            log_sent: 0,
        };
        engine.introduce();
        engine.announce(loaded.note);
        engine
    }

    fn introduce(&mut self) {
        let rights = if self.system.elevated {
            "as administrator"
        } else {
            "with standard rights"
        };
        info!("MultiRoblox {} started {rights}", env!("CARGO_PKG_VERSION"));
        if self.system.features.simulated {
            warn!("Roblox only runs on Windows, so every client here is simulated");
        }
        self.emit(UiEvent::System(self.system));
        self.check_player();

        if !self.system.features.autostart {
            return;
        }
        if self.config.behaviour.start_with_windows {
            // The entry holds a path, which is stale after the program was moved.
            self.apply_autostart();
        } else if self.backend.autostart() {
            self.config.behaviour.start_with_windows = true;
            self.emit(UiEvent::Autostart(true));
        }
    }

    fn announce(&mut self, note: Option<LoadNote>) {
        let name = |path: &Path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        match note {
            None => {}
            Some(LoadNote::Upgraded { backup, .. }) => {
                let text = format!(
                    "Settings moved to the new format. The old file is kept as {}.",
                    name(&backup)
                );
                info!("{text}");
                self.notify(Notice::Done(text));
                self.save_soon();
            }
            Some(LoadNote::Newer { version, backup }) => {
                let text = format!(
                    "These settings are from a newer MultiRoblox (format {version}). A copy is kept as {}.",
                    name(&backup)
                );
                warn!("{text}");
                self.notify(Notice::Warning(text));
            }
            Some(LoadNote::Unreadable { backup }) => {
                let text = format!(
                    "The settings file was damaged, so MultiRoblox started with its defaults. The damaged file is kept as {}.",
                    name(&backup)
                );
                warn!("{text}");
                self.notify(Notice::Warning(text));
                self.save_soon();
            }
            Some(LoadNote::Locked(error)) => {
                let info = error.info(Some(Recovery::OpenLogs));
                let info = ErrorInfo {
                    summary: "Your settings file can't be opened".into(),
                    cause: format!(
                        "{} MultiRoblox uses its defaults and won't save changes until you restart it.",
                        info.cause
                    ),
                    ..info
                };
                self.settings_locked = Some(info.clone());
                self.fail(None, info);
            }
        }
    }

    pub fn handle(&mut self, command: UiCommand, now: Duration) {
        self.now = now;
        match command {
            UiCommand::Launch(order) => self.order(order),
            UiCommand::StartQueue => self.start_queue(),
            UiCommand::CancelQueue => self.cancel_launches(),
            UiCommand::Restart(ids) => self.restart(&ids),
            UiCommand::Stop(ids) => self.stop(&ids),
            UiCommand::KillAll => self.kill_all(),
            UiCommand::Focus(id) => self.focus(id),
            UiCommand::Dismiss(ids) => self.dismiss(&ids),
            UiCommand::Rename(id, label) => self.rename(id, &label),
            UiCommand::Refresh => {
                // Asking again deserves an answer, even if it is the same error.
                self.scan_error = None;
                self.next_scan = Some(self.now);
            }
            UiCommand::SetWatching(on) => self.set_watching(on),
            UiCommand::SetLock(on) => self.set_lock(on),
            UiCommand::Tile(layout) => {
                if !self.tile(layout) {
                    self.notify(Notice::Warning(
                        "No Roblox windows are open to arrange".into(),
                    ));
                }
            }
            UiCommand::Configure(config) => self.configure(*config),
            UiCommand::Export(path) => self.export(&path),
            UiCommand::OpenConfigFolder => {
                if let Err(error) = self.backend.open_config_folder() {
                    self.fail(None, error.info(None));
                }
            }
            UiCommand::Shutdown => self.shutdown(),
        }
    }

    /// Does everything that is due. Afterwards `next_due` is always in the future.
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        if self.cancel.is_raised() {
            self.cancel_launches();
        }
        self.settle_overdue_stops();
        if self.next_scan.is_some_and(|at| at <= now) {
            self.scan();
        }
        self.queue_retries();
        self.advance_launches();
        self.settle_batch();
        if self.save_at.is_some_and(|at| at <= now) {
            self.save();
        }
        self.forget_old_rows();
        self.publish();
    }

    /// When `tick` has something to do next.
    pub fn next_due(&self) -> Duration {
        let rows = self
            .rows
            .iter()
            .flat_map(|row| [row.retry_at, row.stop.as_ref().map(|stop| stop.deadline)]);
        [
            self.next_scan,
            self.launch_due(),
            self.tile_at,
            self.save_at,
        ]
        .into_iter()
        .chain(rows)
        .flatten()
        .min()
        .unwrap_or(self.now + IDLE)
    }

    pub fn next_event(&mut self) -> Option<UiEvent> {
        self.outbox.pop_front()
    }

    /// Returns an event that the channel had no room for.
    pub fn put_back(&mut self, event: UiEvent) {
        self.outbox.push_front(event);
    }

    /// Restores priorities, writes settings that are still waiting and lets go of the lock.
    pub fn shutdown(&mut self) {
        self.restore_priorities();
        if self.unsaved {
            self.save();
        }
        self.backend.release_lock();
        self.lock = LockStatus::Released;
        self.lock_wanted = false;
    }

    /// For steering a simulated system.
    #[cfg(any(test, debug_assertions))]
    pub fn backend(&mut self) -> &mut B {
        &mut self.backend
    }

    /// The report after a single look around, for when nothing else runs.
    pub fn survey(&mut self) -> String {
        self.look();
        let report = self.report();
        self.backend.release_lock();
        report
    }

    /// The redacted diagnostic report.
    pub fn report(&self) -> String {
        let handlers = ["roblox", "roblox-player"]
            .map(|scheme| (scheme, self.backend.protocol_handler(scheme)));
        diagnostics::report(&Facts {
            system: self.system,
            processors: self.backend.logical_processors(),
            config: &self.config,
            player: self.player.as_ref(),
            handlers: &handlers,
            snapshot: &self.snapshot(),
            audit: self.audit.as_ref(),
            log: &self.log.since(0),
        })
    }

    /// An adopted client is running already. Others start out idle.
    fn add_row(
        &mut self,
        plan: LaunchPlan,
        stagger: Option<Duration>,
        adopted: bool,
    ) -> InstanceId {
        let id = self.next_id;
        self.next_id += 1;
        let number = (1..)
            .find(|number| self.rows.iter().all(|row| row.number != *number))
            .unwrap_or(1);
        self.rows.push(Row {
            id,
            number,
            label: plan
                .label
                .clone()
                .unwrap_or_else(|| format!("Roblox #{number}")),
            state: if adopted {
                InstanceState::Running
            } else {
                InstanceState::Idle
            },
            since: self.now,
            plan,
            adopted,
            stagger,
            launch: 0,
            child: None,
            process: None,
            sampled: (self.now, None),
            cpu: None,
            lost: None,
            stop: None,
            retries: 0,
            retry_at: None,
        });
        id
    }

    fn focus(&mut self, id: InstanceId) {
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        let focused = match row.window() {
            Some(window) => self.backend.focus(window),
            None => Err(BackendError::WindowGone),
        };
        if let Err(error) = focused {
            let recovery = (error == BackendError::WindowGone).then_some(Recovery::Refresh);
            self.fail(Some(id), error.info(recovery));
        }
    }

    /// Returns false when there was nothing to arrange.
    fn tile(&mut self, layout: TileLayout) -> bool {
        let mut windows: Vec<(u32, isize)> = self
            .rows
            .iter()
            .filter(|row| row.state == InstanceState::Running)
            .filter_map(|row| Some((row.number, row.window()?)))
            .collect();
        windows.sort_unstable();
        let windows: Vec<isize> = windows.into_iter().map(|(_, window)| window).collect();
        if windows.is_empty() {
            return false;
        }
        match self.backend.tile(&windows, layout) {
            Ok(moved) => info!(
                "Arranged {} ({})",
                util::count(moved, "window"),
                layout.label().to_lowercase()
            ),
            Err(error) => self.fail(None, error.info(None)),
        }
        true
    }

    fn dismiss(&mut self, ids: &[InstanceId]) {
        self.rows
            .retain(|row| !(row.state.is_finished() && ids.contains(&row.id)));
        let rows = &self.rows;
        self.batch
            .ids
            .retain(|id| rows.iter().any(|row| row.id == *id));
    }

    fn forget_old_rows(&mut self) {
        let mut finished: Vec<(Duration, InstanceId)> = self
            .rows
            .iter()
            .filter(|row| row.state.is_finished() && row.retry_at.is_none())
            .map(|row| (row.since, row.id))
            .collect();
        if finished.len() > MAX_FINISHED {
            finished.sort_unstable();
            let excess = finished.len() - MAX_FINISHED;
            let old: Vec<InstanceId> = finished[..excess].iter().map(|(_, id)| *id).collect();
            self.dismiss(&old);
        }
    }

    fn rename(&mut self, id: InstanceId, label: &str) {
        let label: String = label.trim().chars().take(MAX_LABEL).collect();
        if let Some(why) = redact::login_secret(&label) {
            self.notify(Notice::Warning(why.into()));
            return;
        }
        if let Some(row) = find(&mut self.rows, id)
            && !label.is_empty()
            && row.label != label
        {
            info!(instance = id, "Renamed {} to {label}", row.label);
            row.label = label;
        }
    }

    fn configure(&mut self, config: Config) {
        // After a failed save, sending the same settings again is another try.
        if config == self.config && !self.unsaved {
            return;
        }
        let old = std::mem::replace(&mut self.config, config);
        self.save_soon();
        if old.client.exe != self.config.client.exe {
            self.check_player();
        }
        if old.behaviour.start_with_windows != self.config.behaviour.start_with_windows {
            self.apply_autostart();
        }
        if !self.config.rules.auto_restart.enabled {
            for row in &mut self.rows {
                row.retry_at = None;
            }
        }
        if self.config.behaviour.quit_with_roblox && !old.behaviour.quit_with_roblox {
            // Switching it on must not quit because of a client that closed earlier.
            self.seen_client = self.rows.iter().any(|row| row.process.is_some());
        }
        self.number_windows();
        self.adjust_priorities();
    }

    fn check_player(&mut self) {
        let status = self.backend.player(self.config.client.exe.as_deref());
        match &status {
            PlayerStatus::Chosen(path) => info!("Using the player at {}", path.display()),
            PlayerStatus::Found(path) => info!("Found the player at {}", path.display()),
            PlayerStatus::ChosenMissing(path) => warn!(
                "The chosen player is no longer at {}. Pick it again in Settings.",
                path.display()
            ),
            PlayerStatus::HandlerOnly => {
                info!("No player found, so launches go through the roblox:// handler");
            }
            PlayerStatus::Missing => {
                warn!("No player found. Install Roblox, or pick the player in Settings.");
            }
        }
        self.player = Some(status.clone());
        self.emit(UiEvent::Player(status));
    }

    fn apply_autostart(&mut self) {
        let on = self.config.behaviour.start_with_windows;
        if let Err(error) = self.backend.set_autostart(on) {
            let actual = self.backend.autostart();
            self.config.behaviour.start_with_windows = actual;
            self.fail(None, error.info(Some(Recovery::OpenLogs)));
            self.emit(UiEvent::Autostart(actual));
        }
    }

    fn save_soon(&mut self) {
        self.unsaved = true;
        self.save_at.get_or_insert(self.now + SAVE_AFTER);
    }

    fn save(&mut self) {
        self.save_at = None;
        if let Some(info) = self.settings_locked.clone() {
            self.fail(None, info);
            return;
        }
        match self.backend.save_config(&self.config) {
            Ok(()) => {
                self.unsaved = false;
                self.solved(Recovery::SaveSettings);
            }
            Err(error) => self.fail(None, error.info(Some(Recovery::SaveSettings))),
        }
    }

    fn export(&mut self, path: &Path) {
        let text = self.report();
        match self.backend.write_file(path, &text) {
            Ok(()) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                info!("Saved the diagnostic bundle as {name}");
                self.notify(Notice::Done(format!("Saved {name}")));
                self.solved(Recovery::ExportAgain);
            }
            Err(error) => self.fail(None, error.info(Some(Recovery::ExportAgain))),
        }
    }

    /// Logs an error, keeps it for the diagnostics page and shows it.
    fn fail(&mut self, instance: Option<InstanceId>, info: ErrorInfo) {
        let info = self.log_error(instance, info);
        self.notify(Notice::Error(info));
    }

    /// Returns the error with the client's name in front.
    fn log_error(&mut self, instance: Option<InstanceId>, mut info: ErrorInfo) -> ErrorInfo {
        let row = instance.and_then(|id| self.rows.iter().find(|row| row.id == id));
        if let Some(row) = row {
            info.summary = format!("{}: {}", row.label, info.summary);
            error!(instance = row.id, "{}", details(&info));
        } else {
            error!("{}", details(&info));
        }
        self.last_error = Some(info.clone());
        self.share_audit();
        info
    }

    /// Forgets the last error if this is what it asked for.
    fn solved(&mut self, by: Recovery) {
        let asked = |error: &mut ErrorInfo| error.recovery == Some(by);
        if self.last_error.take_if(asked).is_some() {
            self.share_audit();
        }
    }

    /// The last scan's audit with the error of now.
    fn share_audit(&mut self) {
        if let Some(audit) = &mut self.audit {
            audit.last_error.clone_from(&self.last_error);
            let audit = audit.clone();
            self.emit(UiEvent::Audit(Box::new(audit)));
        }
    }

    fn notify(&mut self, notice: Notice) {
        let is_notice = |event: &UiEvent| matches!(event, UiEvent::Notice(_));
        if self.outbox.iter().filter(|event| is_notice(event)).count() >= MAX_NOTICES
            && let Some(oldest) = self.outbox.iter().position(is_notice)
        {
            self.outbox.remove(oldest);
        }
        self.outbox.push_back(UiEvent::Notice(notice));
    }

    /// Queues the latest version of a state. One that is still waiting is out of date.
    fn emit(&mut self, event: UiEvent) {
        let kind = std::mem::discriminant(&event);
        self.outbox
            .retain(|waiting| std::mem::discriminant(waiting) != kind);
        self.outbox.push_back(event);
    }

    fn snapshot(&self) -> Snapshot {
        let max_retries = self.config.rules.auto_restart.max_retries;
        Snapshot {
            instances: self.rows.iter().map(|row| row.view(max_retries)).collect(),
            lock: self.lock.clone(),
            watching: self.watching,
            batch: self.batch.ids.clone(),
            held: self.queue.held(),
        }
    }

    fn publish(&mut self) {
        let snapshot = self.snapshot();
        if self.sent.as_ref() != Some(&snapshot) {
            self.sent = Some(snapshot.clone());
            self.emit(UiEvent::Snapshot(Box::new(snapshot)));
        }

        let lines = self.log.since(self.log_sent);
        let Some(last) = lines.last() else { return };
        self.log_sent = last.seq;
        let waiting = self.outbox.iter_mut().find_map(|event| match event {
            UiEvent::Log(waiting) => Some(waiting),
            _ => None,
        });
        match waiting {
            Some(waiting) => {
                waiting.extend(lines);
                let excess = waiting.len().saturating_sub(logging::CAPACITY);
                waiting.drain(..excess);
            }
            None => self.outbox.push_back(UiEvent::Log(lines)),
        }
    }
}
