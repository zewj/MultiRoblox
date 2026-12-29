//! The bar at the top: what the app is up to, and the actions that apply on every page.

use super::{RAIL_WIDE, Room, lock_words};
use crate::backend::LockStatus;
use crate::components::{Button, badge, brand, icons};
use crate::motion::{PRESS_SCALE, SPRING_PULSE, SPRING_SNAP};
use crate::rows::Row;
use crate::state::{Modal, Page, Ui};
use crate::theme::{Tone, theme};
use rune::{Cursor, El, Tx, el, icon, row, spacer, text};

/// The window widths from which the main actions, and then all of them, have room for words.
const WORDS_FROM: f32 = 1160.0;
const ALL_WORDS_FROM: f32 = 1360.0;
/// Below this width the version makes room for longer pills.
const VERSION_FROM: f32 = 900.0;

pub fn view(s: &Ui, room: Room) -> El {
    let t = theme();
    row()
        .key("top-bar")
        .role("banner")
        .w_full()
        .h(52.0)
        .px(t.space.lg)
        .gap(t.space.lg)
        .center_y()
        .fill(t.c.bg_surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.c.border_subtle)
        .child(name(room))
        .child(status(s))
        .child(spacer())
        .child(actions(s, room))
}

fn name(room: Room) -> El {
    let t = theme();
    let name = row()
        .key("brand")
        .gap(t.space.sm)
        .center_y()
        .child(brand::mark(24.0))
        .child(text(crate::app::NAME).font(t.ty.heading));
    if room.width < VERSION_FROM {
        return name;
    }
    // The pills start where the page does.
    name.min_w(RAIL_WIDE - t.space.lg)
        .child(badge::tag(concat!("v", env!("CARGO_PKG_VERSION"))).key("version"))
}

/// Pills with an outline can be pressed. The plain ones only say something.
fn status(s: &Ui) -> El {
    row()
        .key("top-status")
        .gap(theme().space.sm)
        .center_y()
        .child(lock(s))
        .child(watcher(s))
        .children(s.elevated.map(rights))
}

fn pressable(pill: El, tone: Tone) -> El {
    pill.h(26.0)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .hover_border(tone.hue())
        .hover_motion(SPRING_SNAP, SPRING_SNAP)
        .press_scale(PRESS_SCALE)
        .press_motion(SPRING_SNAP, SPRING_SNAP)
}

fn lock(s: &Ui) -> El {
    let (tone, words) = lock_words(&s.lock);
    let (picture, help) = match &s.lock {
        LockStatus::Held { .. } => (
            &icons::LOCK,
            "MultiRoblox holds the Roblox lock, so every launch opens its own window.".to_owned(),
        ),
        LockStatus::Released => (
            &icons::UNLOCK,
            "MultiRoblox isn't holding the Roblox lock, so Roblox only opens one window."
                .to_owned(),
        ),
        LockStatus::Blocked(error) => (&icons::WARNING, format!("{}.", error.summary)),
        LockStatus::Failed(error) => (&icons::ERROR, format!("{}.", error.summary)),
    };
    pressable(badge::icon_pill(tone, picture, words), tone)
        .key("top-lock")
        .role("button")
        .label(words)
        .help(format!("{help} Press to open diagnostics."))
        .on_press(|s: &mut Ui| s.show(Page::Diagnostics))
}

fn watcher(s: &Ui) -> El {
    let on = s.watching;
    let (tone, words, help) = if on {
        (
            Tone::Running,
            "Watcher on",
            "Clients appear and disappear here as they open and close. Press to pause.",
        )
    } else {
        (
            Tone::Stopped,
            "Watcher paused",
            "Clients that open, close or crash go unnoticed until you press Refresh. Press to watch again.",
        )
    };
    let track = el()
        .absolute(0.0, 0.0)
        .size(20.0, 12.0)
        .radius(theme().radius.round)
        .fill(tone.edge())
        // Its parent hides it already, but this lets Rune draw a breath at less than half the cost.
        .a11y_hidden();
    let knob = badge::dot(tone, false).absolute(if on { 10.5 } else { 2.5 }, 2.5);
    let toggle = el()
        .size(20.0, 12.0)
        .radius(theme().radius.round)
        .border(1.0, tone.edge())
        .motion(SPRING_SNAP)
        .a11y_hidden()
        .child(if on { track.cycle(SPRING_PULSE) } else { track })
        .child(knob);
    pressable(badge::frame(tone), tone)
        .child(toggle)
        .child(
            text(words)
                .font(theme().ty.small_label)
                .color(tone.text())
                .a11y_hidden(),
        )
        .key("top-watcher")
        .role("switch")
        .label("Watcher")
        .checked(on)
        .help(help)
        .on_press(move |s: &mut Ui, tx: &mut Tx| s.set_watching(!on, tx))
}

fn rights(elevated: bool) -> El {
    let t = theme();
    let (words, ink, shield, help) = if elevated {
        (
            "Elevated",
            t.c.text_primary,
            Tone::Launching.hue(),
            "MultiRoblox runs as administrator, so it can also close clients that do.",
        )
    } else {
        (
            "Standard",
            t.c.text_secondary,
            t.c.icon_muted,
            "MultiRoblox runs without administrator rights. It can't close clients that run as administrator.",
        )
    };
    row()
        .key("top-rights")
        .h(22.0)
        .px(t.space.xs)
        .gap(6.0)
        .center_y()
        .help(help)
        .child(icon(&icons::SHIELD, 14.0).color(shield).a11y_hidden())
        .child(text(words).font(t.ty.small_label).color(ink))
}

fn actions(s: &Ui, room: Room) -> El {
    let short = room.width < WORDS_FROM;
    let shorter = room.width < ALL_WORDS_FROM;
    row()
        .key("top-actions")
        .gap(theme().space.sm)
        .center_y()
        .child(
            Button::new("Launch selected")
                .key("top-launch-selected")
                .icon(&icons::LAUNCH)
                .icon_only(short)
                .blocked(s.launch_checked_blocked())
                .on_press(Ui::launch_checked),
        )
        .child(
            Button::new("Launch staggered")
                .key("top-launch")
                .icon(&icons::STAGGER)
                .icon_only(short)
                .primary()
                .on_press(|s, _| s.open_launch()),
        )
        .child(
            Button::new("Kill all")
                .key("top-kill-all")
                .icon(&icons::KILL)
                .icon_only(short)
                .risky()
                .blocked(nothing_to_kill(s))
                .on_press(|s, _| s.modal = Some(Modal::KillAll)),
        )
        .child(el().size(1.0, 20.0).fill(theme().c.border_subtle))
        .child(
            Button::new("Refresh")
                .key("top-refresh")
                .icon(&icons::REFRESH)
                .icon_only(shorter)
                .quiet()
                .busy(s.refreshing)
                .help("Refresh the client list")
                .keys(&["F5"])
                .on_press(Ui::refresh),
        )
        .child(
            Button::new("Open config folder")
                .key("top-config-folder")
                .icon(&icons::FOLDER)
                .icon_only(shorter)
                .quiet()
                .on_press(Ui::open_config_folder),
        )
}

fn nothing_to_kill(s: &Ui) -> Option<&'static str> {
    // A crashed client may be about to start again, and "Kill all" stops that too.
    let over = |row: &Row| row.view.state.is_finished() && row.view.retry.is_none();
    if !s.ready {
        Some("Still looking for Roblox clients")
    } else if s.rows.all().iter().all(over) {
        Some("No Roblox client is open")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, overlaps, press, rect, sent, shows};
    use crate::backend::UiCommand;
    use crate::error::BackendError;
    use crate::scenes;
    use rune::{Key, Runtime};

    fn blocked() -> LockStatus {
        LockStatus::Blocked(BackendError::LockHeldElsewhere.info(None))
    }

    fn help(rt: &Runtime<Ui>, key: &str) -> String {
        let all = rt.elements();
        let found = all.iter().find(|e| e.key.as_deref() == Some(key));
        found.and_then(|e| e.help.clone()).unwrap_or_default()
    }

    fn page(rt: &mut Runtime<Ui>) -> Page {
        let mut page = Page::default();
        rt.update(|s, _| page = s.page);
        page
    }

    #[test]
    fn the_longest_pills_fit_at_every_width() {
        for width in [
            MIN_SIZE.0,
            VERSION_FROM - 1.0,
            VERSION_FROM,
            WORDS_FROM - 1.0,
            WORDS_FROM,
            ALL_WORDS_FROM - 1.0,
            ALL_WORDS_FROM,
        ] {
            let (rt, _end) = open((width, WIDE.1), |s| {
                scenes::instances_populated(s);
                s.elevated = Some(false);
                s.lock = blocked();
                s.watching = false;
            });
            let all = rt.elements();
            for part in ["top-bar", "top-status", "top-actions"] {
                assert_eq!(overlaps(&all, part), [""; 0], "at {width}");
            }
            let [x, _, w, _] = rect(&rt, "top-actions");
            assert!(
                x + w <= width - 15.5,
                "the actions end at {} of {width}",
                x + w
            );
        }
    }

    #[test]
    fn the_lock_pill_says_what_is_wrong_and_opens_diagnostics() {
        let (mut rt, _end) = open(WIDE, |s| s.lock = blocked());
        assert!(help(&rt, "top-lock").contains(&BackendError::LockHeldElsewhere.to_string()));
        click(&mut rt, "top-lock");
        assert_eq!(page(&mut rt), Page::Diagnostics);
    }

    #[test]
    fn the_watcher_pill_is_a_switch() {
        for on in [true, false] {
            let (mut rt, end) = open(WIDE, |s| s.watching = on);
            click(&mut rt, "top-watcher");
            press(&mut rt, Key::Enter);
            assert_eq!(sent(&end), [(); 2].map(|()| UiCommand::SetWatching(!on)));
        }
    }

    #[test]
    fn rights_are_shown_once_they_are_known() {
        let (rt, _end) = open(WIDE, |_| ());
        assert!(!shows(&rt, "top-rights"));
        for (elevated, words) in [(true, "Elevated"), (false, "Standard")] {
            let (rt, _end) = open(WIDE, |s| s.elevated = Some(elevated));
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.text.as_deref() == Some(words))
            );
            assert!(help(&rt, "top-rights").contains("administrator"));
        }
    }

    #[test]
    fn every_action_works_or_says_why_not() {
        let (mut rt, end) = open(WIDE, |_| ());
        for (key, why) in [
            ("top-launch-selected", "Select one or more clients"),
            ("top-kill-all", "Still looking"),
        ] {
            assert!(help(&rt, key).starts_with(why), "{}", help(&rt, key));
            click(&mut rt, key);
        }
        rt.update(|s, _| assert!(s.modal.is_none()));
        assert_eq!(sent(&end), []);
        let (narrow, _end) = open(MIN_SIZE, |_| ());
        assert!(help(&narrow, "top-kill-all").starts_with("Kill all. Still looking"));

        click(&mut rt, "top-refresh");
        click(&mut rt, "top-refresh");
        press(&mut rt, Key::Function(5));
        assert_eq!(sent(&end), [UiCommand::Refresh], "one refresh at a time");
        click(&mut rt, "top-config-folder");
        assert_eq!(sent(&end), [UiCommand::OpenConfigFolder]);
        click(&mut rt, "top-launch");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::Launch(_)))));

        let (mut rt, end) = open(WIDE, |s| {
            scenes::instances_populated(s);
            s.rows.toggle(6);
        });
        click(&mut rt, "top-launch-selected");
        assert_eq!(sent(&end), [UiCommand::Restart(vec![6])]);
        click(&mut rt, "top-kill-all");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::KillAll))));
        assert_eq!(sent(&end), [], "it asks first");
    }

    #[test]
    fn a_crashed_client_that_is_about_to_start_again_can_be_killed() {
        let (mut rt, _end) = open(WIDE, |s| {
            scenes::queue_retrying(s);
            let clients = s.rows.all().iter().map(|row| row.view.clone());
            let crashed = clients.filter(|client| client.retry.is_some()).collect();
            s.rows.set(crashed);
        });
        click(&mut rt, "top-kill-all");
        rt.update(|s, _| assert!(matches!(s.modal, Some(Modal::KillAll))));
    }
}
