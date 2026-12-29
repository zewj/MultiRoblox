//! The bounded channels between the interface and the worker thread, and that thread.

use crate::backend::{Backend, UiCommand, UiEvent};
use crate::config::Loaded;
use crate::engine::Engine;
use crate::logging::LogRing;
use crate::queue::CancelFlag;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

const COMMANDS: usize = 64;
const EVENTS: usize = 256;
/// How soon to try again when the interface hasn't made room for more events.
const FULL_RETRY: Duration = Duration::from_millis(50);

/// The interface's end.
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
        if matches!(
            command,
            UiCommand::CancelQueue | UiCommand::KillAll | UiCommand::Shutdown
        ) {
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

    /// The only call here that blocks, for at most `limit`.
    pub fn wait_for_event(&self, limit: Duration) -> Option<UiEvent> {
        self.events.recv_timeout(limit).ok()
    }
}

/// Tells when the worker has tidied up and ended.
pub struct Finished(Receiver<()>);

impl Finished {
    /// Returns false if it is still running after `limit`.
    pub fn wait(&self, limit: Duration) -> bool {
        // Nothing is ever sent. The channel closes when the thread ends.
        self.0.recv_timeout(limit) != Err(RecvTimeoutError::Timeout)
    }
}

/// Starts the worker thread. `wake` is called whenever there are new events to read.
pub fn start<B: Backend>(
    make: impl FnOnce() -> B + Send + 'static,
    loaded: Loaded,
    log: LogRing,
    wake: impl Fn() + Send + 'static,
) -> io::Result<(Link, Finished)> {
    let (link, end) = channel();
    let (running, finished) = sync_channel::<()>(0);
    std::thread::Builder::new()
        .name("worker".into())
        .spawn(move || {
            let _running = running;
            // The Roblox lock belongs to the thread that creates it, so the backend is made here.
            run(
                Engine::new(make(), loaded, log, end.cancel.clone()),
                end,
                wake,
            );
        })?;
    Ok((link, Finished(finished)))
}

fn run<B: Backend>(mut engine: Engine<B>, end: WorkerEnd, wake: impl Fn()) {
    let started = Instant::now();
    'work: loop {
        engine.tick(started.elapsed());
        let delivered = deliver(&mut engine, &end.events, &wake);
        let mut wait = engine.next_due().saturating_sub(started.elapsed());
        if !delivered {
            wait = wait.min(FULL_RETRY);
        }
        let first = match end.commands.recv_timeout(wait) {
            Ok(command) => command,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // Taking all that wait at once lets a cancel stop the launches sent just before it.
        for command in std::iter::once(first).chain(end.commands.try_iter().take(COMMANDS)) {
            if command == UiCommand::Shutdown {
                break 'work;
            }
            engine.handle(command, started.elapsed());
        }
    }
    engine.shutdown();
}

/// Returns false when some events have to wait for room.
fn deliver<B: Backend>(
    engine: &mut Engine<B>,
    events: &SyncSender<UiEvent>,
    wake: &impl Fn(),
) -> bool {
    let mut news = false;
    let mut room = true;
    while room && let Some(event) = engine.next_event() {
        news = true;
        if let Err(TrySendError::Full(event)) = events.try_send(event) {
            engine.put_back(event);
            room = false;
        }
    }
    if news {
        wake();
    }
    room
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{LaunchOrder, LaunchPlan};
    use crate::config::Config;
    use crate::instance::InstanceState;
    use crate::mock_backend::{MockBackend, Outcome};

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

    fn settings() -> Loaded {
        Loaded {
            config: Config::default(),
            note: None,
        }
    }

    #[test]
    fn the_worker_launches_reports_and_ends() {
        let (woken, wakes) = std::sync::mpsc::channel();
        let wake = move || {
            let _ = woken.send(());
        };
        let make = || {
            let mut mock = MockBackend::new();
            mock.script(Outcome::Opens(Duration::ZERO));
            mock
        };
        let (link, finished) = start(make, settings(), LogRing::default(), wake).unwrap();
        let order = LaunchOrder {
            plans: vec![LaunchPlan::default()],
            ..LaunchOrder::default()
        };
        link.send(UiCommand::Launch(order)).unwrap();

        let mut running = false;
        while !running {
            wakes
                .recv_timeout(Duration::from_secs(10))
                .expect("the worker went quiet");
            while let Some(event) = link.next_event() {
                running |= matches!(event, UiEvent::Snapshot(now)
                    if now.instances.iter().any(|i| i.state == InstanceState::Running));
            }
        }
        assert!(!finished.wait(Duration::ZERO));
        link.send(UiCommand::Shutdown).unwrap();
        assert!(finished.wait(Duration::from_secs(10)));
        assert_eq!(link.send(UiCommand::Refresh), Err(SendError::Stopped));
    }

    #[test]
    fn a_cancel_stops_launches_sent_just_before_it() {
        let (woken, wakes) = std::sync::mpsc::channel();
        let wake = move || {
            let _ = woken.send(());
        };
        // Holds the worker back until both commands wait for it.
        let (go, gate) = sync_channel(0);
        let make = move || {
            let _ = gate.recv();
            MockBackend::new()
        };
        let (link, _finished) = start(make, settings(), LogRing::default(), wake).unwrap();
        let order = LaunchOrder {
            plans: vec![LaunchPlan::default(); 2],
            ..LaunchOrder::default()
        };
        link.send(UiCommand::Launch(order)).unwrap();
        link.send(UiCommand::CancelQueue).unwrap();
        go.send(()).unwrap();

        let states = loop {
            wakes
                .recv_timeout(Duration::from_secs(10))
                .expect("the worker went quiet");
            let snapshot = std::iter::from_fn(|| link.next_event()).find_map(|event| match event {
                UiEvent::Snapshot(now) if now.instances.len() == 2 => Some(now),
                _ => None,
            });
            if let Some(now) = snapshot {
                break now.instances.into_iter().map(|i| i.state);
            }
        };
        assert!(states.eq([InstanceState::Idle, InstanceState::Idle]));
    }

    #[test]
    fn the_worker_ends_with_the_interface() {
        let (link, finished) =
            start(MockBackend::new, settings(), LogRing::default(), || {}).unwrap();
        drop(link);
        assert!(finished.wait(Duration::from_secs(10)));
    }

    #[test]
    fn events_without_room_wait_in_order() {
        let new = || {
            let mut engine = Engine::new(
                MockBackend::new(),
                settings(),
                LogRing::default(),
                CancelFlag::default(),
            );
            engine.tick(Duration::ZERO);
            engine
        };
        let mut engine = new();
        let expected: Vec<_> = std::iter::from_fn(|| engine.next_event())
            .map(|event| std::mem::discriminant(&event))
            .collect();
        assert!(expected.len() > 2);

        let mut engine = new();
        let (events, inbox) = sync_channel(1);
        let mut received = Vec::new();
        while !deliver(&mut engine, &events, &|| {}) {
            received.extend(inbox.try_recv());
        }
        received.extend(inbox.try_iter());
        let received: Vec<_> = received.iter().map(std::mem::discriminant).collect();
        assert_eq!(received, expected);
    }
}
