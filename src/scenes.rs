//! Named moments for `--scene`, headless pictures and tests, played out on the simulated backend.

use crate::backend::{
    InstanceView, LaunchOrder, LaunchPlan, LockStatus, Target, UiCommand, UiEvent,
};
use crate::config::{Config, Game, Loaded, Profile};
use crate::engine::Engine;
use crate::instance::{InstanceId, InstanceState};
use crate::logging::LogRing;
use crate::mock_backend::{MockBackend, Outcome};
use crate::queue::CancelFlag;
use crate::state::{Drawer, Modal, Page, Ui};
use crate::views::profile_editor::ProfileForm;
use crate::views::queue::RulesForm;
use crate::worker::channel;
use chrono::Local;
use std::ops::RangeInclusive;
use std::time::Duration;

pub type Scene = (&'static str, fn(&mut Ui));

pub const SCENES: &[Scene] = &[
    ("instances_populated", instances_populated),
    ("instances_checked", instances_checked),
    ("empty_state", empty_state),
    ("loading", loading),
    ("diagnostics_error_drawer", diagnostics_error_drawer),
    ("queue_active", queue_active),
    ("queue_empty", queue_empty),
    ("queue_held", queue_held),
    ("queue_retrying", queue_retrying),
    ("queue_finished", queue_finished),
    ("narrow_window", instances_populated),
    ("profiles", profiles),
    ("profiles_empty", profiles_empty),
    ("profile_editor", profile_editor),
    ("settings", settings),
    ("launch_dialog", launch_dialog),
    ("inspector", inspector),
    ("error_inspector", error_inspector),
    ("confirm_kill_all", confirm_kill_all),
    ("confirm_quit", confirm_quit),
    ("confirm_release_lock", confirm_release_lock),
    ("toasts", toasts),
    ("confirm_reset", confirm_reset),
    ("confirm_delete_profile", confirm_delete_profile),
    ("inspector_failed", inspector_failed),
    ("toast_over_dialog", toast_over_dialog),
];

const TOWN: &str = "roblox://placeId=920587237";
const PRIVATE_TOWN: &str = "roblox://placeId=920587237&linkCode=555";
const FARM: &str = "roblox://placeId=6284583030";
const ACCESS_VIOLATION: u32 = 0xC000_0005;

/// Does what `--snap`, `--tree` and Rune's other headless options ask for.
#[cfg(feature = "scenes")]
pub fn render() {
    let spec = rune::AppSpec {
        init: blank,
        scenes: SCENES,
        ..crate::app::spec()
    };
    rune::App::new(spec).run();
}

/// A window whose commands go nowhere.
fn blank() -> Ui {
    let (link, end) = channel();
    // Dropping this end would turn every press into an error about a stopped worker.
    std::mem::forget(end);
    Ui::new(link, Config::default())
}

const fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

const fn mins(n: u64) -> Duration {
    Duration::from_secs(n * 60)
}

fn farm(clients: RangeInclusive<u32>) -> impl Iterator<Item = LaunchPlan> {
    clients.map(|n| plan(&format!("Farm {n}"), FARM))
}

fn plan(label: &str, link: &str) -> LaunchPlan {
    LaunchPlan {
        label: Some(label.into()),
        target: Target::Link(link.into()),
        ..LaunchPlan::default()
    }
}

/// The engine on a simulated system, with a clock that only moves when it is told to.
struct Stage {
    engine: Engine<MockBackend>,
    now: Duration,
    events: Vec<(Duration, UiEvent)>,
    _logging: tracing::subscriber::DefaultGuard,
}

impl Stage {
    fn new(config: Config) -> Self {
        let log = LogRing::default();
        let logging = tracing::subscriber::set_default(log.clone());
        let loaded = Loaded { config, note: None };
        let mut stage = Self {
            engine: Engine::new(MockBackend::new(), loaded, log, CancelFlag::default()),
            now: Duration::ZERO,
            events: Vec::new(),
            _logging: logging,
        };
        stage.skip(Duration::ZERO);
        stage
    }

    /// Jumps ahead, with one look around at the end.
    fn skip(&mut self, time: Duration) {
        self.now += time;
        self.engine.tick(self.now);
        while let Some(event) = self.engine.next_event() {
            self.events.push((self.now, event));
        }
    }

    /// Lets time pass as the worker does.
    fn run(&mut self, time: Duration) {
        let end = self.now + time;
        while self.engine.next_due() < end {
            self.skip(self.engine.next_due() - self.now);
        }
        self.skip(end - self.now);
    }

    fn send(&mut self, command: UiCommand) {
        self.engine.handle(command, self.now);
        self.skip(Duration::ZERO);
    }

    /// Process ids count up from `pid`.
    fn launch(&mut self, pid: u32, plans: impl IntoIterator<Item = LaunchPlan>) {
        self.mock().next_pid = pid;
        self.send(UiCommand::Launch(LaunchOrder {
            plans: plans.into_iter().collect(),
            ..LaunchOrder::default()
        }));
    }

    /// Adds launches that wait for "Start queue".
    fn hold(&mut self, plans: impl IntoIterator<Item = LaunchPlan>) {
        self.send(UiCommand::Launch(LaunchOrder {
            plans: plans.into_iter().collect(),
            hold: true,
            ..LaunchOrder::default()
        }));
    }

    fn run_until(&mut self, id: InstanceId, state: &InstanceState) {
        while self.client(id).state != *state {
            self.run(Duration::from_millis(200));
        }
    }

    fn mock(&mut self) -> &mut MockBackend {
        self.engine.backend()
    }

    fn client(&self, id: InstanceId) -> &InstanceView {
        let mut newest = self.events.iter().rev();
        newest
            .find_map(|(_, event)| match event {
                UiEvent::Snapshot(now) => now.instances.iter().find(|client| client.id == id),
                _ => None,
            })
            .expect("a client that is on the list")
    }

    /// An open client takes the lock as soon as we let go of it.
    fn lose_lock(&mut self) {
        self.send(UiCommand::SetLock(false));
    }

    /// What someone sees who has closed all toasts so far.
    fn show(mut self, s: &mut Ui) {
        self.events
            .retain(|(_, event)| !matches!(event, UiEvent::Notice(_)));
        self.show_all(s);
    }

    /// Shows the queue page, with the rules that its launches followed.
    fn show_queue(self, s: &mut Ui, config: Config) {
        self.show(s);
        s.rules = RulesForm::from(&config.rules);
        s.config = config;
        s.page = Page::Queue;
    }

    fn show_all(self, s: &mut Ui) {
        let end = Local::now();
        let real = |at: Duration| end - (self.now - at);
        let mut held_from = None;
        for (at, mut event) in self.events {
            // Hours pass here in a moment, so the times of day have to be made up for.
            match &mut event {
                UiEvent::Log(lines) => lines.iter_mut().for_each(|line| line.at = real(at)),
                UiEvent::Audit(audit) => audit.scanned_at = real(at),
                UiEvent::Snapshot(now) => match &mut now.lock {
                    LockStatus::Held { since } => *since = real(*held_from.get_or_insert(at)),
                    _ => held_from = None,
                },
                _ => {}
            }
            s.apply(event, 0.0);
        }
    }
}

/// Two hours with six clients, up to the moment one of them crashes.
fn session() -> Stage {
    let config = Config::default();
    let mut stage = Stage::new(config.clone());
    stage.launch(18_244, [plan("Main", TOWN)]);
    stage.run(secs(5));
    stage.skip(mins(87));
    stage.launch(9_032, [plan("Trading alt", PRIVATE_TOWN)]);
    stage.run(secs(5));
    stage.skip(mins(35));

    stage.mock().next_pid = 21_760;
    stage.mock().open_client(Duration::ZERO);
    stage.skip(mins(8));

    for outcome in [
        Outcome::Opens(secs(2)),
        Outcome::ClosesEarly {
            after: secs(3),
            code: 1,
        },
        Outcome::Opens(secs(2)),
    ] {
        stage.mock().script(outcome);
    }
    let test = LaunchPlan {
        label: Some("Test client".into()),
        ..LaunchPlan::default()
    };
    stage.launch(12_556, [plan("Farm 1", FARM), plan("Farm 2", FARM), test]);
    stage.run(secs(25));

    let mut restarting = config;
    restarting.rules.auto_restart.enabled = true;
    stage.send(UiCommand::Configure(Box::new(restarting)));
    stage.skip(mins(3));
    stage.mock().script(Outcome::Opens(secs(20)));
    stage.mock().next_pid = 23_108;
    stage.send(UiCommand::Restart(vec![4]));
    stage.run(secs(6));
    let crashing = stage.client(6).pid.expect("it is running");
    stage.mock().exit(crashing, ACCESS_VIOLATION);
    stage.run(secs(1));
    stage
}

pub fn instances_populated(s: &mut Ui) {
    session().show(s);
}

fn instances_checked(s: &mut Ui) {
    instances_populated(s);
    s.toggle_row(1);
    s.toggle_row(5);
}

fn empty_state(s: &mut Ui) {
    Stage::new(Config::default()).show(s);
}

fn loading(_: &mut Ui) {}

fn diagnostics_error_drawer(s: &mut Ui) {
    let mut stage = session();
    stage.lose_lock();
    stage.send(UiCommand::SetLock(true));
    stage.show(s);
    s.page = Page::Diagnostics;
    s.drawer = Drawer::Open;
}

/// The second client fails, and the fourth finds the lock taken.
fn queue_active(s: &mut Ui) {
    let mut config = Config::default();
    config.rules.max_concurrent = 2;
    let mut stage = Stage::new(config.clone());
    for outcome in [
        Outcome::Opens(secs(1)),
        Outcome::ClosesEarly {
            after: secs(2),
            code: 1,
        },
        Outcome::Opens(secs(40)),
    ] {
        stage.mock().script(outcome);
    }
    stage.launch(15_340, farm(1..=6));
    stage.run(secs(10));
    stage.lose_lock();
    stage.run_until(4, &InstanceState::PreparingLock);
    stage.show_queue(s, config);
}

pub fn queue_empty(s: &mut Ui) {
    empty_state(s);
    s.page = Page::Queue;
}

pub fn queue_held(s: &mut Ui) {
    let mut stage = Stage::new(Config::default());
    stage.hold(farm(1..=4));
    stage.show(s);
    s.page = Page::Queue;
}

/// The second client is about to be started again, and the fifth is on hold.
pub fn queue_retrying(s: &mut Ui) {
    let mut config = Config::default();
    config.rules.max_concurrent = 1;
    config.rules.auto_restart.enabled = true;
    let mut stage = Stage::new(config.clone());
    for outcome in [
        Outcome::Opens(secs(1)),
        Outcome::ClosesEarly {
            after: secs(2),
            code: 1,
        },
        Outcome::Opens(secs(40)),
    ] {
        stage.mock().script(outcome);
    }
    stage.launch(15_340, farm(1..=4));
    stage.hold(farm(5..=5));
    stage.run_until(3, &InstanceState::Spawning);
    stage.show_queue(s, config);
}

/// One client failed, one crashed after a while, and the last was cancelled.
pub fn queue_finished(s: &mut Ui) {
    let mut stage = Stage::new(Config::default());
    for outcome in [
        Outcome::Opens(secs(1)),
        Outcome::ClosesEarly {
            after: secs(2),
            code: 1,
        },
        Outcome::Opens(secs(1)),
        Outcome::Crashes {
            after: secs(12),
            code: ACCESS_VIOLATION,
        },
    ] {
        stage.mock().script(outcome);
    }
    stage.launch(15_340, farm(1..=5));
    stage.run_until(4, &InstanceState::Spawning);
    stage.send(UiCommand::CancelQueue);
    stage.run(secs(20));
    stage.show(s);
    s.page = Page::Queue;
}

fn profiles(s: &mut Ui) {
    instances_populated(s);
    for profile in [
        Profile {
            alias: "Farm".into(),
            link: Some(FARM.into()),
            windows: 4,
            stagger_ms: Some(3500),
            tile: true,
            tags: vec!["farm".into(), "overnight".into()],
            notes: "Lower the graphics level in each window first.".into(),
            ..Profile::default()
        },
        Profile {
            alias: "Trading".into(),
            link: Some(PRIVATE_TOWN.into()),
            windows: 2,
            ..Profile::default()
        },
        Profile {
            alias: "Just open Roblox".into(),
            ..Profile::default()
        },
    ] {
        s.config.put_profile(profile);
    }
    s.page = Page::Profiles;
}

fn profiles_empty(s: &mut Ui) {
    empty_state(s);
    s.page = Page::Profiles;
}

fn profile_editor(s: &mut Ui) {
    profiles(s);
    let profile = s.config.profiles[0].clone();
    s.modal = Some(Modal::EditProfile(Box::new(ProfileForm::new(profile))));
}

fn settings(s: &mut Ui) {
    instances_populated(s);
    s.page = Page::Settings;
}

pub fn launch_dialog(s: &mut Ui) {
    profiles(s);
    s.config.recent = [
        ("Adopt Me!", TOWN),
        (
            "Trading with friends",
            "roblox://placeId=920587237&linkCode=5550199",
        ),
        ("Place 6284583030", FARM),
    ]
    .map(|(name, link)| Game {
        name: name.into(),
        link: link.into(),
    })
    .into();
    s.page = Page::Instances;
    s.open_launch();
}

fn inspector(s: &mut Ui) {
    instances_populated(s);
    s.inspect(1);
}

fn error_inspector(s: &mut Ui) {
    let stage = session();
    if let InstanceState::Failed(error) = &stage.client(5).state {
        s.modal = Some(Modal::Error(error.clone()));
    }
    stage.show(s);
}

pub fn confirm_kill_all(s: &mut Ui) {
    instances_populated(s);
    s.modal = Some(Modal::KillAll);
}

fn confirm_quit(s: &mut Ui) {
    instances_populated(s);
    s.modal = Some(Modal::Quit);
}

fn confirm_release_lock(s: &mut Ui) {
    instances_populated(s);
    s.page = Page::Diagnostics;
    s.modal = Some(Modal::ReleaseLock);
}

/// One of each kind: a client that failed, a batch that is short of one, and a saved report.
fn toasts(s: &mut Ui) {
    let mut stage = session();
    stage.send(UiCommand::Export(r"D:\MultiRoblox report.json".into()));
    stage.show_all(s);
}

fn confirm_reset(s: &mut Ui) {
    settings(s);
    s.modal = Some(Modal::ResetSettings);
}

pub fn confirm_delete_profile(s: &mut Ui) {
    profiles(s);
    s.modal = Some(Modal::DeleteProfile(s.config.profiles[0].id));
}

pub fn inspector_failed(s: &mut Ui) {
    instances_populated(s);
    s.inspect(5);
}

fn toast_over_dialog(s: &mut Ui) {
    toasts(s);
    s.open_launch();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ExitCause, ExitInfo};
    use InstanceState::{Exited, Failed, Running, Spawning};

    #[test]
    fn the_session_ends_with_one_client_in_every_state_worth_showing() {
        let stage = session();
        let clients = [1, 2, 3, 4, 5, 6].map(|id| stage.client(id));
        let labels = clients.map(|client| client.label.as_str());
        let expected = [
            "Main",
            "Trading alt",
            "Roblox #3",
            "Farm 1",
            "Farm 2",
            "Test client",
        ];
        assert_eq!(labels, expected);
        assert_eq!(
            clients.map(|client| client.pid),
            [
                Some(18_244),
                Some(9_032),
                Some(21_760),
                Some(23_108),
                None,
                None
            ]
        );
        assert!(clients[..3].iter().all(|client| client.state == Running));
        assert!(clients[2].adopted);
        assert_eq!(clients[3].state, Spawning);
        assert!(matches!(clients[4].state, Failed(_)));
        let crash = ExitInfo {
            code: Some(ACCESS_VIOLATION),
            cause: ExitCause::Closed,
        };
        assert_eq!(clients[5].state, Exited(crash));
        assert!(clients[5].retry.is_some());
    }

    #[test]
    fn the_queue_scene_shows_every_step_of_a_launch() {
        let mut ui = blank();
        queue_active(&mut ui);
        let states = [1, 2, 3, 4, 5, 6].map(|id| ui.rows.get(id).unwrap().view.state.label());
        let expected = [
            "Running",
            "Failed",
            "Starting",
            "Preparing lock",
            "Queued",
            "Queued",
        ];
        assert_eq!(states, expected);
        assert_eq!(ui.batch, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn the_other_queue_scenes_end_where_they_say() {
        let states = |scene: fn(&mut Ui), clients: u64| {
            let mut ui = blank();
            scene(&mut ui);
            let states: Vec<_> = (1..=clients)
                .map(|id| ui.rows.get(id).unwrap().view.state.label())
                .collect();
            (states, ui.held)
        };
        assert_eq!(states(queue_held, 4), (vec!["Queued"; 4], 4));
        let retrying = vec!["Running", "Failed", "Starting", "Queued", "Queued"];
        assert_eq!(states(queue_retrying, 5), (retrying, 1));
        let finished = vec!["Running", "Failed", "Running", "Exited", "Not started"];
        assert_eq!(states(queue_finished, 5), (finished, 0));
    }

    #[test]
    fn the_error_scene_has_lost_the_lock() {
        let mut ui = blank();
        diagnostics_error_drawer(&mut ui);
        assert!(matches!(ui.lock, LockStatus::Blocked(_)));
        assert!(ui.toasts.list().is_empty());
    }
}
