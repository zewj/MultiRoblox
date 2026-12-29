//! The questions asked before something that can't be undone.

use super::Room;
use crate::components::Button;
use crate::components::modal::Dialog;
use crate::config::ProfileId;
use crate::instance::InstanceState;
use crate::state::Ui;
use crate::theme::theme;
use crate::util;
use rune::{El, Tx, text};

struct Question {
    key: &'static str,
    title: String,
    /// What happens, the most important first.
    facts: Vec<String>,
    yes: &'static str,
    blocked: Option<&'static str>,
}

/// Cancel has the focus, so Enter never goes through with it by accident.
fn ask(question: Question, room: Room, act: impl Fn(&mut Ui, &mut Tx) + 'static) -> El {
    let t = theme();
    let facts = question.facts.iter().enumerate().map(|(i, fact)| {
        let ink = if i == 0 {
            t.c.text_primary
        } else {
            t.c.text_secondary
        };
        text(fact.as_str()).font(t.ty.body).color(ink).wrap()
    });
    Dialog {
        key: question.key,
        title: question.title,
        width: 440.0,
        body: facts.collect(),
        buttons: vec![
            Button::new("Cancel")
                .key("confirm-cancel")
                .on_press(|s, _| s.modal = None)
                .autofocus(),
            Button::new(question.yes)
                .key("confirm-yes")
                .danger()
                .blocked(question.blocked)
                .on_press(move |s, tx| {
                    s.modal = None;
                    act(s, tx);
                }),
        ],
    }
    .ask((room.width, room.height))
}

fn is_are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

pub fn kill_all(s: &Ui, room: Room) -> El {
    let (mut open, mut outside, mut waiting) = (0, 0, 0);
    for row in s.rows.all() {
        let client = &row.view;
        if client.state.can_stop() || client.state == InstanceState::Stopping {
            open += 1;
            outside += usize::from(client.adopted);
        } else if client.state.is_launching() || client.retry.is_some() {
            waiting += 1;
        }
    }
    let ending = match open {
        0 => "No client is open right now.".to_owned(),
        n => format!(
            "{} {} ended right away, without being asked to close. What a game hasn't saved is lost.",
            util::count(n, "client"),
            is_are(n)
        ),
    };
    let outside = match outside {
        0 => "Clients opened outside MultiRoblox are ended too.".to_owned(),
        n => format!(
            "{} opened outside MultiRoblox {} included.",
            util::count(n, "client"),
            is_are(n)
        ),
    };
    let queue = match waiting {
        0 => "The launch queue is emptied.".to_owned(),
        n => format!(
            "The launch queue is emptied: {} still waiting to open {} cancelled.",
            util::count(n, "window"),
            is_are(n)
        ),
    };
    let question = Question {
        key: "confirm-kill-all",
        title: "End every Roblox client?".into(),
        facts: vec![ending, outside, queue],
        yes: "Kill all",
        blocked: (open + waiting == 0).then_some("There is nothing to end"),
    };
    ask(question, room, Ui::kill_all)
}

fn closed_by_roblox(s: &Ui) -> String {
    match s.clients_at_risk() {
        0 => "No client closes, because no more than one is open.".into(),
        n => format!(
            "Roblox then closes {n} of the {} open clients, because it only allows one without MultiRoblox.",
            n + 1
        ),
    }
}

pub fn quit(s: &Ui, room: Room) -> El {
    let question = Question {
        key: "confirm-quit",
        title: "Quit MultiRoblox?".into(),
        facts: vec![
            closed_by_roblox(s),
            "To keep them all, leave MultiRoblox running until you are done.".into(),
        ],
        yes: "Quit MultiRoblox",
        blocked: None,
    };
    ask(question, room, |_, tx| tx.quit())
}

pub fn release_lock(s: &Ui, room: Room) -> El {
    let question = Question {
        key: "confirm-release-lock",
        title: "Release the lock?".into(),
        facts: vec![
            closed_by_roblox(s),
            "You can take the lock back once every client is closed.".into(),
        ],
        yes: "Release the lock",
        blocked: None,
    };
    ask(question, room, |s, tx| s.set_lock(false, tx))
}

pub fn reset_settings(_s: &Ui, room: Room) -> El {
    let question = Question {
        key: "confirm-reset",
        title: "Reset settings to their defaults?".into(),
        facts: vec![
            "Launch rules, the look of the window, start-up behavior and the chosen Roblox player go back to their defaults.".into(),
            "Your profiles and recent places stay as they are.".into(),
        ],
        yes: "Reset settings",
        blocked: None,
    };
    ask(question, room, Ui::reset_settings)
}

pub fn delete_profile(s: &Ui, id: ProfileId, room: Room) -> El {
    let title = match s.config.profile(id) {
        Some(profile) => format!("Delete \"{}\"?", profile.alias),
        None => "Delete this profile?".into(),
    };
    let question = Question {
        key: "confirm-delete-profile",
        title,
        facts: vec![
            "Its place, launch options, tags and notes are deleted for good.".into(),
            "Clients it has opened keep running.".into(),
        ],
        yes: "Delete profile",
        blocked: None,
    };
    ask(question, room, move |s, tx| s.delete_profile(id, tx))
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{WIDE, click, open, press, sent, shows};
    use crate::backend::UiCommand;
    use crate::components::modal::tests::{blocked, words};
    use crate::config::{Config, Profile};
    use crate::scenes;
    use crate::state::Modal;
    use rune::Key;

    #[test]
    fn nothing_is_ended_before_it_is_confirmed() {
        let (mut rt, end) = open(WIDE, scenes::confirm_kill_all);
        assert_eq!(sent(&end), []);
        click(&mut rt, "confirm-yes");
        assert_eq!(sent(&end), [UiCommand::KillAll]);
        assert!(!shows(&rt, "confirm-kill-all"));
    }

    #[test]
    fn the_lock_is_only_released_after_asking_while_several_clients_are_open() {
        let (mut rt, end) = open(WIDE, |s| {
            scenes::confirm_kill_all(s);
            s.modal = None;
        });
        rt.update(|s, tx| s.release_lock(tx));
        crate::app::tests::settle(&mut rt);
        assert!(shows(&rt, "confirm-release-lock"));
        assert_eq!(sent(&end), []);
        click(&mut rt, "confirm-yes");
        assert_eq!(sent(&end), [UiCommand::SetLock(false)]);
    }

    #[test]
    fn enter_answers_every_question_with_no() {
        let questions: [fn() -> Modal; 5] = [
            || Modal::KillAll,
            || Modal::ResetSettings,
            || Modal::Quit,
            || Modal::ReleaseLock,
            || Modal::DeleteProfile(1),
        ];
        for question in questions {
            let (mut rt, end) = open(WIDE, |s| {
                scenes::confirm_delete_profile(s);
                s.modal = Some(question());
            });
            press(&mut rt, Key::Enter);
            assert!(rt.state.modal.is_none());
            assert_eq!(sent(&end), []);
        }
    }

    #[test]
    fn it_counts_what_is_about_to_end() {
        let (rt, _end) = open(WIDE, scenes::confirm_kill_all);
        let seen = words(&rt);
        for expected in [
            "4 clients are ended right away",
            "1 client opened outside MultiRoblox is included.",
            "1 window still waiting to open is cancelled.",
        ] {
            assert!(seen.contains(expected), "{expected}\n{seen}");
        }
    }

    #[test]
    fn without_clients_there_is_nothing_to_end() {
        let (mut rt, end) = open(WIDE, |s| s.modal = Some(Modal::KillAll));
        let why = blocked(&rt, "confirm-yes");
        assert_eq!(why.as_deref(), Some("There is nothing to end"));
        click(&mut rt, "confirm-yes");
        assert_eq!(sent(&end), []);
    }

    #[test]
    fn a_reset_keeps_profiles_and_recent_places() {
        let (mut rt, end) = open(WIDE, |s| {
            scenes::launch_dialog(s);
            s.config.interface.launch_count = 7;
            s.config.rules.stagger_ms = 9000;
            s.modal = Some(Modal::ResetSettings);
        });
        let before = rt.state.config.clone();
        click(&mut rt, "confirm-yes");
        let [UiCommand::Configure(after)] = &sent(&end)[..] else {
            panic!("one change")
        };
        let fresh = Config::default();
        assert_eq!(
            (&after.rules, &after.interface),
            (&fresh.rules, &fresh.interface)
        );
        assert_eq!(after.profiles, before.profiles);
        assert_eq!(after.recent, before.recent);
    }

    #[test]
    fn only_the_named_profile_is_deleted() {
        let (mut rt, end) = open(WIDE, scenes::confirm_delete_profile);
        assert!(words(&rt).contains("Delete \"Farm\"?"));
        click(&mut rt, "confirm-yes");
        let [UiCommand::Configure(after)] = &sent(&end)[..] else {
            panic!("one change")
        };
        let left: Vec<&str> = after
            .profiles
            .iter()
            .map(|Profile { alias, .. }| alias.as_str())
            .collect();
        assert_eq!(left, ["Trading", "Just open Roblox"]);
    }
}
