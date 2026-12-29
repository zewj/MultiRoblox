//! Everything known about one client, its name to change, and what can be done with it.

use super::Room;
use super::error_inspector::cause_and_code;
use crate::backend::InstanceView;
use crate::components::badge::state_badge;
use crate::components::modal::{Dialog, aside};
use crate::components::{Button, form, icons, panel};
use crate::error::Recovery;
use crate::instance::{InstanceId, InstanceState};
use crate::redact;
use crate::rows::{Row, UNKNOWN};
use crate::state::{Modal, Ui, recovery_label};
use crate::theme::theme;
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::TextInput;
use std::time::Duration;

/// The worker cuts names off here.
const LONGEST_NAME: usize = 60;

pub struct Inspection {
    pub id: InstanceId,
    pub name: TextEdit,
}

impl Inspection {
    pub fn new(client: &InstanceView) -> Self {
        Self {
            id: client.id,
            name: TextEdit::new(client.label.as_str()),
        }
    }

    /// Why the typed name can't be saved.
    fn name_blocked(&self, current: &str) -> Option<&'static str> {
        let name = self.name.text.trim();
        if name.is_empty() {
            Some("Enter a name first")
        } else if name == current {
            Some("That is its name already")
        } else {
            redact::login_secret(name)
        }
    }
}

fn save_name(s: &mut Ui, tx: &mut Tx) {
    let Some(Modal::Inspect(open)) = &s.modal else {
        return;
    };
    let (id, name) = (open.id, open.name.text.trim().to_owned());
    if let Some(row) = s.rows.get(id)
        && open.name_blocked(&row.view.label).is_none()
    {
        s.rename(id, name, tx);
    }
}

/// What its state means for the person looking at it.
fn meaning(client: &InstanceView, held: bool, stop_timeout_ms: u64) -> String {
    match &client.state {
        InstanceState::Idle => "Its launch was cancelled before Roblox opened.",
        InstanceState::Queued if held => "In the launch queue. Start the queue to open it.",
        InstanceState::Queued => "Waiting for its turn in the launch queue.",
        InstanceState::PreparingLock => "Taking the lock that lets another Roblox open.",
        InstanceState::Spawning => "Roblox is starting. Its window isn't there yet.",
        InstanceState::Running if client.has_window => "Open, with its own window.",
        InstanceState::Running => "Still running, but without a window.",
        InstanceState::Stopping => {
            let wait = Duration::from_millis(stop_timeout_ms).as_secs_f64();
            return format!("Asked to close. If it hasn't after {wait} s, it is ended by force.");
        }
        InstanceState::Exited(exit) => return format!("{}.", exit.describe()),
        InstanceState::Failed(error) => return format!("{}.", error.summary),
    }
    .to_owned()
}

fn heading(s: &Ui, client: &InstanceView) -> El {
    let t = theme();
    let words = meaning(client, s.held > 0, s.config.rules.stop_timeout_ms);
    row()
        .w_full()
        .gap(t.space.sm)
        .items_start()
        .child(state_badge(&client.state))
        .child(
            text(words)
                .key("inspector-meaning")
                .font(t.ty.body)
                .color(t.c.text_primary)
                .shrink()
                .wrap()
                .pt(2.0),
        )
}

fn name_field(open: &Inspection, current: &str) -> El {
    let t = theme();
    let blocked = open.name_blocked(current);
    // Its present name is no mistake, so only the button says that.
    let error = blocked.filter(|_| open.name.text.trim() != current);
    let input = TextInput::new(&open.name)
        .label("Name")
        .width(None)
        .max_len(LONGEST_NAME)
        .invalid(error.is_some())
        .on_edit_opt(|s: &mut Ui| match &mut s.modal {
            Some(Modal::Inspect(open)) => Some(&mut open.name),
            _ => None,
        })
        .on_submit(save_name)
        .build(&t.kit)
        .key("inspector-name");
    let line = row()
        .w_full()
        .gap(t.space.sm)
        .center_y()
        .child(el().grow(1.0).shrink().min_w(0.0).child(input))
        .child(
            Button::new("Save")
                .key("inspector-save")
                .small()
                .blocked(blocked)
                .on_press(save_name),
        );
    form::field("Name", "", error, line)
}

/// The figures that keep changing, side by side. A client that isn't running has none.
fn figures(row_: &Row) -> Option<El> {
    let t = theme();
    let client = &row_.view;
    let known = client.pid.is_some()
        || client.uptime.is_some()
        || client.memory.is_some()
        || client.cpu.is_some();
    if !known {
        return None;
    }
    let figure = |label: &str, value: El| {
        col()
            .gap(2.0)
            .child(text(label).font(t.ty.small_label).color(t.c.text_secondary))
            .child(row().h(28.0).center_y().child(value))
    };
    let pid = match client.pid {
        Some(_) => panel::copyable("inspector-pid", "PID", &row_.pid),
        None => panel::value(UNKNOWN),
    };
    let figures = row()
        .w_full()
        .equal_columns(4)
        .gap(t.space.sm)
        .child(figure("Uptime", panel::value(row_.uptime.as_str())))
        .child(figure("Memory", panel::value(row_.memory.as_str())))
        .child(figure("CPU", panel::value(row_.cpu.as_str())))
        .child(figure("PID", pid));
    Some(figures)
}

fn facts(row_: &Row) -> El {
    let client = &row_.view;
    let window = match &client.state {
        InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => "Closed",
        _ if client.has_window => "Open",
        InstanceState::Running | InstanceState::Stopping => "None",
        InstanceState::Queued | InstanceState::PreparingLock | InstanceState::Spawning => {
            "Not open yet"
        }
    };
    // The label says the first word already.
    let place = row_.place.strip_prefix("Place ").unwrap_or(&row_.place);
    let opened_by = if client.adopted {
        "Another program"
    } else {
        "MultiRoblox"
    };
    let program = (!client.path.is_empty()).then(|| {
        let path = redact::line(&client.path);
        // The icon ends where the other values do.
        let path = panel::copyable("inspector-path", "path", &path).mr(-6.0);
        panel::fact("Program", path)
    });
    col()
        .w_full()
        .gap(theme().space.xs)
        .child(panel::fact("Place", panel::value(place)))
        .child(panel::fact("Window", panel::value(window)))
        .child(panel::fact("Opened by", panel::value(opened_by)))
        .children(program)
}

/// The buttons under the client, with the reason for each one that makes no sense now.
fn actions(client: &InstanceView) -> Vec<El> {
    let id = client.id;
    let state = &client.state;
    let waiting = matches!(state, InstanceState::Queued | InstanceState::PreparingLock);
    let finished = state.is_finished();

    let remove = Button::new("Remove from list")
        .key("inspector-remove")
        .quiet()
        .blocked(if finished {
            None
        } else if waiting {
            Some("Cancel its launch first")
        } else {
            Some("Terminate it first")
        })
        .on_press(move |s, tx| s.dismiss(vec![id], tx));

    let (stop, stop_blocked) = match state {
        InstanceState::Queued | InstanceState::PreparingLock => ("Cancel launch", None),
        InstanceState::Spawning | InstanceState::Running => ("Terminate", None),
        InstanceState::Stopping => ("Terminate", Some("It is closing already")),
        InstanceState::Idle | InstanceState::Exited(_) | InstanceState::Failed(_) => {
            if client.retry.is_some() {
                ("Cancel restart", None)
            } else {
                ("Terminate", Some("It isn't running"))
            }
        }
    };
    let stop = Button::new(stop)
        .key("inspector-stop")
        .blocked(stop_blocked)
        .on_press(move |s, tx| s.stop(vec![id], tx));

    let mut again = Button::new(if finished { "Launch again" } else { "Restart" })
        .key("inspector-restart")
        .blocked(waiting.then_some("It is about to start"));
    if finished {
        again = again.primary();
    } else if client.adopted {
        again = again.help(
            "MultiRoblox can't tell which game this client is in, so it opens the Roblox home screen",
        );
    }
    // The same as the button on its error message, which this settles too.
    let again = again.on_press(move |s, tx| s.recover(Recovery::Relaunch(id), tx));

    let mut focus = Button::new("Focus")
        .key("inspector-focus")
        .blocked(match state {
            _ if client.has_window && !finished => None,
            InstanceState::Running | InstanceState::Stopping => {
                Some("It has no window to bring to the front")
            }
            _ if finished => Some("It isn't running"),
            _ => Some("Its window isn't there yet"),
        });
    if !finished {
        focus = focus.primary();
    }
    let focus = focus.on_press(move |s, tx| s.focus_client(id, tx));

    let (again, focus) = if finished {
        (again.autofocus(), focus)
    } else {
        (again, focus.autofocus())
    };
    vec![aside(remove), stop, again, focus]
}

pub fn view(s: &Ui, open: &Inspection, room: Room) -> El {
    // The dialog closes with its client, before anything is drawn without it.
    let Some(row_) = s.rows.get(open.id) else {
        return el();
    };
    let client = &row_.view;
    let mut body = vec![heading(s, client)];
    if let Some(retry) = client.retry {
        body.push(form::note(
            &icons::RESTART,
            &format!(
                "It starts again by itself in a moment, attempt {} of {}.",
                retry.attempt, retry.of
            ),
        ));
    }
    if let InstanceState::Failed(error) = &client.state {
        body.push(cause_and_code(error));
        let other = error
            .recovery
            .filter(|recovery| !matches!(recovery, Recovery::Relaunch(_)));
        body.extend(other.map(|recovery| {
            row().child(
                Button::new(recovery_label(recovery))
                    .key("inspector-recover")
                    .small()
                    .on_press(move |s, tx| s.recover(recovery, tx)),
            )
        }));
    }
    body.push(name_field(open, &client.label));
    body.extend(figures(row_));
    body.push(facts(row_));
    Dialog {
        key: "inspector",
        title: client.label.clone(),
        width: 520.0,
        body,
        buttons: actions(client),
    }
    .build((room.width, room.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{WIDE, click, open, press, sent, settle, shows};
    use crate::backend::{Snapshot, UiCommand, UiEvent};
    use crate::components::modal::tests::{blocked, words};
    use crate::error::BackendError;
    use crate::scenes;
    use crate::worker::WorkerEnd;
    use rune::{Key, Runtime};

    fn inspect(id: InstanceId) -> (Runtime<Ui>, WorkerEnd) {
        open(WIDE, |s| {
            scenes::instances_populated(s);
            s.inspect(id);
        })
    }

    /// The worker reports the same clients again, with one of them changed.
    fn report(
        rt: &mut Runtime<Ui>,
        end: &WorkerEnd,
        id: InstanceId,
        change: impl Fn(&mut InstanceView),
    ) {
        let clients = rt.state.rows.all().iter().map(|row| {
            let mut client = row.view.clone();
            if client.id == id {
                change(&mut client);
            }
            client
        });
        let snapshot = Snapshot {
            instances: clients.collect(),
            lock: rt.state.lock.clone(),
            watching: rt.state.watching,
            batch: rt.state.batch.clone(),
            held: rt.state.held,
        };
        end.events
            .send(UiEvent::Snapshot(Box::new(snapshot)))
            .unwrap();
        settle(rt);
    }

    /// What Focus, Restart, Terminate and Remove from list do, or why they can't be pressed.
    fn choices(rt: &mut Runtime<Ui>, end: &WorkerEnd) -> [Result<Vec<UiCommand>, String>; 4] {
        [
            "inspector-focus",
            "inspector-restart",
            "inspector-stop",
            "inspector-remove",
        ]
        .map(|button| match blocked(rt, button) {
            Some(why) => Err(why),
            None => {
                click(rt, button);
                Ok(sent(end))
            }
        })
    }

    #[test]
    fn a_new_name_is_saved_with_enter_or_the_button() {
        let save: [fn(&mut Runtime<Ui>); 2] =
            [|rt| press(rt, Key::Enter), |rt| click(rt, "inspector-save")];
        for save in save {
            let (mut rt, end) = inspect(1);
            let why = blocked(&rt, "inspector-save");
            assert_eq!(why.as_deref(), Some("That is its name already"));
            click(&mut rt, "inspector-name");
            press(&mut rt, Key::Command('a'));
            press(&mut rt, Key::Text(" Miner ".into()));
            save(&mut rt);
            assert_eq!(sent(&end), [UiCommand::Rename(1, "Miner".into())]);

            report(&mut rt, &end, 1, |client| client.label = "Miner".into());
            assert!(blocked(&rt, "inspector-save").is_some(), "saved");
            assert!(shows(&rt, "inspector"));
        }
    }

    #[test]
    fn a_name_has_to_be_one() {
        let (mut rt, end) = inspect(1);
        click(&mut rt, "inspector-name");
        for (typed, reason) in [
            ("  ", "Enter a name first"),
            ("_|WARNING:-DO-NOT-SHARE-THIS", "login cookie"),
        ] {
            press(&mut rt, Key::Command('a'));
            press(&mut rt, Key::Text(typed.into()));
            press(&mut rt, Key::Enter);
            let why = blocked(&rt, "inspector-save").unwrap_or_default();
            assert!(why.contains(reason), "{why}");
            assert!(shows(&rt, "error"));
        }
        assert_eq!(sent(&end), []);
    }

    #[test]
    fn it_follows_the_client_while_it_is_open() {
        let (mut rt, end) = inspect(1);
        click(&mut rt, "inspector-name");
        press(&mut rt, Key::Text("!".into()));
        report(&mut rt, &end, 1, |client| {
            client.memory = Some(1234 << 20);
            client.has_window = false;
        });
        let seen = words(&rt);
        let memory = rt.state.rows.get(1).map(|row| row.memory.clone());
        assert!(seen.contains(&memory.unwrap()) && seen.contains("without a window"));
        assert!(seen.contains("Main!"), "typing isn't disturbed");

        report(&mut rt, &end, 1, |client| {
            client.state = InstanceState::Stopping;
        });
        assert!(words(&rt).contains("If it hasn't after"));
    }

    #[test]
    fn each_button_acts_or_says_why_it_cannot() {
        let ok = |command: UiCommand| Ok(vec![command]);
        let no = |why: &str| Err(why.to_owned());
        let (mut rt, end) = inspect(1);
        assert_eq!(
            choices(&mut rt, &end),
            [
                ok(UiCommand::Focus(1)),
                ok(UiCommand::Restart(vec![1])),
                ok(UiCommand::Stop(vec![1])),
                no("Terminate it first"),
            ]
        );
        report(&mut rt, &end, 1, |client| client.has_window = false);
        assert_eq!(
            choices(&mut rt, &end)[0],
            no("It has no window to bring to the front")
        );
        for (state, expected) in [
            (
                InstanceState::Queued,
                [
                    no("Its window isn't there yet"),
                    no("It is about to start"),
                    ok(UiCommand::Stop(vec![1])),
                    no("Cancel its launch first"),
                ],
            ),
            (
                InstanceState::Spawning,
                [
                    no("Its window isn't there yet"),
                    ok(UiCommand::Restart(vec![1])),
                    ok(UiCommand::Stop(vec![1])),
                    no("Terminate it first"),
                ],
            ),
            (
                InstanceState::Stopping,
                [
                    no("It has no window to bring to the front"),
                    ok(UiCommand::Restart(vec![1])),
                    no("It is closing already"),
                    no("Terminate it first"),
                ],
            ),
            (
                InstanceState::Idle,
                [
                    no("It isn't running"),
                    ok(UiCommand::Restart(vec![1])),
                    no("It isn't running"),
                    ok(UiCommand::Dismiss(vec![1])),
                ],
            ),
        ] {
            report(&mut rt, &end, 1, |client| client.state = state.clone());
            assert_eq!(choices(&mut rt, &end), expected, "{state:?}");
        }
    }

    #[test]
    fn a_pending_restart_can_be_called_off() {
        let (mut rt, end) = inspect(6);
        let seen = words(&rt);
        assert!(seen.contains("Closed unexpectedly, exit code 0xC0000005."));
        assert!(seen.contains("attempt 1 of 3") && seen.contains("Cancel restart"));
        click(&mut rt, "inspector-stop");
        assert_eq!(sent(&end), [UiCommand::Stop(vec![6])]);
    }

    #[test]
    fn a_failure_offers_what_helps() {
        let (mut rt, end) = inspect(5);
        assert!(shows(&rt, "error-code"));
        assert!(!shows(&rt, "inspector-recover"), "Launch again is there");
        let error = BackendError::LockHeldElsewhere.info(Some(Recovery::TakeLock));
        report(&mut rt, &end, 5, |client| {
            client.state = InstanceState::Failed(error.clone());
        });
        assert!(words(&rt).contains(&error.cause));
        click(&mut rt, "inspector-recover");
        assert_eq!(sent(&end), [UiCommand::SetLock(true)]);
    }

    #[test]
    fn no_user_name_shows_in_the_path() {
        let (mut rt, end) = inspect(1);
        report(&mut rt, &end, 1, |client| {
            client.path = r"C:\Users\alex\Roblox\RobloxPlayerBeta.exe".into();
        });
        assert!(!format!("{:?}", rt.elements()).contains("alex"));
        rt.click("inspector-path");
        let copied = rt.take_copy_request().expect("a copy");
        assert_eq!(
            copied.content().text(),
            r"%USERPROFILE%\Roblox\RobloxPlayerBeta.exe"
        );
    }
}
