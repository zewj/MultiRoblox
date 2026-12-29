//! The bounded channels between the interface and the worker thread.

use crate::backend::{UiCommand, UiEvent};
use crate::queue::CancelFlag;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

const COMMANDS: usize = 64;
const EVENTS: usize = 256;

/// The interface's end. Nothing on it blocks.
pub struct Link {
    commands: SyncSender<UiCommand>,
    events: Receiver<UiEvent>,
    cancel: CancelFlag,
}

/// The worker's end.
pub struct WorkerEnd {
    pub commands: Receiver<UiCommand>,
    pub events: SyncSender<UiEvent>,
    pub cancel: CancelFlag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    #[error("MultiRoblox is still busy with earlier requests")]
    Busy,
    #[error("The part of MultiRoblox that talks to Windows has stopped")]
    Stopped,
}

pub fn channel() -> (Link, WorkerEnd) {
    let (commands, received) = sync_channel(COMMANDS);
    let (events, incoming) = sync_channel(EVENTS);
    let cancel = CancelFlag::default();
    let end = WorkerEnd {
        commands: received,
        events,
        cancel: cancel.clone(),
    };
    let link = Link {
        commands,
        events: incoming,
        cancel,
    };
    (link, end)
}

impl Link {
    pub fn send(&self, command: UiCommand) -> Result<(), SendError> {
        // The worker may be inside a slow Windows call, so a cancel also goes around the channel.
        if matches!(command, UiCommand::CancelQueue | UiCommand::KillAll) {
            self.cancel.raise();
        }
        self.commands
            .try_send(command)
            .map_err(|error| match error {
                TrySendError::Full(_) => SendError::Busy,
                TrySendError::Disconnected(_) => SendError::Stopped,
            })
    }

    pub fn next_event(&self) -> Option<UiEvent> {
        self.events.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_channel_is_reported_instead_of_blocking() {
        let (link, end) = channel();
        for _ in 0..COMMANDS {
            assert_eq!(link.send(UiCommand::Refresh), Ok(()));
        }
        assert_eq!(link.send(UiCommand::Refresh), Err(SendError::Busy));
        drop(end);
        assert_eq!(link.send(UiCommand::Refresh), Err(SendError::Stopped));
    }

    #[test]
    fn cancelling_reaches_a_busy_worker_at_once() {
        let (link, end) = channel();
        link.send(UiCommand::StartQueue).unwrap();
        assert!(!end.cancel.is_raised());
        link.send(UiCommand::CancelQueue).unwrap();
        assert!(end.cancel.is_raised());
    }
}
