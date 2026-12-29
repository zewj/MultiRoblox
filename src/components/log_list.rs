//! The log's lines and its filters. The drawer and the diagnostics page both show them, but never
//! at the same time.

use super::{Button, form, icons};
use crate::log_view::TIME;
use crate::logging::{LogLine, Severity};
use crate::motion::{PRESS_SCALE, SPRING_SNAP};
use crate::state::Ui;
use crate::theme::{Tone, theme};
use crate::toasts;
use crate::util;
use crate::views::LOG_SEARCH;
use rune::{Color, El, GrowthSpec, Icon, ScrollSpec, Spring, Tx, col, icon, row, text};

const LIST: &str = "log-list";
/// The height of a line that doesn't wrap.
const LINE: f32 = 22.0;

pub fn tone(severity: Severity) -> Tone {
    match severity {
        Severity::Info => Tone::Stopped,
        Severity::Warn => Tone::Launching,
        Severity::Error => Tone::Failed,
    }
}

pub fn picture(severity: Severity) -> &'static Icon {
    match severity {
        Severity::Info => &icons::INFO,
        Severity::Warn => &icons::WARNING,
        Severity::Error => &icons::ERROR,
    }
}

/// Something that is on or off.
struct Chip {
    key: &'static str,
    label: &'static str,
    picture: Option<&'static Icon>,
    count: Option<usize>,
    tone: Tone,
    on: bool,
    icon_only: bool,
}

impl Chip {
    fn on_press(self, help: &str, act: impl Fn(&mut Ui, &mut Tx) + 'static) -> El {
        let t = theme();
        let (fill, edge, ink) = if self.on {
            (self.tone.pill(), self.tone.edge(), self.tone.text())
        } else {
            (Color::TRANSPARENT, t.c.border_control, t.c.text_muted)
        };
        let words = |words: String, font| text(words).font(font).color(ink).a11y_hidden();
        let label = (!self.icon_only).then(|| words(self.label.into(), t.ty.small_label));
        let count = self
            .count
            .map(|count| words(count.to_string(), t.ty.small_number));
        row()
            .key(self.key)
            .role("toggle")
            .label(self.label)
            .checked(self.on)
            .focusable(true)
            .h(28.0)
            .min_w(28.0)
            .px(if self.icon_only { 0.0 } else { t.space.sm })
            .gap(6.0)
            .center()
            .radius(t.radius.control)
            .fill(fill)
            .border(1.0, edge)
            .motion(SPRING_SNAP)
            .hover_fill(t.c.bg_elevated)
            .hover_motion(SPRING_SNAP, SPRING_SNAP)
            .press_scale(PRESS_SCALE)
            .press_motion(SPRING_SNAP, SPRING_SNAP)
            .description(help)
            .help(help)
            .on_press(act)
            .children(
                self.picture
                    .map(|picture| icon(picture, 14.0).color(ink).a11y_hidden()),
            )
            .children(label)
            .children(count)
    }
}

fn severity_chip(s: &Ui, severity: Severity) -> El {
    let (key, what) = match severity {
        Severity::Info => ("log-info", "ordinary messages"),
        Severity::Warn => ("log-warn", "warnings"),
        Severity::Error => ("log-error", "errors"),
    };
    let on = s.log.shows(severity);
    let chip = Chip {
        key,
        label: severity.label(),
        picture: None,
        count: Some(s.log.count(severity)),
        tone: tone(severity),
        on,
        icon_only: false,
    };
    let help = format!("{} {what}", if on { "Hide" } else { "Show" });
    chip.on_press(&help, move |s, _| {
        s.log.toggle(severity, s.rows.checked());
    })
}

/// Severity, whose lines, and search. `short` saves words.
pub fn filters(s: &Ui, short: bool) -> El {
    let t = theme();
    let (all, checked) = if short {
        ("All", "Selected")
    } else {
        ("All clients", "Selected clients")
    };
    let amount = s.rows.checked().len();
    let scope = form::choices(
        "log-scope",
        "Whose lines to show",
        &[
            form::Choice::new(all),
            form::Choice::new(checked).count(amount),
        ],
        s.log.checked_only.into(),
        |s, choice, _| {
            s.log.checked_only = choice == 1;
            s.update_log();
        },
    )
    .description(format!("{} selected", util::count(amount, "client")));
    let search = form::search(
        LOG_SEARCH,
        "Search the log",
        &s.log.search,
        |s| &mut s.log.search,
        |s, _| s.update_log(),
    );
    row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(t.space.md)
        .center_y()
        .child(
            row()
                .gap(t.space.xs)
                .children(Severity::ALL.map(|severity| severity_chip(s, severity))),
        )
        .child(scope)
        .child(search.grow(1.0).shrink().min_w(120.0).max_w(360.0))
}

/// Following the newest line, copying and clearing.
pub fn actions(s: &Ui, icon_only: bool) -> El {
    let shown = s.log.shown_len();
    let follow = Chip {
        key: "log-follow",
        label: "Follow",
        picture: Some(&icons::FOLLOW),
        count: None,
        tone: Tone::Accent,
        on: s.log.follow,
        icon_only,
    };
    let help = if s.log.follow {
        "Stop following the newest line"
    } else {
        "Go to the newest line and stay there"
    };
    row()
        .gap(theme().space.xs)
        .center_y()
        .child(follow.on_press(help, |s, tx| {
            s.log.follow = !s.log.follow;
            if s.log.follow {
                tx.scroll_to_bottom_instant(LIST);
            } else {
                tx.release_stick_bottom(LIST);
            }
        }))
        .child(
            Button::new("Copy all")
                .key("log-copy")
                .icon(&icons::COPY)
                .small()
                .quiet()
                .icon_only(icon_only)
                .help("Copy the lines shown here")
                .blocked((shown == 0).then_some("No lines are shown, so there is nothing to copy"))
                .on_press(|s, tx| {
                    let lines = util::count(s.log.shown_len(), "line");
                    toasts::copy(&lines, &s.log.copy_text(), tx);
                }),
        )
        .child(
            Button::new("Clear")
                .key("log-clear")
                .icon(&icons::TRASH)
                .small()
                .quiet()
                .icon_only(icon_only)
                .help("Empty this view. An exported report still includes these lines.")
                .blocked(s.log.is_empty().then_some("The log is already empty"))
                .on_press(|s, _| s.log.clear()),
        )
}

fn line(line: &LogLine) -> El {
    let t = theme();
    let code = |words: &str| text(words).font(t.ty.code).selectable(true);
    let ink = match line.severity {
        Severity::Info => t.c.text_muted,
        Severity::Warn | Severity::Error => tone(line.severity).text(),
    };
    row()
        .role("listitem")
        .w_full()
        .min_h(LINE)
        .px(t.space.lg)
        .py(2.0)
        .gap(t.space.md)
        .items_start()
        .child(code(&line.at.format(TIME).to_string()).color(t.c.text_muted))
        .child(code(line.severity.label()).w(36.0).color(ink))
        .child(
            code(&line.text)
                .color(t.c.text_primary)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere(),
        )
}

/// The lines that pass the filters. Takes the height that is left.
pub fn list(s: &Ui) -> El {
    if s.log.shown_len() == 0 {
        return nothing(s);
    }
    let t = theme();
    let rows = col()
        .key("log-lines")
        .role("list")
        .label("Log lines")
        .w_full()
        .py(t.space.xs)
        .selection_group(true)
        .growth(GrowthSpec {
            spring: Spring::NONE,
            ..GrowthSpec::default()
        })
        .virtual_rows(
            s.log.shown_len(),
            LINE,
            |s: &Ui, i| {
                let seq = s.log.shown(i).map_or(0, |line| line.seq);
                seq.to_string().into()
            },
            |s: &Ui, i| s.log.shown(i).map_or_else(row, line),
        )
        .virtual_rows_version(s.log.version());
    t.kit.scroll_bar(
        col()
            .key(LIST)
            .label("Log")
            .w_full()
            .h(0.0)
            .grow(1.0)
            .focusable(true)
            .focus_ring(2.0, -2.0, t.c.border_focus)
            .scroll(ScrollSpec::stick_bottom())
            .on_at_bottom_if(|s: &mut Ui, at| std::mem::replace(&mut s.log.follow, at) != at)
            .child(rows),
    )
}

fn nothing(s: &Ui) -> El {
    let t = theme();
    let filtered = !s.log.is_empty();
    let (title, detail) = if filtered {
        (
            "No line matches",
            "The filters above hide every line of the log.",
        )
    } else {
        (
            "No lines yet",
            "MultiRoblox writes one whenever a client starts, closes or fails.",
        )
    };
    let reset = filtered.then(|| {
        Button::new("Show every line")
            .key("log-reset")
            .small()
            .on_press(|s, _| s.log.show_all())
            .mt(t.space.xs)
    });
    col()
        .key("log-empty")
        .w_full()
        .h(0.0)
        .grow(1.0)
        .center()
        .gap(t.space.xs)
        .px(t.space.lg)
        .child(
            text(title)
                .role("heading")
                .font(t.ty.heading)
                .color(t.c.text_primary),
        )
        .child(
            text(detail)
                .font(t.ty.body)
                .color(t.c.text_secondary)
                .wrap(),
        )
        .children(reset)
}

/// Explains why "Selected clients" hides nothing while no client is checked.
pub fn scope_note(s: &Ui) -> Option<El> {
    (s.log.checked_only && s.rows.checked().is_empty()).then(|| {
        form::note(
            &icons::INFO,
            "No client is selected on the Instances page, so lines about all of them are shown.",
        )
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::tests::{WIDE, click, open, press, rect, sent, settle, shows};
    use crate::backend::{Notice, UiEvent};
    use crate::logging::CAPACITY;
    use crate::scenes;
    use crate::state::Drawer;
    use crate::worker::WorkerEnd;
    use rune::{CopyError, Key, Runtime, clipboard};
    use std::ops::Range;

    pub fn read<T>(rt: &mut Runtime<Ui>, get: impl FnOnce(&Ui) -> T) -> T {
        let mut got = None;
        rt.update(|s, _| got = Some(get(s)));
        got.expect("the runtime calls it at once")
    }

    pub fn lines(seqs: Range<u64>) -> UiEvent {
        let line = |seq| LogLine {
            seq,
            at: chrono::Local::now(),
            severity: Severity::Info,
            instance: None,
            text: format!("Line {seq}").into(),
        };
        UiEvent::Log(seqs.map(line).collect())
    }

    fn drawer(fill: impl FnOnce(&mut Ui)) -> (Runtime<Ui>, WorkerEnd) {
        open(WIDE, |s| {
            fill(s);
            s.drawer = Drawer::Open;
        })
    }

    fn shown(rt: &mut Runtime<Ui>) -> usize {
        read(rt, |s| s.log.shown_len())
    }

    /// `Runtime::click` lands every scroll first, which sends the list back to its end.
    pub fn tap(rt: &mut Runtime<Ui>, x: f32, y: f32) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn add(rt: &mut Runtime<Ui>, seqs: Range<u64>) {
        rt.update(|s, _| {
            s.apply(lines(seqs), 0.0);
        });
        settle(rt);
    }

    #[test]
    fn chips_scope_and_search_narrow_the_list_and_one_button_undoes_them() {
        let (mut rt, _end) = drawer(scenes::instances_populated);
        let all = shown(&mut rt);
        click(&mut rt, "log-info");
        assert_eq!(shown(&mut rt), 2, "a warning and an error");
        click(&mut rt, "log-warn");
        click(&mut rt, "log-error");
        assert!(shows(&rt, "log-empty") && !shows(&rt, LIST));
        click(&mut rt, "log-reset");
        assert!(shows(&rt, LIST) && !shows(&rt, "log-empty"));
        assert_eq!(shown(&mut rt), all);

        rt.click_by_role("radio", "Selected clients");
        settle(&mut rt);
        assert_eq!(shown(&mut rt), all, "nothing is checked");
        assert!(read(&mut rt, |s| scope_note(s).is_some()));
        rt.update(|s, _| s.toggle_row(6));
        settle(&mut rt);
        assert!((2..all).contains(&shown(&mut rt)));
        assert!(read(&mut rt, |s| scope_note(s).is_none()));

        click(&mut rt, LOG_SEARCH);
        press(&mut rt, Key::Text("again".into()));
        assert_eq!(shown(&mut rt), 1);
    }

    #[test]
    fn copy_all_takes_the_lines_that_are_shown() {
        let (mut rt, _end) = drawer(scenes::instances_populated);
        let board = clipboard::memory();
        rt.use_clipboard(&board);
        click(&mut rt, "log-info");
        click(&mut rt, "log-copy");
        let copied = board.text().expect("something was copied");
        assert_eq!(copied.lines().count(), 2);
        assert!(copied.contains(" WARN  Test client: Closed unexpectedly"));
        assert!(copied.contains(" ERROR Farm 2: Roblox closed before its window opened"));
        settle(&mut rt);
        let said = read(&mut rt, |s| s.toasts.list()[0].notice.clone());
        assert_eq!(said, Notice::Done("Copied the 2 lines".into()));
    }

    #[test]
    fn copying_nothing_is_not_called_a_success() {
        let (mut rt, _end) = drawer(scenes::instances_populated);
        rt.click("log-copy");
        let copied = rt.take_copy_request().expect("a copy");
        let busy = CopyError::Failed("OpenClipboard failed (5)".into());
        rt.complete_copy(copied.id().expect("an answer is awaited"), Err(busy));
        settle(&mut rt);
        let said = read(&mut rt, |s| s.toasts.list()[0].notice.clone());
        assert!(matches!(said, Notice::Error(_)));
    }

    #[test]
    fn lines_can_be_selected_and_copied_with_the_keyboard() {
        let (mut rt, _end) = drawer(|s| {
            s.apply(lines(0..5), 0.0);
        });
        let board = clipboard::memory();
        rt.use_clipboard(&board);
        let [x, y, w, _] = rect(&rt, LIST);
        let row = |n: f32| y + LINE * n - 8.0;
        rt.pointer_move(x + 20.0, row(2.0));
        rt.pointer_down(x + 20.0, row(2.0));
        rt.pointer_move(x + w - 60.0, row(3.0));
        rt.pointer_up(x + w - 60.0, row(3.0));
        settle(&mut rt);
        press(&mut rt, Key::Command('c'));
        let copied = board.text().expect("something was copied");
        assert_eq!(copied.lines().count(), 2);
        assert!(copied.contains("\tINFO\tLine 1\n"));
    }

    #[test]
    fn clearing_only_empties_the_view() {
        let (mut rt, end) = drawer(scenes::instances_populated);
        click(&mut rt, "log-clear");
        assert!(shows(&rt, "log-empty") && !shows(&rt, "log-reset"));
        assert_eq!(sent(&end), []);
        click(&mut rt, "log-copy");
        assert!(
            read(&mut rt, |s| s.toasts.list().is_empty()),
            "there is nothing to copy"
        );
        add(&mut rt, 50..53);
        assert_eq!(shown(&mut rt), 3);
        assert!(shows(&rt, LIST));
    }

    #[test]
    fn scrolling_up_stops_following_until_it_is_asked_for_again() {
        let (mut rt, _end) = drawer(|s| {
            s.apply(lines(0..200), 0.0);
        });
        let follows = |rt: &mut Runtime<Ui>| read(rt, |s| s.log.follow);
        let press_follow = |rt: &mut Runtime<Ui>| {
            let [x, y, w, h] = rect(rt, "log-follow");
            tap(rt, x + w / 2.0, y + h / 2.0);
        };
        assert_eq!(rt.scroll_at_bottom(LIST), Some(true));
        add(&mut rt, 200..220);
        assert_eq!(rt.scroll_at_bottom(LIST), Some(true));
        assert!(follows(&mut rt));

        let [x, y, w, h] = rect(&rt, LIST);
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.wheel(x, y, 400.0);
        settle(&mut rt);
        assert!(!follows(&mut rt));
        let place = rt.scroll_offset_f64(LIST);
        add(&mut rt, 220..240);
        assert_eq!(rt.scroll_offset_f64(LIST), place, "the reader stays put");

        press_follow(&mut rt);
        assert!(follows(&mut rt));
        assert_eq!(rt.scroll_at_bottom(LIST), Some(true));

        press_follow(&mut rt);
        assert!(!follows(&mut rt));
        add(&mut rt, 240..260);
        assert_eq!(rt.scroll_at_bottom(LIST), Some(false));
        rt.wheel(x, y, -9000.0);
        settle(&mut rt);
        assert!(follows(&mut rt), "standing at the end follows again");
    }

    #[test]
    fn a_full_log_builds_only_the_lines_in_view() {
        let (rt, _end) = drawer(|s| {
            s.apply(lines(0..CAPACITY as u64), 0.0);
        });
        let rows = rt.elements();
        let rows = rows.iter().filter(|e| e.role == "listitem").count();
        assert!((7..40).contains(&rows), "{rows} rows were built");
    }
}
