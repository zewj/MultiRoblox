//! Stopping: asking clients to close, ending the ones that don't, and starting them again.

use super::{Engine, SCAN_SOON, find};
use crate::backend::{Backend, Notice};
use crate::error::{BackendError, ErrorInfo, Recovery};
use crate::instance::{ExitCause, ExitInfo, InstanceId, InstanceState, Step};
use crate::util;
use std::time::Duration;
use tracing::{info, warn};

/// For a process to end after it was killed, or to show up so it can be.
const END_PATIENCE: Duration = Duration::from_secs(10);
/// A client that ran this long earns its automatic restarts back.
const PROVEN: Duration = Duration::from_secs(10 * 60);

pub(super) struct Stopping {
    pub deadline: Duration,
    /// Its process was killed.
    pub forced: bool,
    /// Launch it again once it has closed.
    pub relaunch: bool,
}

impl<B: Backend> Engine<B> {
    pub(super) fn stop(&mut self, ids: &[InstanceId]) {
        for &id in ids {
            let Some(row) = find(&mut self.rows, id) else {
                continue;
            };
            match row.state {
                InstanceState::Queued | InstanceState::PreparingLock => {
                    self.queue.remove(id);
                    self.preparing.take_if(|next| next.id == id);
                    row.step(Step::Cancel, self.now);
                    info!(instance = id, "Took {} off the queue", row.label);
                }
                InstanceState::Spawning | InstanceState::Running => self.close(id, false),
                InstanceState::Stopping => {
                    if let Some(stop) = &mut row.stop {
                        stop.relaunch = false;
                    }
                }
                InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => {
                    if row.retry_at.take().is_some() {
                        info!(instance = id, "{} won't be started again", row.label);
                    }
                }
            }
        }
    }

    pub(super) fn restart(&mut self, ids: &[InstanceId]) {
        for &id in ids {
            let Some(row) = find(&mut self.rows, id) else {
                continue;
            };
            row.retries = 0;
            match row.state {
                InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => {
                    self.enqueue(id, false);
                }
                InstanceState::Spawning | InstanceState::Running => self.close(id, true),
                InstanceState::Stopping => {
                    if let Some(stop) = &mut row.stop {
                        stop.relaunch = true;
                    }
                }
                InstanceState::Queued | InstanceState::PreparingLock => {}
            }
        }
    }

    fn close(&mut self, id: InstanceId, relaunch: bool) {
        let timeout = Duration::from_millis(self.config.rules.stop_timeout_ms);
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        if !row.step(Step::Stop, self.now) {
            return;
        }
        row.stop = Some(Stopping {
            deadline: self.now + timeout,
            forced: false,
            relaunch,
        });
        let asked = match row.window() {
            Some(window) if !timeout.is_zero() => self.backend.request_close(window),
            _ => Err(BackendError::WindowGone),
        };
        match asked {
            Ok(()) => {
                info!(instance = id, "Asked {} to close", row.label);
                self.scan_within(SCAN_SOON);
            }
            Err(BackendError::WindowGone) => self.end(id),
            Err(error) => {
                let info = self.stop_refused(id, &error);
                self.notify(Notice::Error(info));
            }
        }
    }

    /// Kills the process of a row that is stopping, and shows it if that fails.
    pub(super) fn end(&mut self, id: InstanceId) {
        if let Err(info) = self.try_end(id) {
            self.notify(Notice::Error(info));
        }
    }

    fn try_end(&mut self, id: InstanceId) -> Result<(), ErrorInfo> {
        let Some(row) = find(&mut self.rows, id) else {
            return Ok(());
        };
        let pid = row.pid();
        let Some(stop) = &mut row.stop else {
            return Ok(());
        };
        if let Some(lost) = &row.lost {
            // It closed by itself, and what opens next may be someone else's.
            let exit = ExitInfo {
                code: lost.code,
                cause: ExitCause::Stopped,
            };
            self.exited(id, exit);
            return Ok(());
        }
        stop.deadline = self.now + END_PATIENCE;
        // Without a process the launch is still on its way, and it is ended when it shows up.
        let Some(pid) = pid else { return Ok(()) };
        match self.backend.kill(pid) {
            Ok(()) => stop.forced = true,
            Err(BackendError::ProcessGone) => {}
            Err(error) => return Err(self.stop_refused(id, &error)),
        }
        self.scan_within(SCAN_SOON);
        Ok(())
    }

    fn stop_refused(&mut self, id: InstanceId, error: &BackendError) -> ErrorInfo {
        if let Some(row) = find(&mut self.rows, id) {
            row.stop = None;
            row.step(Step::StopRefused, self.now);
        }
        self.log_error(Some(id), error.info(Some(Recovery::Stop(id))))
    }

    pub(super) fn settle_overdue_stops(&mut self) {
        let overdue: Vec<(InstanceId, bool)> = self
            .rows
            .iter()
            .filter_map(|row| Some((row.id, row.stop.as_ref()?)))
            .filter(|(_, stop)| stop.deadline <= self.now)
            .map(|(id, stop)| (id, stop.forced))
            .collect();
        for (id, forced) in overdue {
            let Some(row) = find(&mut self.rows, id) else {
                continue;
            };
            if row.process.is_none() {
                let never_came = ExitInfo {
                    code: None,
                    cause: ExitCause::Stopped,
                };
                self.exited(id, never_came);
            } else if forced {
                let info = self.stop_refused(id, &BackendError::StillRunning);
                self.notify(Notice::Error(info));
            } else {
                warn!(
                    instance = id,
                    "{} didn't close in time, so it is ended by force", row.label
                );
                self.end(id);
            }
        }
    }

    pub(super) fn kill_all(&mut self) {
        info!("Ending every client");
        // One may have opened since the last scan, or crashed and be about to start again.
        self.scan();
        self.drop_launches();
        let mut refused = Vec::new();
        for at in 0..self.rows.len() {
            let row = &mut self.rows[at];
            match &row.stop {
                Some(stop) if stop.forced => continue,
                Some(_) => {}
                None if row.state.can_stop() => {
                    row.step(Step::Stop, self.now);
                    row.stop = Some(Stopping {
                        deadline: self.now,
                        forced: false,
                        relaunch: false,
                    });
                }
                None => continue,
            }
            let id = row.id;
            refused.extend(self.try_end(id).err());
        }
        let count = refused.len();
        if let Some(mut info) = refused.into_iter().next() {
            if count > 1 {
                info.summary = format!("{} couldn't be closed", util::count(count, "client"));
            }
            self.notify(Notice::Error(info));
        }
    }

    /// The process behind a row is gone.
    pub(super) fn exited(&mut self, id: InstanceId, exit: ExitInfo) {
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        if row.state == InstanceState::Running && self.now.saturating_sub(row.since) >= PROVEN {
            row.retries = 0;
        }
        let relaunch = row.stop.take().is_some_and(|stop| stop.relaunch);
        row.child = None;
        row.lost = None;
        if !row.step(Step::Exit(exit), self.now) {
            return;
        }
        let (label, tries) = (row.label.clone(), row.retries);
        if !exit.crashed() {
            info!(instance = id, "{label}: {}", exit.describe());
            if relaunch {
                self.enqueue(id, false);
            }
            return;
        }
        warn!(instance = id, "{label}: {}", exit.describe());
        if !self.schedule_retry(id) && tries > 0 {
            let text = format!(
                "{label} keeps closing, so it isn't started again after {}",
                util::count(tries as usize, "restart")
            );
            warn!(instance = id, "{text}");
            self.notify(Notice::Warning(text));
        }
    }
}
