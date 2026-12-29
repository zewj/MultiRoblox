//! How far a batch of launches is.

use crate::backend::InstanceView;
use crate::instance::InstanceState;
use crate::rows::Row;
use crate::theme::Tone;
use crate::util;

/// Where a client is, seen from the whole batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Running,
    Failed,
    Exited,
    NotStarted,
    Starting,
    Queued,
    /// It failed or crashed, and is started again by itself.
    Retrying,
}

impl Phase {
    const ALL: [Phase; 7] = [
        Phase::Running,
        Phase::Failed,
        Phase::Exited,
        Phase::NotStarted,
        Phase::Starting,
        Phase::Queued,
        Phase::Retrying,
    ];

    pub fn of(client: &InstanceView) -> Self {
        match client.state {
            _ if client.retry.is_some() => Phase::Retrying,
            InstanceState::Queued => Phase::Queued,
            InstanceState::PreparingLock | InstanceState::Spawning => Phase::Starting,
            InstanceState::Running | InstanceState::Stopping => Phase::Running,
            InstanceState::Exited(_) => Phase::Exited,
            InstanceState::Failed(_) => Phase::Failed,
            InstanceState::Idle => Phase::NotStarted,
        }
    }

    fn is_done(self) -> bool {
        match self {
            Phase::Running | Phase::Failed | Phase::Exited | Phase::NotStarted => true,
            Phase::Starting | Phase::Queued | Phase::Retrying => false,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Phase::Running => "running",
            Phase::Failed => "failed",
            Phase::Exited => "exited",
            Phase::NotStarted => "not started",
            Phase::Starting => "starting",
            Phase::Queued => "queued",
            Phase::Retrying => "to try again",
        }
    }

    /// `None` until its turn has come.
    pub fn tone(self) -> Option<Tone> {
        match self {
            Phase::Running => Some(Tone::Running),
            Phase::Failed => Some(Tone::Failed),
            Phase::Exited | Phase::NotStarted => Some(Tone::Stopped),
            Phase::Starting => Some(Tone::Launching),
            Phase::Queued | Phase::Retrying => None,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Progress([usize; Phase::ALL.len()]);

impl Progress {
    pub fn of(clients: &[&Row]) -> Self {
        let mut counts = Self::default();
        for client in clients {
            counts.0[Phase::of(&client.view) as usize] += 1;
        }
        counts
    }

    fn count(&self, phase: Phase) -> usize {
        self.0[phase as usize]
    }

    pub fn total(&self) -> usize {
        self.0.iter().sum()
    }

    pub fn done(&self) -> usize {
        self.parts()
            .filter(|(phase, _)| phase.is_done())
            .map(|(_, count)| count)
            .sum()
    }

    pub fn is_over(&self) -> bool {
        self.done() == self.total()
    }

    /// Every phase that has clients in it.
    pub fn parts(&self) -> impl Iterator<Item = (Phase, usize)> {
        Phase::ALL
            .into_iter()
            .map(|phase| (phase, self.count(phase)))
            .filter(|(_, count)| *count > 0)
    }

    pub fn headline(&self, held: usize) -> String {
        let total = self.total();
        if self.is_over() {
            let started = self.count(Phase::Running) + self.count(Phase::Exited);
            format!("{started} of {} started", util::count(total, "client"))
        } else if held == total {
            format!("{} ready to start", util::count(total, "client"))
        } else {
            format!("{} of {total} done", self.done())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{WIDE, open};
    use crate::scenes;
    use crate::state::Ui;

    fn progress(setup: fn(&mut Ui)) -> (Progress, String) {
        let (mut rt, _end) = open(WIDE, setup);
        let mut seen = None;
        rt.update(|s, _| {
            let progress = Progress::of(&s.rows.all().iter().collect::<Vec<_>>());
            let headline = progress.headline(s.held);
            seen = Some((progress, headline));
        });
        seen.unwrap()
    }

    #[test]
    fn progress_counts_every_client_once() {
        let (mixed, headline) = progress(scenes::queue_retrying);
        assert_eq!(
            mixed.parts().collect::<Vec<_>>(),
            [
                (Phase::Running, 1),
                (Phase::Starting, 1),
                (Phase::Queued, 2),
                (Phase::Retrying, 1),
            ]
        );
        assert_eq!((mixed.done(), mixed.total()), (1, 5));
        assert_eq!(headline, "1 of 5 done");

        let (finished, headline) = progress(scenes::queue_finished);
        assert_eq!((finished.done(), finished.total()), (5, 5));
        assert_eq!(headline, "3 of 5 clients started");
        assert_eq!(progress(scenes::queue_held).1, "4 clients ready to start");
    }
}
