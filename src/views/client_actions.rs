//! What can be done with one client, why it can't be done right now, and the buttons in its row.

use crate::backend::InstanceView;
use crate::components::{Button, icons};
use crate::error::Recovery;
use crate::instance::{InstanceId, InstanceState};
use crate::state::{Ui, recovery_label};
use rune::{Color, El, Icon, Tx};

pub const OPENS_HOME: &str = "It opens the Roblox home screen, because its place isn't known";

pub fn focus_blocked(client: &InstanceView) -> Option<&'static str> {
    match client.state {
        InstanceState::Queued | InstanceState::PreparingLock => Some("It hasn't started yet"),
        InstanceState::Spawning if !client.has_window => Some("Its window hasn't opened yet"),
        InstanceState::Running | InstanceState::Stopping if !client.has_window => {
            Some("It has no window to bring to the front")
        }
        InstanceState::Spawning | InstanceState::Running | InstanceState::Stopping => None,
        InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => {
            Some("It isn't running")
        }
    }
}

pub fn restart_blocked(state: &InstanceState) -> Option<&'static str> {
    match state {
        InstanceState::Queued | InstanceState::PreparingLock => {
            Some("It is waiting in the launch queue")
        }
        InstanceState::Stopping => Some("It is closing"),
        InstanceState::Idle
        | InstanceState::Spawning
        | InstanceState::Running
        | InstanceState::Exited(_)
        | InstanceState::Failed(_) => None,
    }
}

/// What a failed client needs before launching it again can work.
pub fn first_step(s: &Ui, client: &InstanceView) -> Option<Recovery> {
    let InstanceState::Failed(error) = &client.state else {
        return None;
    };
    error
        .recovery
        .filter(|recovery| !matches!(recovery, Recovery::Relaunch(_)) && !s.is_settled(*recovery))
}

/// One of the icon buttons at the end of a row.
fn quick(
    key: &str,
    id: InstanceId,
    label: String,
    picture: &'static Icon,
    blocked: Option<&str>,
    act: impl Fn(&mut Ui, &mut Tx) + 'static,
) -> El {
    let open = blocked.is_none();
    let button = Button::new(label)
        .key(format!("{key}-{id}"))
        .icon(picture)
        .icon_only(true)
        .quiet()
        .small()
        .blocked(blocked)
        .on_press(act);
    if open {
        // The usual hover fill is the hovered row's own color.
        button
            .hover_fill(Color::WHITE.alpha(0.08))
            .press_fill(Color::WHITE.alpha(0.14))
    } else {
        button
    }
}

pub fn buttons(s: &Ui, client: &InstanceView) -> [El; 4] {
    let id = client.id;
    let inspect = quick(
        "inspect",
        id,
        format!("Inspect {}", client.label),
        &icons::INSPECT,
        None,
        move |s, _| s.inspect(id),
    );
    [
        focus_or_recover(s, client),
        restart(client),
        stop_or_dismiss(client),
        inspect,
    ]
}

fn recovery_icon(recovery: Recovery) -> &'static Icon {
    match recovery {
        Recovery::Relaunch(_) => &icons::LAUNCH,
        Recovery::Stop(_) => &icons::STOP,
        Recovery::TakeLock => &icons::LOCK,
        Recovery::SaveSettings => &icons::CHECK,
        Recovery::Refresh => &icons::REFRESH,
        Recovery::OpenLogs => &icons::DIAGNOSTICS,
        Recovery::ChoosePlayer => &icons::FOLDER,
        Recovery::OpenProfiles => &icons::PROFILES,
        Recovery::ExportAgain => &icons::EXPORT,
    }
}

/// The first step after a failure takes the place of Focus, which has nothing to focus then.
fn focus_or_recover(s: &Ui, client: &InstanceView) -> El {
    let id = client.id;
    let name = &client.label;
    match first_step(s, client) {
        Some(recovery) => quick(
            "recover",
            id,
            format!("{} for {name}", recovery_label(recovery)),
            recovery_icon(recovery),
            None,
            move |s, tx| s.recover(recovery, tx),
        ),
        None => quick(
            "focus",
            id,
            format!("Focus {name}"),
            &icons::FOCUS,
            focus_blocked(client),
            move |s, tx| s.focus_client(id, tx),
        ),
    }
}

fn restart(client: &InstanceView) -> El {
    let id = client.id;
    let name = &client.label;
    let (label, picture) = if client.state.is_finished() {
        (format!("Launch {name} again"), &icons::LAUNCH)
    } else {
        (format!("Restart {name}"), &icons::RESTART)
    };
    let blocked = restart_blocked(&client.state);
    let words = format!("{label}. {OPENS_HOME}");
    let button = quick("restart", id, label, picture, blocked, move |s, tx| {
        s.restart(vec![id], tx);
    });
    if client.adopted && blocked.is_none() {
        button.help(words)
    } else {
        button
    }
}

fn stop_or_dismiss(client: &InstanceView) -> El {
    let id = client.id;
    let name = &client.label;
    let stop = move |s: &mut Ui, tx: &mut Tx| s.stop(vec![id], tx);
    match client.state {
        InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => quick(
            "dismiss",
            id,
            format!("Dismiss {name}"),
            &icons::CLOSE,
            None,
            move |s, tx| s.dismiss(vec![id], tx),
        )
        .help(format!("Take {name} off the list")),
        InstanceState::Queued | InstanceState::PreparingLock => quick(
            "stop",
            id,
            format!("Cancel the launch of {name}"),
            &icons::STOP,
            None,
            stop,
        ),
        InstanceState::Spawning | InstanceState::Running => quick(
            "stop",
            id,
            format!("Terminate {name}"),
            &icons::STOP,
            None,
            stop,
        ),
        InstanceState::Stopping => Button::new(format!("Terminate {name}"))
            .key(format!("stop-{id}"))
            .icon_only(true)
            .quiet()
            .small()
            .busy(true)
            .help("It is closing")
            .on_press(stop),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{WIDE, click, open, sent, settle, shows};
    use crate::backend::{LockStatus, UiCommand};
    use crate::error::BackendError;
    use crate::scenes::instances_populated;
    use crate::views::instance_table::tests::{blocked, inspected, report};

    #[test]
    fn quick_actions_send_their_commands() {
        let (mut rt, end) = open(WIDE, instances_populated);
        for (key, command) in [
            ("focus-1", UiCommand::Focus(1)),
            ("restart-1", UiCommand::Restart(vec![1])),
            ("stop-1", UiCommand::Stop(vec![1])),
            ("stop-4", UiCommand::Stop(vec![4])),
            ("restart-5", UiCommand::Restart(vec![5])),
            ("dismiss-6", UiCommand::Dismiss(vec![6])),
        ] {
            click(&mut rt, key);
            assert_eq!(sent(&end), [command], "{key}");
        }
        click(&mut rt, "inspect-2");
        assert_eq!(inspected(&rt), Some(2));
    }

    #[test]
    fn actions_are_named_after_their_client() {
        let (rt, _end) = open(WIDE, instances_populated);
        for name in [
            "Focus Main",
            "Restart Main",
            "Terminate Main",
            "Inspect Main",
            "Launch Farm 2 again",
            "Dismiss Farm 2",
        ] {
            assert_eq!(rt.find_all_by_role("button", name).len(), 1, "{name}");
        }
        assert_eq!(rt.find_all_by_role("checkbox", "Select Main").len(), 1);
    }

    #[test]
    fn actions_that_make_no_sense_are_blocked() {
        let (mut rt, end) = open(WIDE, instances_populated);
        report(&rt, &end, |next| {
            next.instances[0].state = InstanceState::Queued;
            next.instances[1].state = InstanceState::Stopping;
        });
        settle(&mut rt);
        assert_eq!(rt.a11y_audit(), []);
        // 1 is queued, 2 is closing, 4 is starting and 5 has failed.
        for key in [
            "focus-1",
            "restart-1",
            "restart-2",
            "stop-2",
            "focus-4",
            "focus-5",
        ] {
            assert!(blocked(&rt, key), "{key}");
            let _ = rt.try_click(key);
        }
        settle(&mut rt);
        assert!(sent(&end).is_empty());
        for (key, command) in [
            ("stop-1", UiCommand::Stop(vec![1])),
            ("restart-4", UiCommand::Restart(vec![4])),
        ] {
            click(&mut rt, key);
            assert_eq!(sent(&end), [command], "{key}");
        }
        assert_eq!(
            rt.find_all_by_role("button", "Cancel the launch of Main")
                .len(),
            1
        );
    }

    #[test]
    fn a_failure_offers_its_own_way_out() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let locked = BackendError::LockHeldElsewhere.info(Some(Recovery::TakeLock));
        report(&rt, &end, |next| {
            next.instances[4].state = InstanceState::Failed(locked.clone());
            next.lock = LockStatus::Blocked(locked);
        });
        settle(&mut rt);
        assert!(!shows(&rt, "focus-5"));
        assert_eq!(
            rt.find_all_by_role("button", "Take the lock for Farm 2")
                .len(),
            1
        );
        click(&mut rt, "recover-5");
        assert_eq!(sent(&end), [UiCommand::SetLock(true)]);
        assert!(shows(&rt, "restart-5"), "launching again stays possible");
        report(&rt, &end, |next| {
            next.lock = LockStatus::Held {
                since: chrono::Local::now(),
            };
        });
        settle(&mut rt);
        assert!(!shows(&rt, "recover-5"), "the lock is there by now");
    }

    #[test]
    fn a_client_from_elsewhere_says_where_it_opens_again() {
        let (rt, _end) = open(WIDE, instances_populated);
        let help = |key: &str| {
            let elements = rt.elements();
            let button = elements.iter().find(|e| e.key.as_deref() == Some(key));
            button.and_then(|e| e.help.clone()).unwrap_or_default()
        };
        assert!(help("restart-3").contains(OPENS_HOME));
        assert!(!help("restart-1").contains(OPENS_HOME));
    }
}
