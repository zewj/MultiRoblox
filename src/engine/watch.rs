//! Watching: matching running processes to rows, holding the lock, and tending open windows.

use super::{Engine, Row, details, find};
use crate::backend::{
    Audit, Backend, LaunchPlan, LockStatus, Notice, Priority, ProcessInfo, UiEvent,
};
use crate::error::{BackendError, ERROR_ACCESS_DENIED, Recovery};
use crate::instance::{ExitCause, ExitInfo, InstanceId, InstanceState, Step};
use chrono::Local;
use std::cmp::Reverse;
use std::time::{Duration, Instant};
use tracing::{info, warn};

const SCAN_EVERY: Duration = Duration::from_millis(1000);
/// While something is starting or stopping.
const SCAN_BUSY: Duration = Duration::from_millis(400);
/// A client that isn't there by then isn't coming.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(60);
/// Updaters end before the client they start shows up.
const HANDOVER: Duration = Duration::from_secs(10);
/// Windows counts CPU time in steps of 16 ms, which distorts anything shorter.
const SHORTEST_SAMPLE: Duration = Duration::from_millis(250);
/// The title every client gives its window.
const TITLE: &str = "Roblox";

/// A launch whose process ended before a window opened.
pub(super) struct Lost {
    at: Duration,
    pub code: Option<u32>,
}

impl Row {
    fn update(&mut self, fresh: ProcessInfo, now: Duration, processors: u32) {
        let (at, before) = self.sampled;
        let wall = now.saturating_sub(at);
        if wall >= SHORTEST_SAMPLE {
            self.cpu = before.zip(fresh.cpu_time).map(|(before, after)| {
                let busy = after.saturating_sub(before).as_secs_f32();
                (busy / wall.as_secs_f32() / processors.max(1) as f32 * 100.0).clamp(0.0, 100.0)
            });
            self.sampled = (now, fresh.cpu_time);
        }
        self.process = Some(fresh);
    }

    pub(super) fn waits_for_process(&self) -> bool {
        self.process.is_none()
            && matches!(
                self.state,
                InstanceState::Spawning | InstanceState::Stopping
            )
    }

    fn waits_for(&self, pid: u32) -> bool {
        self.waits_for_process() && self.child == Some(pid)
    }
}

impl<B: Backend> Engine<B> {
    pub(super) fn scan(&mut self) {
        self.look();
        self.number_windows();
        self.adjust_priorities();
        self.quit_with_last_client();

        let busy = self
            .rows
            .iter()
            .any(|row| matches!(row.state, InstanceState::Spawning | InstanceState::Stopping));
        self.next_scan = if busy {
            Some(self.now + SCAN_BUSY)
        } else {
            self.watching.then_some(self.now + SCAN_EVERY)
        };
    }

    /// Finds out what is open and who has the lock, and leaves the clients as they are.
    pub(super) fn look(&mut self) {
        let started = Instant::now();
        let found = self.backend.scan(self.now);
        let scan_took = started.elapsed();
        match found {
            Ok(found) => {
                self.scan_error = None;
                self.solved(Recovery::Refresh);
                self.reconcile(found);
            }
            // The same failure every second is worth one notice.
            Err(error) if self.scan_error.as_ref() == Some(&error) => {}
            Err(error) => {
                self.fail(None, error.info(Some(Recovery::Refresh)));
                self.scan_error = Some(error);
            }
        }
        self.settle_spawning();
        if self.lock_wanted {
            self.take_lock();
        }

        let pids = |adopted: bool| {
            let rows = self.rows.iter().filter(|row| row.adopted == adopted);
            rows.filter_map(Row::pid).collect()
        };
        self.audit = Some(Audit {
            scanned_at: Local::now(),
            scan_took,
            launched: pids(false),
            adopted: pids(true),
            last_error: None,
        });
        self.share_audit();
    }

    /// Scans no later than this, even while paused.
    pub(super) fn scan_within(&mut self, wait: Duration) {
        let at = self.now + wait;
        self.next_scan = Some(self.next_scan.map_or(at, |next| next.min(at)));
    }

    pub(super) fn set_watching(&mut self, on: bool) {
        if on == self.watching {
            return;
        }
        self.watching = on;
        if on {
            info!("Watching for clients again");
            self.next_scan = Some(self.now);
        } else {
            info!("Paused watching. Refresh still works.");
        }
    }

    fn reconcile(&mut self, mut found: Vec<ProcessInfo>) {
        let processors = self.backend.logical_processors();
        let mut ended = Vec::new();
        for row in &mut self.rows {
            let Some(known) = &row.process else { continue };
            // The backend holds a handle to it, so Windows can't reuse its id before a scan misses it.
            match found.iter().position(|fresh| fresh.pid == known.pid) {
                Some(at) => row.update(found.swap_remove(at), self.now, processors),
                None => ended.push(row.id),
            }
        }
        for id in ended {
            self.process_ended(id);
        }

        // Launches that know their process take it before the others share what is left.
        found.sort_by_key(|process| (Reverse(process.uptime), process.pid));
        found.sort_by_key(|process| !self.rows.iter().any(|row| row.waits_for(process.pid)));
        for process in found {
            let owner = self
                .rows
                .iter()
                .find(|row| row.waits_for(process.pid))
                .or_else(|| {
                    // One that lost its process may get another from an updater, but only after
                    // the launches that haven't seen theirs yet.
                    let waiting = self.rows.iter().filter(|row| row.waits_for_process());
                    waiting.min_by_key(|row| (row.lost.is_some(), row.launch))
                })
                .map(|row| row.id);
            self.welcome(owner, process);
        }

        for row in &mut self.rows {
            if row.state == InstanceState::Spawning
                && let Some(pid) = row.child
                && let Some(code) = self.backend.exit_code(pid)
            {
                row.child = None;
                row.lost = Some(Lost {
                    at: self.now,
                    code: Some(code),
                });
            }
        }
    }

    /// Gives a new process to the launch that was waiting for it, or adopts it.
    fn welcome(&mut self, owner: Option<InstanceId>, process: ProcessInfo) {
        let id = owner.unwrap_or_else(|| self.add_row(LaunchPlan::default(), None, true));
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        if owner.is_none() {
            info!(
                instance = id,
                "{} was opened outside MultiRoblox (PID {})", row.label, process.pid
            );
        }
        row.sampled = (self.now, process.cpu_time);
        row.process = Some(process);
        row.child = None;
        row.lost = None;
        if row.state == InstanceState::Stopping {
            self.end(id);
        }
    }

    fn process_ended(&mut self, id: InstanceId) {
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        let Some(process) = row.process.take() else {
            return;
        };
        row.cpu = None;
        let code = self.backend.exit_code(process.pid);
        if row.state == InstanceState::Spawning {
            row.lost = Some(Lost { at: self.now, code });
            return;
        }
        let cause = match &row.stop {
            Some(stop) if stop.forced => ExitCause::Forced,
            Some(_) => ExitCause::Stopped,
            None => ExitCause::Closed,
        };
        self.exited(id, ExitInfo { code, cause });
    }

    fn settle_spawning(&mut self) {
        let mut failed = Vec::new();
        for row in &mut self.rows {
            if row.state != InstanceState::Spawning {
                continue;
            }
            let timed_out = self.now.saturating_sub(row.since) >= LAUNCH_TIMEOUT;
            match (&row.process, &row.lost) {
                (Some(process), _) if process.window.is_some() || timed_out => {
                    info!(
                        instance = row.id,
                        "{} is running (PID {})", row.label, process.pid
                    );
                    row.step(Step::Appear, self.now);
                }
                (Some(_), _) => {}
                (None, Some(lost)) => {
                    if self.now.saturating_sub(lost.at) >= HANDOVER {
                        failed.push((row.id, BackendError::ClosedEarly { code: lost.code }));
                    }
                }
                (None, None) => {
                    if timed_out {
                        let seconds = LAUNCH_TIMEOUT.as_secs();
                        failed.push((row.id, BackendError::NoWindow { seconds }));
                    }
                }
            }
        }
        for (id, error) in failed {
            self.launch_failed(id, error.info(Some(Recovery::Relaunch(id))), true);
        }
    }

    pub(super) fn take_lock(&mut self) {
        if matches!(self.lock, LockStatus::Held { .. }) {
            return;
        }
        let recovery = Some(Recovery::TakeLock);
        let status = match self.backend.acquire_lock() {
            Ok(()) => LockStatus::Held {
                since: Local::now(),
            },
            Err(BackendError::LockHeldElsewhere) if self.client_has_lock() => {
                LockStatus::Blocked(BackendError::LockHeldByRoblox.info(recovery))
            }
            Err(
                error @ (BackendError::LockHeldElsewhere
                | BackendError::LockHeldByRoblox
                | BackendError::Os {
                    code: ERROR_ACCESS_DENIED,
                    ..
                }),
            ) => LockStatus::Blocked(error.info(recovery)),
            Err(error) => LockStatus::Failed(error.info(recovery)),
        };
        if status == self.lock {
            return;
        }
        match &status {
            LockStatus::Held { .. } => info!(
                "Holding the Roblox single-instance lock. Every launch now opens its own window."
            ),
            LockStatus::Blocked(info) => warn!("{}", details(info)),
            LockStatus::Failed(info) => {
                self.log_error(None, info.clone());
            }
            LockStatus::Released => {}
        }
        self.lock = status;
    }

    pub(super) fn set_lock(&mut self, on: bool) {
        self.lock_wanted = on;
        if on {
            self.take_lock();
            if let LockStatus::Blocked(info) | LockStatus::Failed(info) = self.lock.clone() {
                self.notify(Notice::Error(info));
            }
        } else if self.lock != LockStatus::Released {
            self.backend.release_lock();
            self.lock = LockStatus::Released;
            if self.client_open() {
                info!(
                    "Released the Roblox lock. An open client has it now and keeps it until every client is closed."
                );
            } else {
                info!("Released the Roblox lock. The next launch takes it back.");
            }
        }
    }

    /// Whether an open client has the lock. It would close itself for the next one that starts.
    pub(super) fn client_has_lock(&self) -> bool {
        match self.backend.lock_owner() {
            Some(owner) => self.rows.iter().any(|row| row.pid() == Some(owner)),
            None => self.client_open(),
        }
    }

    /// Open clients ask for the lock four times a second, so a free one is theirs at once.
    fn client_open(&self) -> bool {
        self.rows.iter().any(|row| row.process.is_some())
    }

    /// Names the windows "Roblox #1" and so on, or gives them their own name back.
    pub(super) fn number_windows(&mut self) {
        for row in &mut self.rows {
            let Some(process) = &mut row.process else {
                continue;
            };
            let Some(window) = process.window else {
                continue;
            };
            // Another tool may have named the window, and that name stays.
            if process.title != TITLE && !process.title.starts_with("Roblox #") {
                continue;
            }
            let title = if self.config.behavior.number_windows {
                format!("{TITLE} #{}", row.number)
            } else {
                TITLE.to_owned()
            };
            if process.title != title {
                self.backend.set_title(window, &title);
                process.title = title;
            }
        }
    }

    /// Slows down the clients behind the one in front, and restores each when it comes forward.
    pub(super) fn adjust_priorities(&mut self) {
        let is_open = |pid: u32| self.rows.iter().any(|row| row.pid() == Some(pid));
        self.lowered.retain(|pid| is_open(*pid));
        if !self.config.behavior.lower_background_priority {
            self.restore_priorities();
            return;
        }
        let Some(front) = self.backend.foreground_pid().filter(|pid| is_open(*pid)) else {
            return;
        };
        for row in &self.rows {
            let Some(pid) = row.pid() else { continue };
            let lower = pid != front;
            if lower == self.lowered.contains(&pid) {
                continue;
            }
            let priority = if lower {
                Priority::BelowNormal
            } else {
                Priority::Normal
            };
            match self.backend.set_priority(pid, priority) {
                Ok(()) if lower => {
                    self.lowered.insert(pid);
                }
                Ok(()) => {
                    self.lowered.remove(&pid);
                }
                Err(error) if !self.priority_warned => {
                    self.priority_warned = true;
                    warn!(
                        instance = row.id,
                        "{}: {}",
                        row.label,
                        details(&error.info(None))
                    );
                }
                Err(_) => {}
            }
        }
    }

    pub(super) fn restore_priorities(&mut self) {
        for pid in self.lowered.drain() {
            if let Err(error) = self.backend.set_priority(pid, Priority::Normal)
                && error != BackendError::ProcessGone
            {
                warn!("{} (PID {pid})", details(&error.info(None)));
            }
        }
    }

    fn quit_with_last_client(&mut self) {
        if self.rows.iter().any(|row| row.process.is_some()) {
            self.seen_client = true;
            return;
        }
        let more_to_come = self.rows.iter().any(|row| {
            row.state.is_launching()
                || row.state == InstanceState::Stopping
                || row.retry_at.is_some()
        });
        if self.seen_client && self.config.behavior.quit_with_roblox && !more_to_come {
            self.seen_client = false;
            info!("The last client closed, so MultiRoblox quits as set in Settings");
            self.emit(UiEvent::QuitRequested);
        }
    }
}
