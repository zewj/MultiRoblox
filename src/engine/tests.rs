use super::*;
use crate::backend::{LaunchOrder, Priority, Target};
use crate::error::Action;
use crate::instance::{ExitCause, ExitInfo};
use crate::mock_backend::{MockBackend, Outcome};
use std::path::PathBuf;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

const fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

const CRASH: u32 = 0xC000_0005;

/// An engine on a simulated system. Time only passes in `run`.
struct Rig {
    engine: Engine<MockBackend>,
    cancel: CancelFlag,
    log: LogRing,
    events: Vec<UiEvent>,
    _logging: tracing::subscriber::DefaultGuard,
}

impl Rig {
    fn new(mock: MockBackend) -> Self {
        Self::with(mock, |_| {})
    }

    fn with(mock: MockBackend, change: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config::default();
        change(&mut config);
        Self::load(mock, config, None)
    }

    fn load(mock: MockBackend, config: Config, note: Option<LoadNote>) -> Self {
        let log = LogRing::default();
        let logging = tracing::subscriber::set_default(log.clone());
        let cancel = CancelFlag::default();
        let loaded = Loaded { config, note };
        let mut rig = Rig {
            engine: Engine::new(mock, loaded, log.clone(), cancel.clone()),
            cancel,
            log,
            events: Vec::new(),
            _logging: logging,
        };
        rig.tick(Duration::ZERO);
        rig
    }

    fn mock(&mut self) -> &mut MockBackend {
        &mut self.engine.backend
    }

    /// Every test checks this way that the worker can't spin.
    fn tick(&mut self, now: Duration) {
        self.engine.tick(now);
        assert!(self.engine.next_due() > now, "due again at once");
        while let Some(event) = self.engine.next_event() {
            self.events.push(event);
        }
    }

    fn send(&mut self, command: UiCommand) {
        let now = self.engine.now;
        self.engine.handle(command, now);
        self.tick(now);
    }

    /// Lets time pass as the worker does, waking up only when something is due.
    fn run(&mut self, time: Duration) {
        let end = self.engine.now + time;
        while self.engine.next_due() <= end {
            self.tick(self.engine.next_due());
        }
        self.tick(end);
    }

    /// Returns how long it took.
    fn run_until(&mut self, done: impl Fn(&Self) -> bool) -> Duration {
        let start = self.engine.now;
        while !done(self) {
            assert!(self.engine.now < start + secs(3600), "it never happened");
            self.tick(self.engine.next_due());
        }
        self.engine.now - start
    }

    fn launch(&mut self, n: usize) {
        self.send(UiCommand::Launch(order(n)));
    }

    fn configure(&mut self, change: impl FnOnce(&mut Config)) {
        let mut config = self.engine.config.clone();
        change(&mut config);
        self.send(UiCommand::Configure(Box::new(config)));
    }

    fn states(&self) -> Vec<&'static str> {
        let rows = self.engine.rows.iter();
        rows.map(|row| row.state.label()).collect()
    }

    fn state(&self, id: InstanceId) -> InstanceState {
        self.view(id).state
    }

    fn view(&self, id: InstanceId) -> InstanceView {
        let views = self.engine.snapshot().instances;
        views.into_iter().find(|view| view.id == id).unwrap()
    }

    fn pid(&self, id: InstanceId) -> u32 {
        self.view(id).pid.unwrap()
    }

    /// What was launched so far, in order.
    fn launched(&self) -> Vec<String> {
        let launches = self.engine.backend.launches.iter();
        launches.map(|launch| launch.target.describe()).collect()
    }

    /// Takes the events that `pick` wants, and drops the others.
    fn take<T>(&mut self, pick: impl Fn(UiEvent) -> Option<T>) -> Vec<T> {
        self.events.drain(..).filter_map(pick).collect()
    }

    fn notices(&mut self) -> Vec<Notice> {
        self.take(|event| match event {
            UiEvent::Notice(notice) => Some(notice),
            _ => None,
        })
    }

    fn errors(&mut self) -> Vec<ErrorInfo> {
        let notices = self.notices().into_iter();
        notices
            .filter_map(|notice| match notice {
                Notice::Error(info) => Some(info),
                _ => None,
            })
            .collect()
    }

    fn logged(&self, text: &str) -> usize {
        let lines = self.log.since(0);
        lines.iter().filter(|line| line.text.contains(text)).count()
    }
}

fn order(n: usize) -> LaunchOrder {
    LaunchOrder {
        plans: vec![LaunchPlan::default(); n],
        ..LaunchOrder::default()
    }
}

fn places(ids: &[u32]) -> LaunchOrder {
    let plan = |id| LaunchPlan {
        target: Target::Link(format!("roblox://placeId={id}")),
        ..LaunchPlan::default()
    };
    LaunchOrder {
        plans: ids.iter().map(plan).collect(),
        ..LaunchOrder::default()
    }
}

fn exited(code: u32, cause: ExitCause) -> InstanceState {
    InstanceState::Exited(ExitInfo {
        code: Some(code),
        cause,
    })
}

fn done(text: &str) -> Notice {
    Notice::Done(text.into())
}

fn os(action: Action, code: u32) -> BackendError {
    BackendError::Os { action, code }
}

fn instant(config: &mut Config) {
    config.rules.stagger_ms = 0;
}

// Launching

#[test]
fn launches_go_in_order_with_the_delay_between_them() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Launch(places(&[1, 2, 3])));
    assert_eq!(rig.launched(), ["Place 1"]);
    rig.run(ms(1_999));
    assert_eq!(rig.launched(), ["Place 1"]);
    rig.run(ms(1));
    assert_eq!(rig.launched(), ["Place 1", "Place 2"]);
    rig.run(secs(2));
    assert_eq!(rig.launched(), ["Place 1", "Place 2", "Place 3"]);
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"; 3]);
    assert_eq!(rig.notices(), [done("3 clients started")]);
}

#[test]
fn an_order_can_bring_its_own_delay() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Launch(LaunchOrder {
        stagger: Some(ms(500)),
        ..order(3)
    }));
    rig.run(ms(999));
    assert_eq!(rig.mock().launches.len(), 2);
    rig.run(ms(1));
    assert_eq!(rig.mock().launches.len(), 3);
}

#[test]
fn a_new_general_delay_counts_for_launches_that_still_wait() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Launch(LaunchOrder {
        hold: true,
        ..order(2)
    }));
    rig.configure(|config| config.rules.stagger_ms = 10_000);
    rig.send(UiCommand::StartQueue);
    rig.run(secs(9));
    assert_eq!(rig.mock().launches.len(), 1);
    rig.run(secs(2));
    assert_eq!(rig.mock().launches.len(), 2);
}

#[test]
fn only_as_many_start_at_once_as_the_rules_allow() {
    let mut mock = MockBackend::new();
    mock.script(Outcome::Opens(secs(10)));
    mock.script(Outcome::Opens(secs(20)));
    let mut rig = Rig::with(mock, |config| {
        instant(config);
        config.rules.max_concurrent = 2;
    });
    rig.launch(4);
    rig.run(secs(9));
    assert_eq!(rig.states(), ["Starting", "Starting", "Queued", "Queued"]);
    rig.run(secs(2));
    assert_eq!(rig.states(), ["Running", "Starting", "Starting", "Queued"]);
    rig.run(secs(20));
    assert_eq!(rig.states(), ["Running"; 4]);
}

#[test]
fn one_failed_launch_leaves_the_others_alone() {
    let mut mock = MockBackend::new();
    mock.script(Outcome::Opens(secs(1)));
    mock.script(Outcome::Refused(os(Action::StartClient, 740)));
    let mut rig = Rig::new(mock);
    rig.launch(3);
    rig.run(secs(2));
    // The refused one doesn't make the next one wait.
    assert_eq!(rig.mock().launches.len(), 3);
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running", "Failed", "Running"]);
    let [Notice::Error(info), Notice::Warning(summary)] = &rig.notices()[..] else {
        panic!("expected the failure and the summary");
    };
    assert_eq!(info.summary, "Roblox #2: Couldn't start Roblox");
    assert_eq!(info.code, "ERROR_ELEVATION_REQUIRED (740)");
    assert_eq!(info.recovery, Some(Recovery::Relaunch(2)));
    assert_eq!(summary, "2 of 3 clients started");
}

#[test]
fn a_missing_player_is_chosen_where_its_path_was_set() {
    let missing = "Roblox #1: The Roblox player wasn't found at that path";
    let own = "Roblox #1: The player chosen in its profile wasn't found";
    let old = PathBuf::from("C:/Old/RobloxPlayerBeta.exe");
    let moved = PlayerStatus::Found("C:/New/RobloxPlayerBeta.exe".into());
    for (exe, player, summary, recovery) in [
        (None, PlayerStatus::Missing, missing, Recovery::ChoosePlayer),
        // Roblox updated itself during the launch.
        (None, moved.clone(), missing, Recovery::Relaunch(1)),
        (Some(old), moved, own, Recovery::OpenProfiles),
    ] {
        let mut mock = MockBackend::new();
        mock.script(Outcome::Refused(BackendError::ClientMissing));
        mock.player = player;
        let mut rig = Rig::new(mock);
        let plan = LaunchPlan {
            exe,
            ..LaunchPlan::default()
        };
        rig.send(UiCommand::Launch(LaunchOrder {
            plans: vec![plan],
            ..LaunchOrder::default()
        }));
        let errors = rig.errors();
        assert_eq!(errors[0].summary, summary);
        assert_eq!(errors[0].recovery, Some(recovery));
    }
}

#[test]
fn refresh_finds_a_player_that_moved_and_says_so_once() {
    let mut rig = Rig::new(MockBackend::new());
    let moved = PlayerStatus::Found("C:/New/RobloxPlayerBeta.exe".into());
    rig.events.clear();
    rig.mock().player = moved.clone();
    rig.send(UiCommand::Refresh);
    rig.send(UiCommand::Refresh);
    let players = rig.take(|event| match event {
        UiEvent::Player(player) => Some(player),
        _ => None,
    });
    assert_eq!(players, [moved]);
}

#[test]
fn cancelling_a_batch_leaves_running_clients_alone() {
    let mut rig = Rig::new(MockBackend::new());
    rig.launch(4);
    rig.run(ms(3_500));
    assert_eq!(rig.states(), ["Running", "Starting", "Queued", "Queued"]);
    rig.send(UiCommand::CancelQueue);
    rig.run(secs(20));
    assert_eq!(
        rig.states(),
        ["Running", "Running", "Not started", "Not started"]
    );
    assert_eq!(rig.mock().launches.len(), 2);
    assert_eq!(
        rig.notices(),
        [done("Cancelled 2 launches"), done("2 clients started")]
    );
}

#[test]
fn a_cancel_counts_while_a_client_is_starting() {
    let mut rig = Rig::with(MockBackend::new(), instant);
    let flag = rig.cancel.clone();
    rig.mock().cancel_on_launch = Some(flag);
    rig.launch(3);
    assert_eq!(rig.states(), ["Starting", "Not started", "Not started"]);
    assert_eq!(rig.mock().launches.len(), 1);
    assert!(!rig.cancel.is_raised());
    // The command that comes with the flag finds nothing left to do.
    rig.send(UiCommand::CancelQueue);
    assert_eq!(rig.notices(), [done("Cancelled 2 launches")]);
}

#[test]
fn held_launches_wait_for_the_start() {
    let mut rig = Rig::with(MockBackend::new(), instant);
    rig.send(UiCommand::Launch(LaunchOrder {
        hold: true,
        ..order(2)
    }));
    rig.run(secs(30));
    assert_eq!(rig.states(), ["Queued"; 2]);
    assert_eq!(rig.engine.snapshot().held, 2);

    // An order that doesn't wait goes past them, and they stay in the list.
    rig.launch(1);
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Queued", "Queued", "Running"]);
    assert_eq!(rig.engine.snapshot().batch, [1, 2, 3]);

    rig.send(UiCommand::StartQueue);
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"; 3]);
    assert_eq!(rig.engine.snapshot().held, 0);
}

#[test]
fn a_new_order_starts_a_new_batch_only_when_the_last_one_is_done() {
    let mut rig = Rig::new(MockBackend::new());
    rig.launch(1);
    rig.launch(1);
    assert_eq!(rig.engine.snapshot().batch, [1, 2]);
    rig.run(secs(20));
    rig.launch(1);
    assert_eq!(rig.engine.snapshot().batch, [3]);
}

#[test]
fn a_batch_reports_only_what_it_started() {
    let mut rig = Rig::with(MockBackend::new(), instant);
    rig.send(UiCommand::Launch(LaunchOrder {
        hold: true,
        ..order(2)
    }));
    rig.launch(1);
    rig.run(secs(10));
    rig.send(UiCommand::StartQueue);
    rig.run(secs(10));
    assert_eq!(rig.notices(), [done("2 clients started")]);

    rig.launch(3);
    rig.send(UiCommand::KillAll);
    rig.run(secs(20));
    assert_eq!(rig.notices(), []);
}

#[test]
fn a_launch_uses_its_own_player_before_the_chosen_one() {
    let mut rig = Rig::with(MockBackend::new(), |config| {
        instant(config);
        config.client.exe = Some("C:/chosen.exe".into());
    });
    let mut wanted = order(2);
    wanted.plans[0].exe = Some("C:/own.exe".into());
    wanted.plans[0].args = vec!["--fast".into()];
    rig.send(UiCommand::Launch(wanted));
    let launches = &rig.mock().launches;
    assert_eq!(launches[0].exe, Some(PathBuf::from("C:/own.exe")));
    assert_eq!(launches[0].args, ["--fast"]);
    assert_eq!(launches[1].exe, Some(PathBuf::from("C:/chosen.exe")));
}

// The lock

#[test]
fn a_launch_waits_for_the_lock_and_then_goes_ahead_next_to_another_program() {
    let mut mock = MockBackend::new();
    mock.lock_elsewhere();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    rig.launch(1);
    rig.run(ms(1_999));
    assert_eq!(rig.states(), ["Running", "Preparing lock"]);
    rig.run(ms(1));
    assert_eq!(rig.states(), ["Running", "Starting"]);
    assert_eq!(
        rig.logged("Launching Roblox #2 while another program has the lock"),
        1
    );
    // It was tried nine times, and nothing changed.
    assert_eq!(rig.logged("Another program owns the Roblox lock"), 1);
}

#[test]
fn a_launch_never_closes_the_open_client_that_has_the_lock() {
    let mut mock = MockBackend::new();
    let pid = mock.open_client(secs(60));
    mock.lock_with_client();
    let mut rig = Rig::new(mock);
    rig.launch(1);
    rig.run(secs(3));
    assert_eq!(rig.launched(), Vec::<String>::new());
    assert_eq!(rig.states(), ["Running", "Failed"]);
    let errors = rig.errors();
    assert_eq!(
        errors[0].summary,
        "Roblox #2: A running Roblox client owns the lock"
    );
    assert_eq!(errors[0].recovery, Some(Recovery::Relaunch(2)));

    rig.mock().exit(pid, 0);
    rig.run(secs(2));
    rig.send(UiCommand::Restart(vec![2]));
    rig.run(secs(10));
    assert_eq!(rig.state(2), InstanceState::Running);
}

#[test]
fn a_broken_lock_fails_that_launch_only() {
    let mut mock = MockBackend::new();
    mock.lock_failing(8);
    let mut rig = Rig::new(mock);
    rig.launch(2);
    rig.run_until(|rig| rig.states()[0] == "Failed");
    rig.mock().free_lock();
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Failed", "Running"]);
    let errors = rig.errors();
    assert_eq!(
        errors[0].summary,
        "Roblox #1: Couldn't create the Roblox lock"
    );
    assert_eq!(errors[0].code, "Win32 error 8");
    assert_eq!(errors[0].recovery, Some(Recovery::Relaunch(1)));
}

#[test]
fn launching_takes_a_released_lock_back() {
    let mut rig = Rig::new(MockBackend::new());
    assert!(rig.mock().holds_lock());
    rig.send(UiCommand::SetLock(false));
    rig.run(secs(5));
    assert_eq!(rig.engine.snapshot().lock, LockStatus::Released);
    assert!(!rig.mock().holds_lock());
    rig.launch(1);
    assert!(rig.mock().holds_lock());
}

#[test]
fn a_released_lock_goes_to_an_open_client() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    rig.send(UiCommand::SetLock(false));
    assert_eq!(rig.logged("The next launch takes it back"), 0);
    rig.send(UiCommand::SetLock(true));
    let LockStatus::Blocked(error) = rig.engine.snapshot().lock else {
        panic!("the client keeps it");
    };
    assert_eq!(error.summary, "A running Roblox client owns the lock");
    assert!(!error.cause.contains("before MultiRoblox started"));
}

#[test]
fn the_lock_is_taken_as_soon_as_its_owner_closes() {
    let mut mock = MockBackend::new();
    mock.lock_with_client();
    let pid = mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    let blocked = BackendError::LockHeldByRoblox.info(Some(Recovery::TakeLock));
    assert_eq!(rig.engine.snapshot().lock, LockStatus::Blocked(blocked));
    rig.mock().exit(pid, 0);
    rig.run(secs(1));
    assert!(matches!(
        rig.engine.snapshot().lock,
        LockStatus::Held { .. }
    ));
}

#[test]
fn a_lock_owned_by_an_administrator_blocks_instead_of_failing() {
    let mut mock = MockBackend::new();
    mock.lock_failing(5);
    let rig = Rig::new(mock);
    assert!(matches!(rig.engine.snapshot().lock, LockStatus::Blocked(_)));
}

// Watching

#[test]
fn open_clients_are_adopted_once_and_oldest_first() {
    let mut mock = MockBackend::new();
    let young = mock.open_client(secs(60));
    let old = mock.open_client(secs(300));
    let mut rig = Rig::new(mock);
    for _ in 0..5 {
        rig.send(UiCommand::Refresh);
        rig.run(secs(3));
    }
    assert_eq!(rig.states(), ["Running"; 2]);
    assert_eq!((rig.pid(1), rig.pid(2)), (old, young));
    let view = rig.view(1);
    assert!(view.adopted && view.has_window);
    assert_eq!((view.label.as_str(), view.place), ("Roblox #1", None));
    assert_eq!(view.uptime, Some(secs(315)));
}

#[test]
fn a_launch_gets_its_own_process_and_not_one_opened_by_hand() {
    let mut rig = Rig::new(MockBackend::new());
    rig.launch(1);
    let by_hand = rig.mock().open_client(secs(30));
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"; 2]);
    assert_ne!(rig.pid(1), by_hand);
    assert_eq!(rig.pid(2), by_hand);
    assert!(!rig.view(1).adopted && rig.view(2).adopted);
}

#[test]
fn a_launch_never_takes_a_client_that_was_open_before_it() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::SetWatching(false));
    rig.run(secs(30));
    let by_hand = rig.mock().open_client(secs(3_600));
    rig.send(UiCommand::Launch(places(&[1])));
    rig.send(UiCommand::Stop(vec![1]));
    rig.run(secs(20));
    assert_eq!(rig.states(), ["Exited", "Running"]);
    assert!(rig.mock().is_open(by_hand) && rig.view(2).adopted);
}

#[test]
fn links_get_their_processes_in_launch_order() {
    let mut rig = Rig::with(MockBackend::new(), instant);
    rig.send(UiCommand::Launch(places(&[1, 2, 3])));
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"; 3]);
    assert!(rig.pid(1) < rig.pid(2) && rig.pid(2) < rig.pid(3));
    assert_eq!(rig.view(2).place.as_deref(), Some("Place 2"));
}

#[test]
fn setting_the_system_clock_back_changes_nothing() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(100));
    let mut rig = Rig::new(mock);
    rig.mock().set_clock_back(secs(60));
    rig.run(secs(1));
    assert_eq!(rig.states(), ["Running"]);
}

#[test]
fn an_updater_hands_over_to_the_real_client() {
    let mut mock = MockBackend::new();
    mock.script(Outcome::Updates(secs(5)));
    let mut rig = Rig::new(mock);
    rig.launch(1);
    rig.run(secs(1));
    let updater = rig.pid(1);
    rig.run(secs(15));
    assert_eq!(rig.states(), ["Running"]);
    assert_ne!(rig.pid(1), updater);
    assert!(!rig.view(1).adopted);
}

#[test]
fn a_launch_that_closes_early_fails_after_waiting_for_a_replacement() {
    let mut mock = MockBackend::new();
    // The first one is gone before any scan could see it.
    for after in [Duration::ZERO, secs(3)] {
        mock.script(Outcome::ClosesEarly { after, code: 9 });
    }
    let mut rig = Rig::with(mock, instant);
    rig.launch(2);
    rig.run(secs(9));
    assert_eq!(rig.states(), ["Starting"; 2]);
    rig.run(secs(6));
    assert_eq!(rig.states(), ["Failed"; 2]);
    assert_eq!(rig.errors()[0].code, "CLOSED_EARLY exit 9");
}

#[test]
fn launches_dont_wait_forever() {
    let mut mock = MockBackend::new();
    mock.script(Outcome::NeverStarts);
    mock.script(Outcome::Opens(Duration::MAX));
    let mut rig = Rig::with(mock, instant);
    rig.launch(2);
    rig.run(ms(59_900));
    assert_eq!(rig.states(), ["Starting"; 2]);
    rig.run(secs(1));
    // The second is alive, so its window is just slow or hidden.
    assert_eq!(rig.states(), ["Failed", "Running"]);
    assert_eq!(rig.errors()[0].code, "NO_WINDOW after 60s");
}

#[test]
fn watching_can_pause_without_losing_launches() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::SetWatching(false));
    rig.run(secs(2));
    rig.mock().open_client(Duration::ZERO);
    rig.run(secs(30));
    assert!(rig.states().is_empty() && !rig.engine.snapshot().watching);
    rig.send(UiCommand::Refresh);
    assert_eq!(rig.states(), ["Running"]);
    rig.launch(1);
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"; 2]);
}

#[test]
fn a_failing_scan_is_reported_once_and_keeps_the_list() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    rig.mock().scan_error = Some(os(Action::ListProcesses, 8));
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"]);
    assert_eq!(rig.errors().len(), 1);
    rig.send(UiCommand::Refresh);
    assert_eq!(rig.errors()[0].recovery, Some(Recovery::Refresh));
}

#[test]
fn launches_end_even_when_scans_fail() {
    let mut rig = Rig::new(MockBackend::new());
    rig.launch(1);
    rig.mock().scan_error = Some(os(Action::ListProcesses, 8));
    rig.run(secs(61));
    assert_eq!(rig.states(), ["Failed"]);
}

#[test]
fn cpu_is_measured_over_a_sensible_time() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    assert_eq!(rig.view(1).cpu, None);
    rig.run(secs(2));
    let cpu = rig.view(1).cpu.unwrap();
    assert!(cpu > 0.1 && cpu < 20.0, "{cpu}");
    rig.run(ms(20));
    rig.send(UiCommand::Refresh);
    assert_eq!(rig.view(1).cpu, Some(cpu));
}

// Stopping

#[test]
fn stopping_asks_first_and_forces_after_the_timeout() {
    let mut mock = MockBackend::new();
    let polite = mock.open_client(secs(60));
    let deaf = mock.open_client(secs(50));
    mock.ignore_close(deaf);
    let mut rig = Rig::new(mock);
    assert_eq!((rig.pid(1), rig.pid(2)), (polite, deaf));
    rig.send(UiCommand::Stop(vec![1, 2]));
    assert_eq!(rig.states(), ["Stopping"; 2]);
    rig.run(secs(4));
    assert_eq!(rig.state(1), exited(0, ExitCause::Stopped));
    assert_eq!(rig.states()[1], "Stopping");
    rig.run(secs(2));
    assert_eq!(rig.state(2), exited(1, ExitCause::Forced));
    assert!(rig.notices().is_empty());
}

#[test]
fn a_timeout_of_zero_ends_clients_at_once() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::with(mock, |config| config.rules.stop_timeout_ms = 0);
    rig.send(UiCommand::Stop(vec![1]));
    rig.run(ms(400));
    assert_eq!(rig.state(1), exited(1, ExitCause::Forced));
}

#[test]
fn a_client_we_may_not_touch_stays_open() {
    let mut mock = MockBackend::new();
    let pid = mock.open_client(secs(60));
    mock.deny(pid);
    let mut rig = Rig::new(mock);
    rig.send(UiCommand::Stop(vec![1]));
    assert_eq!(rig.states(), ["Running"]);
    let error = &rig.errors()[0];
    assert_eq!(error.summary, "Roblox #1: Couldn't close that client");
    assert_eq!(error.code, "ERROR_ACCESS_DENIED (5)");
    assert_eq!(error.recovery, Some(Recovery::Stop(1)));
}

#[test]
fn a_client_that_survives_being_killed_is_reported() {
    let mut mock = MockBackend::new();
    let pid = mock.open_client(secs(60));
    mock.ignore_close(pid);
    mock.ignore_kill(pid);
    let mut rig = Rig::new(mock);
    rig.send(UiCommand::Stop(vec![1]));
    rig.run(secs(14));
    assert_eq!(rig.states(), ["Stopping"]);
    rig.run(secs(2));
    assert_eq!(rig.states(), ["Running"]);
    assert_eq!(rig.errors()[0].code, "STILL_RUNNING");
}

#[test]
fn stopping_a_waiting_launch_takes_only_that_one_off() {
    let mut mock = MockBackend::new();
    mock.lock_elsewhere();
    let mut rig = Rig::new(mock);
    rig.launch(3);
    assert_eq!(rig.states(), ["Preparing lock", "Queued", "Queued"]);
    rig.send(UiCommand::Stop(vec![1, 3]));
    assert_eq!(rig.states()[0], "Not started");
    rig.run(secs(20));
    assert_eq!(rig.states(), ["Not started", "Running", "Not started"]);
}

#[test]
fn stopping_a_launch_ends_its_process_when_it_shows_up() {
    let mut mock = MockBackend::new();
    mock.script(Outcome::Opens(secs(2)));
    mock.script(Outcome::NeverStarts);
    let mut rig = Rig::with(mock, instant);
    rig.send(UiCommand::Launch(places(&[1, 2])));
    rig.send(UiCommand::Stop(vec![1, 2]));
    rig.run(secs(2));
    assert_eq!(rig.state(1), exited(1, ExitCause::Forced));
    assert_eq!(rig.states()[1], "Stopping");
    rig.run(secs(9));
    let nothing = ExitInfo {
        code: None,
        cause: ExitCause::Stopped,
    };
    assert_eq!(rig.state(2), InstanceState::Exited(nothing));
}

#[test]
fn stopping_a_launch_that_closed_early_spares_the_next_client() {
    for way in [UiCommand::Stop(vec![1]), UiCommand::KillAll] {
        let mut mock = MockBackend::new();
        mock.script(Outcome::ClosesEarly {
            after: secs(1),
            code: 3,
        });
        let mut rig = Rig::new(mock);
        rig.launch(1);
        rig.run(secs(3));
        assert_eq!(rig.states(), ["Starting"]);
        rig.send(way);
        assert_eq!(rig.state(1), exited(3, ExitCause::Stopped));
        let by_hand = rig.mock().open_client(Duration::ZERO);
        rig.run(secs(20));
        assert!(rig.mock().is_open(by_hand));
    }
}

#[test]
fn killing_everything_empties_the_queue_and_reports_once() {
    let mut mock = MockBackend::new();
    for age in [90, 80, 70] {
        mock.open_client(secs(age));
    }
    let mut rig = Rig::new(mock);
    for id in [1, 2] {
        let pid = rig.pid(id);
        rig.mock().deny(pid);
    }
    rig.launch(2);
    rig.run(secs(1));
    rig.mock().open_client(Duration::ZERO);
    rig.send(UiCommand::KillAll);
    let errors = rig.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].summary, "2 clients couldn't be closed");
    rig.run(secs(20));
    let forced = exited(1, ExitCause::Forced);
    assert_eq!(rig.states()[..2], ["Running"; 2]);
    assert_eq!(rig.state(3), forced);
    assert_eq!(rig.state(4), forced);
    assert_eq!(rig.states()[4], "Not started");
    assert_eq!(rig.state(6), forced);
}

#[test]
fn nothing_starts_again_after_killing_everything() {
    let mut rig = Rig::with(MockBackend::new(), |config| {
        restarting(config);
        instant(config);
    });
    rig.launch(2);
    rig.run(secs(10));
    rig.send(UiCommand::SetWatching(false));
    rig.run(secs(2));
    let pid = rig.pid(1);
    rig.mock().exit(pid, CRASH);
    rig.send(UiCommand::Restart(vec![2]));
    rig.run(ms(300));
    rig.send(UiCommand::KillAll);
    rig.run(secs(60));
    assert!(rig.states().iter().all(|state| *state != "Running"));
    assert_eq!(rig.mock().launches.len(), 2);
}

// Starting again

#[test]
fn restarting_opens_the_same_place_again() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Launch(places(&[7])));
    rig.run(secs(10));
    let before = rig.pid(1);
    rig.send(UiCommand::Restart(vec![1]));
    assert_eq!(rig.states(), ["Stopping"]);
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"]);
    assert_ne!(rig.pid(1), before);
    assert_eq!(rig.launched(), ["Place 7", "Place 7"]);

    let pid = rig.pid(1);
    rig.mock().exit(pid, 0);
    rig.run(secs(1));
    assert_eq!(rig.state(1), exited(0, ExitCause::Closed));
    rig.send(UiCommand::Restart(vec![1]));
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"]);
}

#[test]
fn a_restart_can_be_called_off_while_the_client_closes() {
    let ways = [UiCommand::CancelQueue, UiCommand::Stop(vec![1])];
    for way in ways {
        let mut rig = Rig::new(MockBackend::new());
        rig.launch(1);
        rig.run(secs(10));
        rig.send(UiCommand::Restart(vec![1]));
        rig.send(way);
        rig.run(secs(20));
        assert_eq!(rig.states(), ["Exited"]);
        assert_eq!(rig.mock().launches.len(), 1);
    }
}

#[test]
fn restarting_an_adopted_client_makes_it_ours() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    rig.send(UiCommand::Restart(vec![1]));
    rig.run(secs(10));
    assert_eq!(rig.states(), ["Running"]);
    assert_eq!(rig.launched(), ["Roblox home"]);
    let view = rig.view(1);
    assert!(!view.adopted);
    assert_eq!(view.place.as_deref(), Some("Roblox home"));
}

fn restarting(config: &mut Config) {
    config.rules.auto_restart.enabled = true;
    config.rules.auto_restart.max_retries = 2;
}

#[test]
fn failed_launches_are_tried_again_with_growing_waits() {
    let mut mock = MockBackend::new();
    for _ in 0..3 {
        mock.script(Outcome::ClosesEarly {
            after: secs(1),
            code: 3,
        });
    }
    let mut rig = Rig::with(mock, restarting);
    rig.launch(1);
    for (attempt, wait) in [(1, secs(2)), (2, secs(4))] {
        rig.run_until(|rig| rig.states() == ["Failed"]);
        assert_eq!(rig.view(1).retry, Some(Retry { attempt, of: 2 }));
        assert!(rig.errors().is_empty());
        assert_eq!(rig.run_until(|rig| rig.states() == ["Starting"]), wait);
    }
    rig.run_until(|rig| rig.states() == ["Failed"]);
    assert_eq!(rig.view(1).retry, None);
    assert_eq!(rig.errors().len(), 1);
    rig.run(secs(600));
    assert_eq!(rig.mock().launches.len(), 3);
}

#[test]
fn crashes_are_restarted_and_a_long_run_resets_the_count() {
    let mut mock = MockBackend::new();
    for after in [secs(10), secs(11 * 60), secs(10), secs(10)] {
        mock.script(Outcome::Crashes { after, code: CRASH });
    }
    let mut rig = Rig::with(mock, restarting);
    rig.launch(1);
    for attempt in [1, 1, 2] {
        rig.run_until(|rig| rig.states() == ["Running"]);
        rig.run_until(|rig| rig.states() == ["Exited"]);
        assert_eq!(rig.state(1), exited(CRASH, ExitCause::Closed));
        assert_eq!(rig.view(1).retry, Some(Retry { attempt, of: 2 }));
    }
    rig.run_until(|rig| rig.states() == ["Running"]);
    rig.run_until(|rig| rig.states() == ["Exited"]);
    assert_eq!(rig.view(1).retry, None);
    let text = "Roblox #1 keeps closing, so it isn't started again after 2 restarts";
    assert_eq!(rig.notices(), [Notice::Warning(text.into())]);
}

#[test]
fn only_crashes_of_our_own_clients_are_restarted() {
    let mut mock = MockBackend::new();
    let adopted = mock.open_client(secs(60));
    let mut rig = Rig::with(mock, restarting);
    rig.launch(2);
    rig.run(secs(15));
    let normal = rig.pid(2);
    rig.mock().exit(adopted, CRASH);
    rig.mock().exit(normal, 0);
    rig.send(UiCommand::Stop(vec![3]));
    rig.run(secs(60));
    assert_eq!(rig.states(), ["Exited"; 3]);
    assert_eq!(rig.mock().launches.len(), 2);
}

#[test]
fn a_planned_restart_can_be_called_off() {
    let off = |rig: &mut Rig| rig.configure(|c| c.rules.auto_restart.enabled = false);
    let stop = |rig: &mut Rig| rig.send(UiCommand::Stop(vec![1]));
    let cancel = |rig: &mut Rig| rig.send(UiCommand::CancelQueue);
    let ways: [fn(&mut Rig); 3] = [off, stop, cancel];
    for way in ways {
        let mut mock = MockBackend::new();
        mock.script(Outcome::Crashes {
            after: secs(5),
            code: CRASH,
        });
        let mut rig = Rig::with(mock, restarting);
        rig.launch(1);
        rig.run_until(|rig| rig.view(1).retry.is_some());
        way(&mut rig);
        assert_eq!(rig.view(1).retry, None);
        rig.run(secs(60));
        assert_eq!(rig.mock().launches.len(), 1);
    }
}

#[test]
fn waits_between_restarts_have_a_limit() {
    // The second one would be longer than a `Duration` can hold.
    for (retries, backoff) in [(9, 2.0), (900, 1e9)] {
        let mut mock = MockBackend::new();
        mock.script(Outcome::Crashes {
            after: secs(5),
            code: CRASH,
        });
        let mut rig = Rig::with(mock, |config| {
            restarting(config);
            config.rules.auto_restart.max_retries = 1_000;
            config.rules.auto_restart.backoff = backoff;
        });
        rig.launch(1);
        rig.engine.rows[0].retries = retries;
        rig.run_until(|rig| rig.view(1).retry.is_some());
        assert_eq!(rig.run_until(|rig| rig.states() == ["Starting"]), secs(300));
    }
}

// Windows

#[test]
fn windows_are_arranged_once_the_whole_batch_is_open() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Launch(LaunchOrder {
        tile: true,
        ..order(3)
    }));
    rig.run_until(|rig| rig.states() == ["Running"; 3]);
    assert!(rig.mock().tiled.is_empty());
    rig.run(secs(1));
    let windows: Vec<isize> = [1, 2, 3].map(|id| rig.pid(id) as isize * 16).to_vec();
    assert_eq!(rig.mock().tiled, [(windows, TileLayout::Grid)]);
    rig.run(secs(30));
    assert_eq!(rig.mock().tiled.len(), 1);
}

#[test]
fn held_launches_are_arranged_after_their_own_start() {
    let mut rig = Rig::with(MockBackend::new(), instant);
    rig.send(UiCommand::Launch(LaunchOrder {
        hold: true,
        tile: true,
        ..order(2)
    }));
    rig.launch(1);
    rig.run(secs(10));
    assert!(rig.mock().tiled.is_empty());
    rig.send(UiCommand::StartQueue);
    rig.run(secs(10));
    assert_eq!(rig.mock().tiled.len(), 1);
}

#[test]
fn a_cancelled_batch_isnt_arranged() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Launch(LaunchOrder {
        tile: true,
        ..order(3)
    }));
    rig.run(secs(3));
    rig.send(UiCommand::CancelQueue);
    rig.run(secs(20));
    assert!(rig.mock().tiled.is_empty());
}

#[test]
fn arranging_nothing_says_so() {
    let mut rig = Rig::new(MockBackend::new());
    rig.send(UiCommand::Tile(TileLayout::Cascade));
    let text = "No Roblox windows are open to arrange";
    assert_eq!(rig.notices(), [Notice::Warning(text.into())]);
}

#[test]
fn windows_are_numbered_and_get_their_name_back() {
    let mut mock = MockBackend::new();
    let first = mock.open_client(secs(90));
    let renamed = mock.open_client(secs(80));
    let third = mock.open_client(secs(70));
    let window = mock.scan(Duration::ZERO).unwrap()[1].window.unwrap();
    mock.set_title(window, "My farm");
    let mut rig = Rig::with(mock, |config| config.behavior.number_windows = true);
    assert_eq!(rig.mock().title(first), Some("Roblox #1"));
    assert_eq!(rig.mock().title(renamed), Some("My farm"));
    assert_eq!(rig.mock().title(third), Some("Roblox #3"));
    rig.configure(|config| config.behavior.number_windows = false);
    assert_eq!(rig.mock().title(first), Some("Roblox"));
    assert_eq!(rig.mock().title(renamed), Some("My farm"));
}

#[test]
fn clients_in_the_background_are_slowed_down_until_we_quit() {
    use Priority::{BelowNormal, Normal};
    let mut mock = MockBackend::new();
    let pids = [90, 80, 70].map(|age| mock.open_client(secs(age)));
    let mut rig = Rig::with(mock, |config| {
        config.behavior.lower_background_priority = true;
    });
    let priorities = |rig: &mut Rig| pids.map(|pid| rig.mock().priorities.get(&pid).copied());
    // Another program is in front, so nothing changes.
    assert_eq!(priorities(&mut rig), [None; 3]);
    rig.mock().front = Some(pids[1]);
    rig.run(secs(1));
    let lowered = Some(BelowNormal);
    assert_eq!(priorities(&mut rig), [lowered, None, lowered]);
    rig.mock().front = Some(pids[0]);
    rig.run(secs(1));
    assert_eq!(priorities(&mut rig), [Some(Normal), lowered, lowered]);
    rig.engine.shutdown();
    assert_eq!(priorities(&mut rig), [Some(Normal); 3]);
    assert!(!rig.mock().holds_lock());
}

#[test]
fn settling_saves_at_once_and_goes_on() {
    let mut rig = Rig::new(MockBackend::new());
    rig.configure(|config| config.rules.stagger_ms = 1234);
    assert!(rig.mock().saved.is_empty(), "more changes may follow");
    rig.send(UiCommand::Settle);
    assert_eq!(rig.mock().saved[0].rules.stagger_ms, 1234);
    assert!(rig.mock().holds_lock());
    let answers = rig.take(|event| (event == UiEvent::Settled).then_some(()));
    assert_eq!(answers.len(), 1);
}

#[test]
fn a_client_that_closed_early_leaves_the_next_window_to_its_own_launch() {
    let mut mock = MockBackend::new();
    // Gone in the same scan that sees the second client for the first time.
    mock.script(Outcome::ClosesEarly {
        after: secs(2),
        code: 1,
    });
    let mut rig = Rig::new(mock);
    // Windows doesn't say which process a link started.
    rig.send(UiCommand::Launch(places(&[1, 2])));
    rig.run(secs(20));
    assert_eq!(rig.states(), ["Failed", "Running"]);
}

#[test]
fn a_report_leaves_the_clients_as_they_are() {
    for on in [true, false] {
        let mut mock = MockBackend::new();
        let front = mock.open_client(secs(90));
        mock.open_client(secs(80));
        mock.front = Some(front);
        let window = mock.scan(Duration::ZERO).unwrap()[0].window.unwrap();
        mock.set_title(window, "Roblox #7");
        let mut config = Config::default();
        config.behavior.number_windows = on;
        config.behavior.lower_background_priority = on;
        let loaded = Loaded { config, note: None };
        let mut engine = Engine::new(mock, loaded, LogRing::default(), CancelFlag::default());

        let report: serde_json::Value = serde_json::from_str(&engine.survey()).unwrap();
        assert_eq!(report["clients"].as_array().unwrap().len(), 2);
        assert_eq!(report["settings"]["behavior"]["number_windows"], on);
        let mock = &engine.backend;
        assert_eq!(mock.title(front), Some("Roblox #7"));
        assert!(mock.priorities.is_empty());
        assert!(!mock.holds_lock());
    }
}

#[test]
fn focusing_reports_windows_that_are_gone() {
    let mut mock = MockBackend::new();
    let pid = mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    rig.send(UiCommand::Focus(1));
    assert_eq!(rig.mock().focused, [pid]);
    rig.mock().focus_error = Some(BackendError::WindowGone);
    rig.send(UiCommand::Focus(1));
    assert_eq!(rig.errors()[0].recovery, Some(Recovery::Refresh));
}

#[test]
fn quits_once_after_the_last_client_closes() {
    let quits = |rig: &mut Rig| {
        rig.take(|event| (event == UiEvent::QuitRequested).then_some(()))
            .len()
    };
    let mut rig = Rig::with(MockBackend::new(), |config| {
        config.behavior.quit_with_roblox = true;
    });
    rig.run(secs(10));
    assert_eq!(quits(&mut rig), 0);
    rig.launch(1);
    rig.run(secs(10));
    rig.send(UiCommand::Restart(vec![1]));
    rig.run(secs(10));
    assert_eq!(quits(&mut rig), 0);
    rig.send(UiCommand::Stop(vec![1]));
    rig.run(secs(10));
    assert_eq!(quits(&mut rig), 1);
}

// Settings and events

#[test]
fn quick_changes_end_up_in_one_write() {
    let mut rig = Rig::new(MockBackend::new());
    for stagger in [1_000, 1_500, 3_000] {
        rig.configure(|config| config.rules.stagger_ms = stagger);
        rig.run(ms(90));
    }
    assert!(rig.mock().saved.is_empty());
    rig.run(ms(100));
    assert_eq!(rig.mock().saved.len(), 1);
    assert_eq!(rig.mock().saved[0].rules.stagger_ms, 3_000);
    rig.configure(|config| config.rules.stagger_ms = 500);
    rig.engine.shutdown();
    assert_eq!(rig.mock().saved.len(), 2);
}

#[test]
fn settings_that_couldnt_be_saved_can_be_sent_again() {
    let mut rig = Rig::new(MockBackend::new());
    rig.mock().save_error = Some(os(Action::SaveSettings, 112));
    rig.configure(|config| config.rules.stagger_ms = 500);
    rig.run(secs(1));
    let error = rig.errors().remove(0);
    assert_eq!(error.recovery, Some(Recovery::SaveSettings));
    let audited = |rig: &Rig| rig.engine.audit.clone().and_then(|audit| audit.last_error);
    assert_eq!(audited(&rig), Some(error));
    rig.mock().save_error = None;
    rig.configure(|_| {});
    rig.run(secs(1));
    assert_eq!(rig.mock().saved.len(), 1);
    assert_eq!(audited(&rig), None);
}

#[test]
fn an_unreadable_settings_file_is_never_overwritten() {
    let error = os(Action::SaveSettings, 32);
    let note = Some(LoadNote::Locked(error));
    let mut rig = Rig::load(MockBackend::new(), Config::default(), note);
    let summary = "Your settings file can't be opened";
    assert_eq!(rig.errors()[0].summary, summary);
    rig.configure(|config| config.rules.stagger_ms = 500);
    rig.run(secs(1));
    rig.engine.shutdown();
    assert!(rig.mock().saved.is_empty());
    assert_eq!(rig.errors()[0].summary, summary);
}

#[test]
fn upgraded_settings_are_saved_in_the_new_format() {
    let backup = PathBuf::from("C:/x/settings.v1.json");
    let note = Some(LoadNote::Upgraded { from: 1, backup });
    let mut rig = Rig::load(MockBackend::new(), Config::default(), note);
    rig.run(secs(1));
    assert_eq!(rig.mock().saved.len(), 1);
    let text = "Settings moved to the new format. The old file is kept as settings.v1.json.";
    assert_eq!(rig.notices(), [done(text)]);
}

#[test]
fn the_startup_entry_and_the_option_agree() {
    let autostarts = |rig: &mut Rig| {
        rig.take(|event| match event {
            UiEvent::Autostart(on) => Some(on),
            _ => None,
        })
    };
    let mut mock = MockBackend::new();
    mock.autostart = true;
    let mut rig = Rig::new(mock);
    assert_eq!(autostarts(&mut rig), [true]);
    assert!(rig.engine.config.behavior.start_with_windows);

    rig.configure(|config| config.behavior.start_with_windows = false);
    assert!(!rig.mock().autostart);
    rig.mock().autostart_error = Some(os(Action::ChangeAutostart, 5));
    rig.configure(|config| config.behavior.start_with_windows = true);
    assert!(!rig.engine.config.behavior.start_with_windows);
    assert_eq!(autostarts(&mut rig), [false]);
}

#[test]
fn a_new_player_path_is_checked() {
    let mut rig = Rig::new(MockBackend::new());
    rig.events.clear();
    let path = PathBuf::from("C:/new/RobloxPlayerBeta.exe");
    rig.configure(|config| config.client.exe = Some(path.clone()));
    let players = rig.take(|event| match event {
        UiEvent::Player(status) => Some(status),
        _ => None,
    });
    assert_eq!(players, [PlayerStatus::Chosen(path)]);
}

#[test]
fn exporting_writes_the_report() {
    let mut rig = Rig::new(MockBackend::new());
    let path = PathBuf::from("C:/out/report.txt");
    rig.send(UiCommand::Export(path.clone()));
    let (to, text) = rig.mock().files[0].clone();
    assert_eq!(to, path);
    assert!(!text.is_empty());
    assert_eq!(rig.notices(), [done("Saved report.txt")]);
    rig.mock().write_error = Some(os(Action::WriteBundle, 112));
    rig.send(UiCommand::Export(path));
    assert_eq!(rig.errors()[0].recovery, Some(Recovery::ExportAgain));
}

#[test]
fn names_are_trimmed_and_never_hold_a_login() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    rig.send(UiCommand::Rename(1, "  Farm account  ".into()));
    assert_eq!(rig.view(1).label, "Farm account");
    rig.send(UiCommand::Rename(1, "   ".into()));
    rig.send(UiCommand::Rename(
        1,
        "_|WARNING:-DO-NOT-SHARE-THIS.|_ABC123".into(),
    ));
    assert_eq!(rig.view(1).label, "Farm account");
    assert_eq!(rig.notices().len(), 1);
    assert_eq!(rig.logged("ABC123"), 0);
}

#[test]
fn finished_clients_can_be_dismissed_and_old_ones_go_by_themselves() {
    let mut rig = Rig::with(MockBackend::new(), instant);
    rig.launch(60);
    rig.send(UiCommand::CancelQueue);
    assert_eq!(rig.engine.rows.len(), MAX_FINISHED + 4);
    let all: Vec<InstanceId> = rig.engine.rows.iter().map(|row| row.id).collect();
    rig.send(UiCommand::Dismiss(all));
    assert_eq!(rig.states(), ["Starting"; 4]);
    assert_eq!(rig.engine.snapshot().batch.len(), 4);
}

#[test]
fn only_news_is_sent() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    let snapshots = |rig: &mut Rig| {
        rig.take(|event| match event {
            UiEvent::Snapshot(snapshot) => Some(*snapshot),
            _ => None,
        })
    };
    assert_eq!(snapshots(&mut rig).len(), 1);
    rig.send(UiCommand::SetWatching(false));
    rig.run(secs(2));
    rig.events.clear();
    rig.run(secs(60));
    assert!(rig.events.is_empty());
    rig.send(UiCommand::SetWatching(true));
    rig.run(secs(10));
    let seen = snapshots(&mut rig);
    assert!(seen.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
fn waiting_events_dont_pile_up() {
    let mut mock = MockBackend::new();
    mock.open_client(secs(60));
    let mut rig = Rig::new(mock);
    for second in 1..=60 {
        rig.engine
            .handle(UiCommand::Tile(TileLayout::Grid), secs(second));
        rig.engine.notify(done(&format!("{second}")));
        rig.engine.tick(secs(second));
    }
    let waiting = &rig.engine.outbox;
    let count = |pick: fn(&UiEvent) -> bool| waiting.iter().filter(|e| pick(e)).count();
    assert_eq!(count(|event| matches!(event, UiEvent::Snapshot(_))), 1);
    assert_eq!(count(|event| matches!(event, UiEvent::Audit(_))), 1);
    assert_eq!(count(|event| matches!(event, UiEvent::Log(_))), 1);
    assert_eq!(
        count(|event| matches!(event, UiEvent::Notice(_))),
        MAX_NOTICES
    );

    rig.tick(secs(61));
    let lines = rig.log.since(0);
    let sent = rig.take(|event| match event {
        UiEvent::Log(lines) => Some(lines),
        _ => None,
    });
    assert_eq!(sent.concat(), lines);
}

#[test]
fn the_report_is_available_before_the_first_scan() {
    let engine = Engine::new(
        MockBackend::new(),
        Loaded {
            config: Config::default(),
            note: None,
        },
        LogRing::default(),
        CancelFlag::default(),
    );
    assert!(!engine.report().is_empty());
}

/// Uses everything in a random order and checks what must hold after each step.
#[test]
fn random_use_keeps_every_rule() {
    for seed in 1..=12u64 {
        println!("seed {seed}");
        let mut state = seed;
        let mut pick = |n: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) % n
        };
        let mut rig = Rig::with(MockBackend::new(), |config| {
            restarting(config);
            config.rules.stagger_ms = seed % 3 * 700;
            config.rules.max_concurrent = seed as u32 % 4 + 1;
            config.behavior.number_windows = seed % 2 == 0;
            config.behavior.lower_background_priority = true;
            config.behavior.quit_with_roblox = true;
        });
        for _ in 0..400 {
            match pick(6) {
                0 => rig.mock().script(Outcome::NeverStarts),
                1 => rig.mock().script(Outcome::Updates(ms(pick(4_000)))),
                2 => rig.mock().script(Outcome::ClosesEarly {
                    after: ms(pick(4_000)),
                    code: 1,
                }),
                3 => rig.mock().script(Outcome::Crashes {
                    after: ms(pick(20_000)),
                    code: CRASH,
                }),
                _ => {}
            }
            match pick(12) {
                0 => rig.mock().lock_elsewhere(),
                1 => rig.mock().lock_failing(8),
                2 => rig.mock().free_lock(),
                3 => {
                    rig.mock().open_client(secs(pick(100)));
                }
                4 => rig.cancel.raise(),
                _ => {}
            }
            let ids: Vec<InstanceId> = rig
                .engine
                .rows
                .iter()
                .map(|row| row.id)
                .filter(|_| pick(3) == 0)
                .collect();
            let first = ids.first().copied().unwrap_or(99);
            let command = match pick(16) {
                0..=3 => UiCommand::Launch(LaunchOrder {
                    hold: pick(3) == 0,
                    tile: pick(2) == 0,
                    ..order(pick(5) as usize)
                }),
                4 => UiCommand::Launch(places(&[1, 2])),
                5 => UiCommand::StartQueue,
                6 => UiCommand::CancelQueue,
                7 | 8 => UiCommand::Restart(ids),
                9 | 10 => UiCommand::Stop(ids),
                11 => UiCommand::KillAll,
                12 => UiCommand::Dismiss(ids),
                13 => UiCommand::SetWatching(pick(2) == 0),
                14 => UiCommand::SetLock(pick(2) == 0),
                _ => UiCommand::Focus(first),
            };
            rig.send(command);
            check_rules(&rig.engine);
            rig.run(ms(pick(3_000)));
            check_rules(&rig.engine);
        }
        rig.mock().free_lock();
        rig.send(UiCommand::KillAll);
        rig.run(secs(30));
        let now = rig.engine.now;
        let open = rig.mock().scan(now).unwrap();
        assert!(open.is_empty(), "seed {seed} left {} open", open.len());
        assert!(rig.engine.rows.iter().all(|row| row.state.is_finished()));
    }
}

fn check_rules(engine: &Engine<MockBackend>) {
    let rows = &engine.rows;
    let unique = |mut of: Vec<u32>| {
        let all = of.len();
        of.sort_unstable();
        of.dedup();
        of.len() == all
    };
    assert!(unique(rows.iter().map(|row| row.number).collect()));
    assert!(unique(rows.iter().filter_map(Row::pid).collect()));
    let count = |state: InstanceState| rows.iter().filter(|row| row.state == state).count();
    let slots = rows.iter().filter(|row| row.state.holds_launch_slot());
    assert!(slots.count() <= engine.config.rules.max_concurrent as usize);
    assert_eq!(
        count(InstanceState::PreparingLock),
        usize::from(engine.preparing.is_some())
    );
    let waits = engine.queue.held() > 0 || engine.queue.next_due().is_some();
    assert_eq!(waits, count(InstanceState::Queued) > 0);
    for row in rows {
        assert_eq!(row.stop.is_some(), row.state == InstanceState::Stopping);
        assert!(row.retry_at.is_none() || row.state.is_finished());
        assert!(row.process.is_none() || !row.state.is_finished());
        assert!(row.process.is_some() || row.state != InstanceState::Running);
        assert!(row.lost.is_none() || row.waits_for_process());
    }
}
