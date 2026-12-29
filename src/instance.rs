//! The states one Roblox client moves through, and the only steps allowed between them.

use crate::error::{ErrorInfo, exit_code};

pub type InstanceId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitCause {
    /// Closed by itself or from its own window.
    Closed,
    /// Closed from MultiRoblox.
    Stopped,
    /// Ended by force after it ignored the close request.
    Forced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    /// `None` when Windows didn't let us read it.
    pub code: Option<u32>,
    pub cause: ExitCause,
}

impl ExitInfo {
    pub fn crashed(&self) -> bool {
        self.cause == ExitCause::Closed && self.code.is_some_and(|code| code != 0)
    }

    pub fn describe(&self) -> String {
        let how = match self.cause {
            ExitCause::Closed if self.crashed() => "Closed unexpectedly",
            ExitCause::Closed => "Closed",
            ExitCause::Stopped => "Closed from MultiRoblox",
            ExitCause::Forced => "Ended by force",
        };
        match self.code {
            Some(code) => format!("{how}, exit code {}", exit_code(code)),
            None => how.to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstanceState {
    /// Never started, or its launch was cancelled.
    Idle,
    Queued,
    PreparingLock,
    Spawning,
    Running,
    Stopping,
    Exited(ExitInfo),
    Failed(ErrorInfo),
}

/// Something that happened to a client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Enqueue,
    Cancel,
    PrepareLock,
    Spawn,
    Appear,
    Stop,
    /// Windows wouldn't let us close it, so it is still running.
    StopRefused,
    Exit(ExitInfo),
    Fail(ErrorInfo),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{step:?} can't follow {from:?}")]
pub struct InvalidStep {
    /// The state's label. The whole state would make every `Result` here large.
    pub from: &'static str,
    pub step: Step,
}

impl InstanceState {
    pub fn next(&self, step: Step) -> Result<InstanceState, InvalidStep> {
        use InstanceState::{
            Exited, Failed, Idle, PreparingLock, Queued, Running, Spawning, Stopping,
        };
        Ok(match (self, step) {
            (Idle | Exited(_) | Failed(_), Step::Enqueue) => Queued,
            (Queued | PreparingLock, Step::Cancel) => Idle,
            (Queued, Step::PrepareLock) => PreparingLock,
            (PreparingLock, Step::Spawn) => Spawning,
            (Spawning, Step::Appear) => Running,
            (Spawning | Running, Step::Stop) => Stopping,
            (Stopping, Step::StopRefused) => Running,
            (Spawning | Running | Stopping, Step::Exit(info)) => Exited(info),
            (PreparingLock | Spawning, Step::Fail(error)) => Failed(error),
            (from, step) => {
                return Err(InvalidStep {
                    from: from.label(),
                    step,
                });
            }
        })
    }

    pub fn label(&self) -> &'static str {
        match self {
            InstanceState::Idle => "Not started",
            InstanceState::Queued => "Queued",
            InstanceState::PreparingLock => "Preparing lock",
            InstanceState::Spawning => "Starting",
            InstanceState::Running => "Running",
            InstanceState::Stopping => "Stopping",
            InstanceState::Exited(_) => "Exited",
            InstanceState::Failed(_) => "Failed",
        }
    }

    /// Waiting to start, or starting now.
    pub fn is_launching(&self) -> bool {
        matches!(
            self,
            InstanceState::Queued | InstanceState::PreparingLock | InstanceState::Spawning
        )
    }

    /// In the launch queue, with nothing opened yet.
    pub fn is_waiting(&self) -> bool {
        matches!(self, InstanceState::Queued | InstanceState::PreparingLock)
    }

    /// Taking up one of the concurrent launch slots.
    pub fn holds_launch_slot(&self) -> bool {
        matches!(self, InstanceState::PreparingLock | InstanceState::Spawning)
    }

    /// There may be a process behind it that can be closed.
    pub fn can_stop(&self) -> bool {
        matches!(self, InstanceState::Spawning | InstanceState::Running)
    }

    /// Nothing is running for it, so it can be launched or removed from the list.
    pub fn is_finished(&self) -> bool {
        matches!(
            self,
            InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::BackendError;

    fn error() -> ErrorInfo {
        BackendError::NoWindow { seconds: 60 }.info(None)
    }

    const CLOSED: ExitInfo = ExitInfo {
        code: Some(0),
        cause: ExitCause::Closed,
    };

    fn walk(steps: &[Step]) -> InstanceState {
        steps.iter().fold(InstanceState::Idle, |state, step| {
            state.next(step.clone()).unwrap()
        })
    }

    #[test]
    fn a_launch_runs_and_exits() {
        let start = [Step::Enqueue, Step::PrepareLock, Step::Spawn, Step::Appear];
        assert_eq!(walk(&start), InstanceState::Running);
        let running = walk(&start);
        assert_eq!(
            running.next(Step::Exit(CLOSED)),
            Ok(InstanceState::Exited(CLOSED))
        );
        let stopping = running.next(Step::Stop).unwrap();
        assert_eq!(stopping, InstanceState::Stopping);
        assert_eq!(stopping.next(Step::StopRefused), Ok(InstanceState::Running));
        assert_eq!(
            stopping.next(Step::Exit(CLOSED)),
            Ok(InstanceState::Exited(CLOSED))
        );
    }

    #[test]
    fn finished_clients_can_be_launched_again() {
        for state in [
            InstanceState::Idle,
            InstanceState::Exited(CLOSED),
            InstanceState::Failed(error()),
        ] {
            assert!(state.is_finished());
            assert_eq!(state.next(Step::Enqueue), Ok(InstanceState::Queued));
        }
    }

    #[test]
    fn cancelling_only_affects_launches_that_havent_spawned() {
        assert_eq!(walk(&[Step::Enqueue, Step::Cancel]), InstanceState::Idle);
        assert_eq!(
            walk(&[Step::Enqueue, Step::PrepareLock, Step::Cancel]),
            InstanceState::Idle
        );
        for state in [
            InstanceState::Spawning,
            InstanceState::Running,
            InstanceState::Stopping,
        ] {
            assert!(state.next(Step::Cancel).is_err(), "{state:?}");
        }
    }

    #[test]
    fn impossible_steps_are_refused() {
        let refused = [
            (InstanceState::Idle, Step::Spawn),
            (InstanceState::Idle, Step::Exit(CLOSED)),
            (InstanceState::Queued, Step::Spawn),
            (InstanceState::Queued, Step::Fail(error())),
            (InstanceState::Running, Step::Enqueue),
            (InstanceState::Running, Step::Fail(error())),
            (InstanceState::Stopping, Step::Stop),
            (InstanceState::Exited(CLOSED), Step::Stop),
            (InstanceState::Failed(error()), Step::Appear),
        ];
        for (from, step) in refused {
            let err = from.next(step.clone()).unwrap_err();
            assert_eq!((err.from, err.step), (from.label(), step));
        }
    }

    #[test]
    fn exits_say_what_happened() {
        assert_eq!(CLOSED.describe(), "Closed, exit code 0");
        let crash = ExitInfo {
            code: Some(0xC000_0005),
            cause: ExitCause::Closed,
        };
        assert!(crash.crashed());
        assert_eq!(
            crash.describe(),
            "Closed unexpectedly, exit code 0xC0000005"
        );
        let forced = ExitInfo {
            code: Some(1),
            cause: ExitCause::Forced,
        };
        assert!(!forced.crashed(), "we ended it ourselves");
        let unknown = ExitInfo {
            code: None,
            cause: ExitCause::Stopped,
        };
        assert_eq!(unknown.describe(), "Closed from MultiRoblox");
    }
}
