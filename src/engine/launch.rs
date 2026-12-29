//! Launching: taking turns from the queue, getting the lock for each launch, and trying again.

use super::{Engine, SCAN_SOON, find};
use crate::backend::{Backend, LaunchOrder, LaunchRequest, LockStatus, Notice};
use crate::error::{BackendError, ErrorInfo, Recovery};
use crate::instance::{InstanceId, InstanceState, Step};
use crate::util;
use std::time::Duration;
use tracing::{info, warn};

/// How long a launch waits for the lock before it goes ahead or gives up.
const LOCK_PATIENCE: Duration = Duration::from_secs(2);
const LOCK_RETRY: Duration = Duration::from_millis(250);
/// A window that has only just opened may still place itself.
const TILE_AFTER: Duration = Duration::from_secs(1);

/// The launches shown together on the queue page.
#[derive(Default)]
pub(super) struct Batch {
    pub ids: Vec<InstanceId>,
    /// Some of them are still on their way. Held ones don't count.
    pub running: bool,
    tile: bool,
    /// The same wish of held launches, for when they start.
    tile_held: bool,
}

/// The launch that is getting the lock.
pub(super) struct Preparing {
    pub id: InstanceId,
    since: Duration,
    retry_at: Duration,
}

fn launches(n: usize) -> String {
    format!("{n} launch{}", if n == 1 { "" } else { "es" })
}

impl<B: Backend> Engine<B> {
    pub(super) fn order(&mut self, order: LaunchOrder) {
        if order.plans.is_empty() {
            return;
        }
        if order.hold {
            info!("Added {} to the queue", launches(order.plans.len()));
        }
        for plan in order.plans {
            let id = self.add_row(plan, order.stagger, false);
            self.enqueue(id, order.hold);
        }
        if order.hold {
            self.batch.tile_held |= order.tile;
        } else {
            self.batch.tile |= order.tile;
        }
    }

    /// Held launches carry over into the next batch.
    fn forget_last_batch(&mut self) {
        let rows = &self.rows;
        self.batch.ids.retain(|id| {
            rows.iter()
                .any(|row| row.id == *id && row.state == InstanceState::Queued)
        });
        self.batch.tile_held &= !self.batch.ids.is_empty();
    }

    pub(super) fn enqueue(&mut self, id: InstanceId, hold: bool) {
        if !self.batch.running {
            self.forget_last_batch();
        }
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        if !row.step(Step::Enqueue, self.now) {
            return;
        }
        row.adopted = false;
        row.retry_at = None;
        self.queue.push(id, hold);
        if !self.batch.ids.contains(&id) {
            self.batch.ids.push(id);
        }
        self.batch.running |= !hold;
    }

    pub(super) fn start_queue(&mut self) {
        let held = self.queue.held();
        if held > 0 {
            info!("Starting {} from the queue", launches(held));
            self.queue.start();
            if !self.batch.running {
                self.forget_last_batch();
            }
            self.batch.tile |= std::mem::take(&mut self.batch.tile_held);
            self.batch.running = true;
        }
    }

    pub(super) fn cancel_launches(&mut self) {
        let dropped = self.drop_launches();
        if dropped > 0 {
            let text = format!("Cancelled {}", launches(dropped));
            info!("{text}");
            self.notify(Notice::Done(text));
        }
    }

    /// Forgets everything that hasn't started. Returns how many launches that were.
    pub(super) fn drop_launches(&mut self) -> usize {
        self.cancel.lower();
        self.batch.tile = false;
        self.batch.tile_held = false;
        self.tile_at = None;
        let mut dropped = self.queue.cancel();
        dropped.extend(self.preparing.take().map(|next| next.id));
        let mut count = dropped.len();
        for row in &mut self.rows {
            if dropped.contains(&row.id) {
                row.step(Step::Cancel, self.now);
            }
            count += usize::from(row.retry_at.take().is_some());
            if let Some(stop) = &mut row.stop {
                count += usize::from(std::mem::take(&mut stop.relaunch));
            }
        }
        count
    }

    fn has_free_slot(&self) -> bool {
        let used = self
            .rows
            .iter()
            .filter(|row| row.state.holds_launch_slot())
            .count();
        used < self.config.rules.max_concurrent.max(1) as usize
    }

    /// When a launch can move on, unless it is waiting for others to finish first.
    pub(super) fn launch_due(&self) -> Option<Duration> {
        match &self.preparing {
            Some(next) => Some(next.retry_at),
            None if self.has_free_slot() => self.queue.next_due(),
            None => None,
        }
    }

    pub(super) fn advance_launches(&mut self) {
        loop {
            // Starting a client can take a while, so someone may have cancelled meanwhile.
            if self.cancel.is_raised() {
                self.cancel_launches();
            }
            if let Some(next) = self.preparing.take_if(|next| next.retry_at <= self.now) {
                self.prepare(next);
            } else if self.preparing.is_none()
                && self.has_free_slot()
                && let Some(id) = self.queue.take_turn(self.now)
            {
                if let Some(row) = find(&mut self.rows, id)
                    && row.step(Step::PrepareLock, self.now)
                {
                    self.preparing = Some(Preparing {
                        id,
                        since: self.now,
                        retry_at: self.now,
                    });
                }
            } else {
                return;
            }
        }
    }

    fn prepare(&mut self, next: Preparing) {
        let id = next.id;
        self.lock_wanted = true;
        // This also takes the lock. What is open by now can't be what this launch starts.
        self.look();
        let patient = self.now.saturating_sub(next.since) < LOCK_PATIENCE;
        match &self.lock {
            LockStatus::Blocked(_) | LockStatus::Failed(_) if patient => {
                self.preparing = Some(Preparing {
                    retry_at: self.now + LOCK_RETRY,
                    ..next
                });
                return;
            }
            LockStatus::Blocked(_) if !self.client_has_lock() => {
                if let Some(row) = find(&mut self.rows, id) {
                    warn!(
                        instance = id,
                        "Launching {} while another program has the lock. When that program closes, Roblox closes every window but one.",
                        row.label
                    );
                }
            }
            LockStatus::Blocked(info) | LockStatus::Failed(info) => {
                let info = ErrorInfo {
                    recovery: Some(Recovery::Relaunch(id)),
                    ..info.clone()
                };
                self.launch_failed(id, info, false);
                return;
            }
            LockStatus::Held { .. } | LockStatus::Released => {}
        }
        self.spawn(id);
    }

    fn spawn(&mut self, id: InstanceId) {
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        if !row.step(Step::Spawn, self.now) {
            return;
        }
        self.launches += 1;
        row.launch = self.launches;
        row.lost = None;
        let client = &self.config.client;
        let launched = self.backend.launch(LaunchRequest {
            target: &row.plan.target,
            exe: row.plan.exe.as_deref().or(client.exe.as_deref()),
            args: &row.plan.args,
            use_protocol_handler: client.use_protocol_handler,
        });
        match launched {
            Ok(launched) => {
                row.child = launched.pid;
                info!(
                    instance = id,
                    "Launched {} ({})",
                    row.label,
                    row.plan.target.describe()
                );
                self.queue.spawned(self.now, row.delay(&self.config.rules));
                self.scan_within(SCAN_SOON);
            }
            Err(error) => {
                let (error, recovery) = match error {
                    BackendError::ClientMissing if row.plan.exe.is_some() => {
                        (BackendError::ProfilePlayerMissing, Recovery::OpenProfiles)
                    }
                    BackendError::ClientMissing => {
                        self.check_player();
                        // An update that moved it just now has put it somewhere we find it.
                        let recovery = match &self.player {
                            Some(player) if player.is_missing() => Recovery::ChoosePlayer,
                            _ => Recovery::Relaunch(id),
                        };
                        (error, recovery)
                    }
                    _ => (error, Recovery::Relaunch(id)),
                };
                self.launch_failed(id, error.info(Some(recovery)), false);
            }
        }
    }

    /// `passing` problems, such as an update, are worth another try.
    pub(super) fn launch_failed(&mut self, id: InstanceId, info: ErrorInfo, passing: bool) {
        let Some(row) = find(&mut self.rows, id) else {
            return;
        };
        if !row.step(Step::Fail(info.clone()), self.now) {
            return;
        }
        row.child = None;
        row.lost = None;
        let info = self.log_error(Some(id), info);
        if !(passing && self.schedule_retry(id)) {
            self.notify(Notice::Error(info));
        }
    }

    /// Plans another launch if the rules allow it.
    pub(super) fn schedule_retry(&mut self, id: InstanceId) -> bool {
        let rules = &self.config.rules;
        let rule = &rules.auto_restart;
        let Some(row) = find(&mut self.rows, id) else {
            return false;
        };
        if !rule.enabled || row.adopted || row.retries >= rule.max_retries {
            return false;
        }
        let wait = rule.wait(row.delay(rules), row.retries);
        row.retries += 1;
        row.retry_at = Some(self.now + wait);
        info!(
            instance = id,
            "Starting {} again in {}, try {} of {}",
            row.label,
            util::fmt_duration(wait),
            row.retries,
            rule.max_retries
        );
        true
    }

    pub(super) fn queue_retries(&mut self) {
        let due: Vec<InstanceId> = self
            .rows
            .iter()
            .filter(|row| row.retry_at.is_some_and(|at| at <= self.now))
            .map(|row| row.id)
            .collect();
        for id in due {
            self.enqueue(id, false);
        }
    }

    /// Reports on a batch once all of it has started or failed, and arranges its windows.
    pub(super) fn settle_batch(&mut self) {
        if self.batch.running && !self.batch_pending() {
            self.batch.running = false;
            let count = |matches: fn(&InstanceState) -> bool| {
                self.rows
                    .iter()
                    .filter(|row| self.batch.ids.contains(&row.id) && matches(&row.state))
                    .count()
            };
            let failed = count(|state| matches!(state, InstanceState::Failed(_)));
            let started = count(|state| *state == InstanceState::Running);
            let all = started + failed;
            if all > 1 && failed == 0 {
                self.notify(Notice::Done(format!("{all} clients started")));
            } else if all > 1 {
                self.notify(Notice::Warning(format!(
                    "{started} of {all} clients started"
                )));
            }
            if std::mem::take(&mut self.batch.tile) && started > 0 {
                self.tile_at = Some(self.now + TILE_AFTER);
            }
        }
        if self.tile_at.is_some_and(|at| at <= self.now) {
            self.tile_at = None;
            self.tile(self.config.rules.tile_layout);
        }
    }

    fn batch_pending(&self) -> bool {
        self.queue.next_due().is_some()
            || self.rows.iter().any(|row| {
                row.state.holds_launch_slot()
                    || (row.retry_at.is_some() && self.batch.ids.contains(&row.id))
            })
    }
}
