//! The summary above the client table: what runs, what it uses, the lock and the last event.

use super::{Room, lock_words};
use crate::backend::LockStatus;
use crate::components::{badge, icons};
use crate::logging::Severity;
use crate::motion::SPRING_SNAP;
use crate::rows::UNKNOWN;
use crate::state::{Modal, Page, Ui};
use crate::theme::{Tone, theme};
use rune::{Beat, Color, El, Icon, Sequence, col, el, icon, row, text};
use rune_kit::RollingText;

/// `still` is on under Reduce Motion.
pub fn view(s: &Ui, room: Room, still: bool) -> El {
    let t = theme();
    row()
        .key("summary")
        .w_full()
        .gap(if room.narrow() {
            t.space.sm
        } else {
            t.space.md
        })
        .children([active(s, still), usage(s), lock(s), last_event(s)])
}

/// `share` is how much of the strip's width the card gets.
fn card(key: &'static str, share: f32) -> El {
    let t = theme();
    col()
        .key(key)
        .flex_basis(0.0)
        .grow(share)
        .min_w(0.0)
        .padding(t.space.md)
        .gap(2.0)
        .radius(t.radius.card)
        .fill(t.c.bg_surface)
        .border(1.0, t.c.border_subtle)
}

fn picture(picture: &'static Icon, ink: Color) -> El {
    icon(picture, 14.0)
        .color(ink)
        .motion(SPRING_SNAP)
        .a11y_hidden()
}

/// What the card is about. The picture in front of it carries the status.
fn heading(picture: El, words: &str) -> El {
    let t = theme();
    row()
        .w_full()
        .h(16.0)
        .gap(6.0)
        .center_y()
        .child(picture)
        .child(
            text(words)
                .font(t.ty.small_label)
                .color(t.c.text_secondary)
                .shrink()
                .truncate(),
        )
}

/// Ends the heading of a card that opens something.
fn chevron() -> [El; 2] {
    let ink = theme().c.icon_muted;
    [
        row().key("space").grow(1.0),
        picture(&icons::CHEVRON_RIGHT, ink).key("opens"),
    ]
}

fn detail(words: &str) -> El {
    let t = theme();
    text(words)
        .font(t.ty.small)
        .color(t.c.text_secondary)
        .truncate()
        .help_when_truncated(words)
}

fn active(s: &Ui, still: bool) -> El {
    let t = theme();
    let totals = s.rows.totals();
    let tone = match (totals.running, totals.launching) {
        (0, 0) => Tone::Stopped,
        (0, _) => Tone::Launching,
        _ => Tone::Running,
    };
    let (count, launching) = if s.ready {
        (
            totals.running.to_string(),
            match totals.launching {
                0 => "None launching".to_owned(),
                n => format!("{n} launching"),
            },
        )
    } else {
        (UNKNOWN.to_owned(), "Looking for clients".to_owned())
    };
    card("active", 1.0)
        .role("group")
        .label("Active instances")
        .child(heading(badge::dot(tone, false), "Active instances"))
        .child(
            RollingText::new("active-count", count)
                .font(t.ty.figure)
                .color(t.c.text_primary)
                .reduced_motion(still)
                .build(&t.kit),
        )
        .child(detail(&launching))
}

fn usage(s: &Ui) -> El {
    let t = theme();
    let totals = s.rows.totals();
    let cpu = match (&totals.memory, &totals.cpu) {
        (_, Some(cpu)) => format!("{cpu} CPU"),
        (Some(_), None) => "CPU not measured yet".to_owned(),
        (None, None) => "No client reports yet".to_owned(),
    };
    card("usage", 1.1)
        .role("group")
        .label("Memory and CPU")
        .child(heading(
            picture(&icons::MEMORY, t.c.text_secondary),
            "Memory and CPU",
        ))
        .child(
            text(totals.memory.as_deref().unwrap_or(UNKNOWN))
                .font(t.ty.figure)
                .color(t.c.text_primary)
                .truncate(),
        )
        .child(detail(&cpu))
}

fn lock(s: &Ui) -> El {
    let t = theme();
    let (tone, words) = lock_words(&s.lock);
    let (icon, more) = match &s.lock {
        LockStatus::Held { since } => (
            &icons::LOCK,
            format!("Held since {}", since.format("%H:%M")),
        ),
        LockStatus::Released => (&icons::UNLOCK, "Multi-instance is off".to_owned()),
        LockStatus::Blocked(error) => (&icons::WARNING, error.summary.clone()),
        LockStatus::Failed(error) => (&icons::ERROR, error.summary.clone()),
    };
    let (tone, words, more) = if s.ready {
        (tone, words, more)
    } else {
        (Tone::Stopped, UNKNOWN, "Checking the lock".to_owned())
    };
    let error = match &s.lock {
        LockStatus::Held { .. } | LockStatus::Released => None,
        LockStatus::Blocked(error) | LockStatus::Failed(error) => Some(error.clone()),
    };
    let mut head = heading(picture(icon, tone.hue()), "Roblox lock");
    if error.is_some() {
        head = head.children(chevron());
    }
    let card = card("lock", 1.2)
        .child(head)
        .child(
            row().h(t.ty.figure.line_px()).center_y().child(
                text(words)
                    .font(t.ty.heading)
                    .color(t.c.text_primary)
                    .shrink()
                    .truncate(),
            ),
        )
        .child(detail(&more))
        .children((s.lock_changes > 0).then(|| flash(s.lock_changes, tone)));
    match error {
        None => card.role("group").label("Roblox lock"),
        Some(error) => {
            let label = format!("Roblox lock: {words}. {}", error.summary);
            opens(card, label, move |s| {
                s.modal = Some(Modal::Error(error.clone()));
            })
            .description("Shows the cause and what to do about it")
        }
    }
}

/// Lights the edge up once and fades. A new number plays it again.
fn flash(changes: u32, tone: Tone) -> El {
    const GLOW: &[Beat] = &[
        Beat::new(0.0).opacity(0.0),
        Beat::new(0.16).opacity(1.0),
        Beat::new(1.4).opacity(0.0),
    ];
    el().key(format!("flash-{changes}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(theme().radius.card)
        .border(1.5, tone.hue())
        .sequence(Sequence::new(GLOW))
        .inert()
        .a11y_hidden()
}

fn last_event(s: &Ui) -> El {
    let t = theme();
    let line = s.log.last_notable();
    let (icon, ink, words) = match line.map(|line| line.severity) {
        None | Some(Severity::Info) => (&icons::INFO, t.c.text_secondary, "Last event"),
        Some(Severity::Warn) => (&icons::WARNING, Tone::Launching.hue(), "Last warning"),
        Some(Severity::Error) => (&icons::ERROR, Tone::Failed.hue(), "Last error"),
    };
    let time = line.map(|line| line.at.format("%H:%M:%S").to_string());
    let (story, ink_of_story) = match line {
        Some(line) => (&*line.text, t.c.text_primary),
        None => ("The log is empty", t.c.text_secondary),
    };
    let label = match &time {
        Some(time) => format!("{words} at {time}: {story}"),
        None => format!("{words}: {story}"),
    };
    let card = card("last-event", 2.0)
        .child(
            heading(picture(icon, ink), words)
                .children(time.map(|time| text(time).font(t.ty.small_number).color(t.c.text_muted)))
                .children(chevron()),
        )
        .child(
            text(story)
                .font(t.ty.body)
                .color(ink_of_story)
                .pt(t.space.xs)
                .wrap_anywhere()
                .max_lines(2)
                .help_when_truncated(story),
        );
    opens(card, label, |s| s.show(Page::Diagnostics)).description("Opens diagnostics and logs")
}

fn opens(card: El, label: String, open: impl Fn(&mut Ui) + 'static) -> El {
    let t = theme();
    card.role("button")
        .label(label)
        .focusable(true)
        .hover_border(t.c.border_control)
        .press_fill(t.c.bg_elevated)
        .hover_motion(SPRING_SNAP, SPRING_SNAP)
        .press_motion(SPRING_SNAP, SPRING_SNAP)
        .on_press(move |s: &mut Ui| open(s))
}

#[cfg(test)]
mod tests {
    use super::super::instance_table::tests::{report, says};
    use super::*;
    use crate::app::tests::{WIDE, click, open, settle};
    use crate::error::BackendError;
    use crate::scenes::instances_populated;
    use crate::worker::WorkerEnd;
    use rune::Runtime;

    #[test]
    fn cards_show_what_the_worker_reported() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let totals = rt.state.rows.totals().clone();
        for words in [
            format!("{} launching", totals.launching),
            totals.memory.unwrap(),
            format!("{} CPU", totals.cpu.unwrap()),
            "Mutex active".to_owned(),
        ] {
            assert!(says(&rt, &words), "{words}");
        }
        report(&rt, &end, |next| next.instances.retain(|c| c.pid.is_none()));
        settle(&mut rt);
        for words in ["None launching", "No client reports yet"] {
            assert!(says(&rt, words), "{words}");
        }
    }

    /// The strongest and the last opacity of the lock card's glow after the lock was released.
    fn glow(rt: &mut Runtime<Ui>, end: &WorkerEnd) -> (f32, f32) {
        let before = rt.state.lock_changes;
        report(rt, end, |next| next.lock = LockStatus::Released);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.lock_changes, before + 1);
        let key = format!("flash-{}", before + 1);
        let seen: Vec<f32> = (0..120)
            .map(|_| {
                rt.frame(1.0 / 60.0);
                rt.presented(&key).unwrap().1
            })
            .collect();
        (
            seen.iter().copied().fold(0.0, f32::max),
            *seen.last().unwrap(),
        )
    }

    #[test]
    fn a_lock_that_changes_hands_lights_up_once() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let (strongest, last) = glow(&mut rt, &end);
        assert!(strongest > 0.9 && last < 0.01, "{strongest} then {last}");
        assert!(says(&rt, "Mutex idle"));
    }

    #[test]
    fn reduce_motion_keeps_the_lock_card_calm() {
        let (mut rt, end) = open(WIDE, |s| {
            s.config.interface.reduce_motion = true;
            instances_populated(s);
        });
        let (strongest, _) = glow(&mut rt, &end);
        assert!(strongest < 0.01, "{strongest}");
    }

    #[test]
    fn a_blocked_lock_explains_itself() {
        let (mut rt, end) = open(WIDE, instances_populated);
        let error = BackendError::LockHeldElsewhere.info(None);
        report(&rt, &end, |next| {
            next.lock = LockStatus::Blocked(error.clone());
        });
        settle(&mut rt);
        assert!(says(&rt, "Mutex blocked") && says(&rt, &error.summary));
        assert_eq!(rt.a11y_audit(), []);
        click(&mut rt, "lock");
        assert!(matches!(&rt.state.modal, Some(Modal::Error(shown)) if *shown == error));
    }

    #[test]
    fn the_last_event_opens_the_log() {
        let (mut rt, _end) = open(WIDE, instances_populated);
        let story = rt.state.log.last_notable().unwrap().text.to_string();
        assert!(says(&rt, &story), "{story}");
        click(&mut rt, "last-event");
        assert_eq!(rt.state.page, Page::Diagnostics);
    }
}
