//! Named states for `--scene`, headless pictures and tests.

use crate::app;
use crate::backend::{
    Audit, Features, InstanceView, LockStatus, Notice, PlayerStatus, Retry, Snapshot, SystemInfo,
    UiEvent,
};
use crate::config::{Config, Profile};
use crate::error::{Action, BackendError, ErrorInfo, Recovery};
use crate::instance::{ExitCause, ExitInfo, InstanceId, InstanceState};
use crate::logging::{LogLine, Severity};
use crate::state::{Drawer, Modal, Page, Ui};
use crate::views::profile_editor::ProfileForm;
use crate::worker::channel;
use chrono::{Local, TimeDelta};
use rune::{App, AppSpec};
use std::time::Duration;

pub type Scene = (&'static str, fn(&mut Ui));

pub const SCENES: &[Scene] = &[
    ("instances_populated", instances_populated),
    ("instances_checked", instances_checked),
    ("empty_state", empty_state),
    ("loading", loading),
    ("diagnostics_error_drawer", diagnostics_error_drawer),
    ("queue_active", queue_active),
    ("narrow_window", instances_populated),
    ("profiles", profiles),
    ("profiles_empty", profiles_empty),
    ("profile_editor", profile_editor),
    ("settings", settings),
    ("launch_dialog", launch_dialog),
    ("inspector", inspector),
    ("error_inspector", error_inspector),
    ("confirm_kill_all", confirm_kill_all),
    ("toasts", toasts),
];

/// Does what `--snap`, `--tree` and Rune's other headless options ask for.
pub fn render() {
    let spec = AppSpec {
        init: blank,
        scenes: SCENES,
        ..app::spec()
    };
    App::new(spec).run();
}

/// A window whose commands go nowhere.
fn blank() -> Ui {
    let (link, end) = channel();
    // Dropping this end would turn every press into an error about a stopped worker.
    std::mem::forget(end);
    Ui::new(link, Config::default())
}

fn failure() -> ErrorInfo {
    BackendError::ClosedEarly { code: Some(1) }.info(Some(Recovery::Relaunch(5)))
}

fn lock_blocked() -> ErrorInfo {
    BackendError::LockHeldElsewhere.info(Some(Recovery::TakeLock))
}

fn client(id: InstanceId, label: &str, state: InstanceState) -> InstanceView {
    InstanceView {
        id,
        label: label.into(),
        state,
        adopted: false,
        place: None,
        pid: None,
        path: String::new(),
        has_window: false,
        uptime: None,
        memory: None,
        cpu: None,
        retry: None,
    }
}

fn running(
    id: InstanceId,
    label: &str,
    pid: u32,
    place: Option<&str>,
    minutes: u64,
) -> InstanceView {
    InstanceView {
        place: place.map(Into::into),
        pid: Some(pid),
        path: r"C:\Users\[user]\AppData\Local\Roblox\Versions\version-b1f6a2c7d0e94833\RobloxPlayerBeta.exe".into(),
        has_window: true,
        uptime: Some(Duration::from_secs(minutes * 60 + u64::from(pid) % 60)),
        memory: Some((900 + u64::from(pid) % 700) << 20),
        cpu: Some(2.0 + (pid % 40) as f32 / 10.0),
        ..client(id, label, InstanceState::Running)
    }
}

fn clients() -> Vec<InstanceView> {
    vec![
        running(1, "Main", 18244, Some("Place 920587237"), 134),
        running(
            2,
            "Trading alt",
            9032,
            Some("Place 920587237 · private server"),
            47,
        ),
        InstanceView {
            adopted: true,
            ..running(3, "Roblox #3", 21760, None, 12)
        },
        InstanceView {
            place: Some("Place 6284583030".into()),
            pid: Some(23108),
            uptime: Some(Duration::from_secs(6)),
            memory: Some(212 << 20),
            cpu: Some(9.4),
            ..client(4, "Farm 1", InstanceState::Spawning)
        },
        InstanceView {
            place: Some("Place 6284583030".into()),
            ..client(5, "Farm 2", InstanceState::Failed(failure()))
        },
        InstanceView {
            place: Some("Roblox home".into()),
            retry: Some(Retry { attempt: 1, of: 3 }),
            ..client(
                6,
                "Test client",
                InstanceState::Exited(ExitInfo {
                    code: Some(0xC000_0005),
                    cause: ExitCause::Closed,
                }),
            )
        },
    ]
}

fn snapshot(instances: Vec<InstanceView>, lock: LockStatus) -> Snapshot {
    Snapshot {
        instances,
        lock,
        watching: true,
        batch: Vec::new(),
        held: 0,
    }
}

fn held() -> LockStatus {
    LockStatus::Held {
        since: Local::now() - TimeDelta::minutes(141),
    }
}

fn log() -> Vec<LogLine> {
    let lines = [
        (Severity::Info, None, "MultiRoblox started"),
        (Severity::Info, None, "Holding the Roblox lock"),
        (
            Severity::Info,
            Some(3),
            "Found Roblox #3 already running (PID 21760)",
        ),
        (Severity::Info, Some(1), "Main is running (PID 18244)"),
        (Severity::Info, Some(2), "Trading alt is running (PID 9032)"),
        (
            Severity::Warn,
            Some(6),
            "Test client closed unexpectedly, exit code 0xC0000005",
        ),
        (
            Severity::Info,
            Some(6),
            "Launching Test client again in 4s (1 of 3)",
        ),
        (Severity::Info, Some(4), "Starting Farm 1"),
        (
            Severity::Error,
            Some(5),
            "Farm 2: Roblox closed before its window opened, CLOSED_EARLY exit 1",
        ),
    ];
    let start = Local::now() - TimeDelta::seconds(90);
    lines
        .into_iter()
        .zip(1_u32..)
        .map(|((severity, instance, text), n)| LogLine {
            seq: n.into(),
            at: start + TimeDelta::milliseconds(i64::from(n) * 9_137),
            severity,
            instance,
            text: text.into(),
        })
        .collect()
}

fn feed(s: &mut Ui, events: impl IntoIterator<Item = UiEvent>) {
    for event in events {
        s.apply(event, 0.0);
    }
}

/// What the worker reports before anything about clients.
fn start(s: &mut Ui) {
    feed(
        s,
        [
            UiEvent::System(SystemInfo {
                elevated: false,
                features: Features {
                    simulated: false,
                    tiling: true,
                    autostart: true,
                },
            }),
            UiEvent::Player(PlayerStatus::Found(
                r"C:\Users\[user]\AppData\Local\Roblox\Versions\version-b1f6a2c7d0e94833\RobloxPlayerBeta.exe".into(),
            )),
        ],
    );
}

pub fn instances_populated(s: &mut Ui) {
    start(s);
    feed(
        s,
        [
            UiEvent::Snapshot(Box::new(snapshot(clients(), held()))),
            UiEvent::Log(log()),
        ],
    );
}

fn instances_checked(s: &mut Ui) {
    instances_populated(s);
    s.toggle_row(1);
    s.toggle_row(5);
}

fn empty_state(s: &mut Ui) {
    start(s);
    feed(
        s,
        [UiEvent::Snapshot(Box::new(snapshot(Vec::new(), held())))],
    );
}

fn loading(_: &mut Ui) {}

fn diagnostics_error_drawer(s: &mut Ui) {
    start(s);
    let error = lock_blocked();
    feed(
        s,
        [
            UiEvent::Snapshot(Box::new(snapshot(
                clients(),
                LockStatus::Blocked(error.clone()),
            ))),
            UiEvent::Audit(Box::new(Audit {
                scanned_at: Local::now(),
                scan_took: Duration::from_micros(3_420),
                launched: vec![18244, 9032, 23108],
                adopted: vec![21760],
                last_error: Some(error),
            })),
            UiEvent::Log(log()),
        ],
    );
    s.page = Page::Diagnostics;
    s.drawer = Drawer::Open;
}

fn queue_active(s: &mut Ui) {
    start(s);
    let states = [
        InstanceState::Running,
        InstanceState::Failed(failure()),
        InstanceState::Spawning,
        InstanceState::PreparingLock,
        InstanceState::Queued,
        InstanceState::Queued,
    ];
    let instances: Vec<_> = states
        .into_iter()
        .zip(1..)
        .map(|(state, id)| InstanceView {
            place: Some("Place 6284583030".into()),
            ..client(id, &format!("Farm {id}"), state)
        })
        .collect();
    let batch = instances.iter().map(|client| client.id).collect();
    feed(
        s,
        [UiEvent::Snapshot(Box::new(Snapshot {
            batch,
            ..snapshot(instances, held())
        }))],
    );
    s.page = Page::Queue;
}

fn profiles(s: &mut Ui) {
    instances_populated(s);
    for profile in [
        Profile {
            alias: "Farm".into(),
            link: Some("roblox://placeId=6284583030".into()),
            windows: 4,
            stagger_ms: Some(3500),
            tile: true,
            tags: vec!["farm".into(), "overnight".into()],
            notes: "Lower the graphics level in each window first.".into(),
            ..Profile::default()
        },
        Profile {
            alias: "Trading".into(),
            link: Some("roblox://placeId=920587237&linkCode=555".into()),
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

fn launch_dialog(s: &mut Ui) {
    profiles(s);
    s.page = Page::Instances;
    s.open_launch();
}

fn inspector(s: &mut Ui) {
    instances_populated(s);
    s.inspect(1);
}

fn error_inspector(s: &mut Ui) {
    instances_populated(s);
    s.modal = Some(Modal::Error(failure()));
}

pub fn confirm_kill_all(s: &mut Ui) {
    instances_populated(s);
    s.modal = Some(Modal::KillAll);
}

fn toasts(s: &mut Ui) {
    instances_populated(s);
    let denied = BackendError::Os {
        action: Action::CloseClient,
        code: 5,
    };
    feed(
        s,
        [
            Notice::Error(denied.info(Some(Recovery::Stop(3)))),
            Notice::Warning("The Roblox window list was empty, so nothing was tiled".into()),
            Notice::Done("Saved the diagnostics report".into()),
        ]
        .map(UiEvent::Notice),
    );
}
