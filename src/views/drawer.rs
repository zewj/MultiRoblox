//! The log drawer under every page.

use super::Room;
use crate::components::{Button, icons, log_list, panel};
use crate::logging::Severity;
use crate::motion::{self, SPRING_LAYOUT, SPRING_SNAP};
use crate::state::{Drawer, Ui};
use crate::theme::theme;
use crate::util;
use rune::{Cx, El, SpringPair, Transition, col, el, icon, row, text};
use std::f32::consts::PI;

const BAR: f32 = 36.0;
/// The line along the drawer's top edge.
const EDGE: f32 = 1.0;
const OPEN: f32 = 240.0;
/// How much of the dimmed page stays in view above the drawer at full height.
const PEEK: f32 = 40.0;
/// Below this width the drawer's buttons show only their icons.
const SHORT_BELOW: f32 = 960.0;

/// Puts the drawer under `page`, or over it when it is at full height.
pub fn wrap(s: &Ui, _cx: &mut Cx<Ui>, room: Room, page: El) -> El {
    let page = page.grow(1.0).min_h(0.0);
    let main = col().grow(1.0).shrink().min_w(0.0).h_full();
    let drawer = drawer(s, room);
    match s.drawer {
        Drawer::Closed => main.child(page).child(drawer.h(BAR)),
        Drawer::Open => main.child(page).child(drawer.h(BAR + OPEN)),
        Drawer::Full => main
            .child(page.inert())
            // The page keeps its size above the open drawer, so it doesn't move behind this one.
            .child(el().h(BAR + OPEN))
            .child(
                el().key("drawer-scrim")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(theme().c.scrim)
                    // The drawer's own button does the same and has a name.
                    .a11y_hidden()
                    .transition(motion::fade())
                    .on_press(|s: &mut Ui| s.drawer = Drawer::Open),
            )
            .child(drawer.pin(Some(0.0), Some(PEEK), Some(0.0), Some(0.0))),
    }
}

fn drawer(s: &Ui, room: Room) -> El {
    let t = theme();
    let open = s.drawer != Drawer::Closed;
    col()
        .key("drawer")
        .role("region")
        .label("Log")
        .w_full()
        .fill(t.c.bg_rail)
        .border_sides([EDGE, 0.0, 0.0, 0.0], t.c.border_subtle)
        .pt(EDGE)
        .child(bar(s, open))
        .children(open.then(|| body(s, room)))
}

fn bar(s: &Ui, open: bool) -> El {
    let t = theme();
    let (label, picture, next) = match s.drawer {
        Drawer::Closed | Drawer::Open => ("Full height", &icons::EXPAND, Drawer::Full),
        Drawer::Full => ("Normal height", &icons::SHRINK, Drawer::Open),
    };
    row()
        .w_full()
        .h(BAR - EDGE)
        .pr(t.space.sm)
        .gap(t.space.xs)
        .center_y()
        .child(toggle(s, open))
        .child(
            Button::new(label)
                .key("drawer-size")
                .icon(picture)
                .icon_only(true)
                .quiet()
                .small()
                .on_press(move |s, _| s.drawer = next),
        )
}

/// Everything on the bar but the button for the height, so it is easy to hit.
fn toggle(s: &Ui, open: bool) -> El {
    let t = theme();
    let warnings = s.log.count(Severity::Warn);
    let errors = s.log.count(Severity::Error);
    let last = s.log.last();
    let picture = last.map(|line| {
        icon(log_list::picture(line.severity), 14.0)
            .color(log_list::tone(line.severity).text())
            .a11y_hidden()
    });
    let newest: &str = last.map_or("No lines yet", |line| &line.text);
    let preview = text(newest)
        .font(t.ty.small)
        .color(t.c.text_secondary)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .truncate()
        .a11y_hidden();
    row()
        .key("drawer-toggle")
        .role("button")
        .label("Log")
        .description(format!(
            "{}, {}. {newest}",
            util::count(warnings, "warning"),
            util::count(errors, "error")
        ))
        .expanded(open)
        .focusable(true)
        .focus_ring(2.0, -2.0, t.c.border_focus)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .pl(t.space.lg)
        .pr(t.space.sm)
        .gap(t.space.sm)
        .center_y()
        .hover_fill(t.c.bg_surface)
        .hover_motion(SPRING_SNAP, SPRING_SNAP)
        .help(if open {
            "Close the log"
        } else {
            "Open the log"
        })
        .help_keys(["Ctrl", "`"])
        .on_press(|s: &mut Ui| s.toggle_drawer())
        .child(
            icon(&icons::CHEVRON_UP, 14.0)
                .color(t.c.text_secondary)
                .rotate(if open { PI } else { 0.0 })
                .rotate_motion(SPRING_LAYOUT)
                .a11y_hidden(),
        )
        .child(
            text("Log")
                .font(t.ty.small_label)
                .color(t.c.text_primary)
                .a11y_hidden(),
        )
        .children(picture)
        .child(preview)
        .child(counter(Severity::Warn, warnings))
        .child(counter(Severity::Error, errors))
}

fn counter(severity: Severity, amount: usize) -> El {
    let t = theme();
    let ink = if amount == 0 {
        t.c.text_muted
    } else {
        log_list::tone(severity).text()
    };
    row()
        .gap(t.space.xs)
        .center_y()
        .a11y_hidden()
        .child(icon(log_list::picture(severity), 14.0).color(ink))
        .child(text(amount.to_string()).font(t.ty.small_number).color(ink))
}

fn body(s: &Ui, room: Room) -> El {
    let t = theme();
    let short = room.content() < SHORT_BELOW;
    // It stays whole until the drawer has closed over it.
    let leaves = Transition::identity()
        .fade_last(0.01)
        .springs(SpringPair::new(SPRING_LAYOUT, SPRING_LAYOUT));
    col()
        .key("drawer-body")
        .w_full()
        .h(0.0)
        .grow(1.0)
        .transition(leaves)
        .child(
            row()
                .w_full()
                .px(t.space.lg)
                .pt(t.space.xs)
                .pb(t.space.sm)
                .gap(t.space.md)
                .justify_between()
                .center_y()
                .child(log_list::filters(s, short))
                .child(log_list::actions(s, short)),
        )
        .children(log_list::scope_note(s).map(|note| note.px(t.space.lg).pb(t.space.sm)))
        .child(panel::divider())
        .child(log_list::list(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, settle, shows};
    use crate::components::log_list::tests::{read, tap};
    use crate::scenes;
    use crate::state::Page;
    use rune::{Key, Runtime};

    fn state(rt: &mut Runtime<Ui>) -> Drawer {
        read(rt, |s| s.drawer)
    }

    #[test]
    fn it_opens_and_closes_by_click_and_shortcut() {
        let (mut rt, _end) = open(WIDE, scenes::instances_populated);
        assert_eq!(rect(&rt, "drawer")[3], BAR);
        assert!(!shows(&rt, "drawer-body"));
        click(&mut rt, "drawer-toggle");
        assert_eq!(state(&mut rt), Drawer::Open);
        assert_eq!(rect(&rt, "drawer")[3], BAR + OPEN);
        assert!(shows(&rt, "drawer-body"));
        press(&mut rt, Key::Command('`'));
        assert_eq!(state(&mut rt), Drawer::Closed);
        press(&mut rt, Key::Command('`'));
        click(&mut rt, "drawer-toggle");
        assert_eq!(state(&mut rt), Drawer::Closed);
    }

    #[test]
    fn full_height_leaves_by_its_button_the_dimmed_page_and_escape() {
        let (mut rt, _end) = open(WIDE, scenes::instances_populated);
        for leave in [
            (|rt| click(rt, "drawer-size")) as fn(&mut Runtime<Ui>),
            |rt| {
                let [x, y, _, _] = rect(rt, "drawer");
                tap(rt, x + 20.0, y - 10.0);
            },
            |rt| press(rt, Key::Escape),
        ] {
            click(&mut rt, "drawer-size");
            assert_eq!(state(&mut rt), Drawer::Full);
            let [_, top, _, height] = rect(&rt, "drawer");
            assert_eq!(top + height, WIDE.1);
            assert_eq!(top, rect(&rt, "drawer-scrim")[1] + PEEK);
            leave(&mut rt);
            assert_eq!(state(&mut rt), Drawer::Open);
            assert!(!shows(&rt, "drawer-scrim"));
        }
    }

    #[test]
    fn everything_has_a_name_at_full_height() {
        let (rt, _end) = open(WIDE, |s| {
            scenes::instances_populated(s);
            s.drawer = Drawer::Full;
        });
        let issues = rt.a11y_audit();
        assert!(issues.is_empty(), "{issues:#?}");
    }

    #[test]
    fn escape_closes_one_thing_at_a_time() {
        let (mut rt, _end) = open(WIDE, |s| {
            scenes::instances_populated(s);
            s.toggle_row(1);
            s.drawer = Drawer::Full;
        });
        let checked = |rt: &mut Runtime<Ui>| read(rt, |s| s.rows.checked().len());
        press(&mut rt, Key::Escape);
        assert_eq!((state(&mut rt), checked(&mut rt)), (Drawer::Open, 1));
        press(&mut rt, Key::Escape);
        assert_eq!((state(&mut rt), checked(&mut rt)), (Drawer::Open, 0));
        press(&mut rt, Key::Escape);
        assert_eq!(state(&mut rt), Drawer::Closed);
    }

    #[test]
    fn the_smallest_window_leaves_the_page_room() {
        let (mut rt, _end) = open(MIN_SIZE, scenes::instances_populated);
        click(&mut rt, "drawer-size");
        let top = rect(&rt, "drawer-scrim")[1];
        click(&mut rt, "drawer-size");
        let page = rect(&rt, "drawer")[1] - top;
        assert!(page >= 180.0, "the page is left with {page}");
    }

    #[test]
    fn the_search_ends_before_the_buttons_beside_it() {
        use crate::backend::UiEvent;
        use crate::logging::{LogLine, Severity};

        let line = |seq: u64| LogLine {
            seq,
            at: chrono::Local::now(),
            severity: Severity::ALL[seq as usize % 3],
            instance: None,
            text: format!("Line {seq}").into(),
        };
        for width in (800..1300).step_by(20) {
            let (rt, _end) = open((width as f32, 700.0), |s| {
                scenes::instances_populated(s);
                s.apply(UiEvent::Log((100..1100).map(line).collect()), 0.0);
                s.drawer = Drawer::Open;
            });
            let [x, _, w, _] = rect(&rt, "log-search");
            let follow = rect(&rt, "log-follow")[0];
            assert!(x + w <= follow, "{} reaches {follow} at {width}", x + w);
        }
    }

    #[test]
    fn the_log_stays_whole_while_the_drawer_closes_over_it() {
        let (mut rt, _end) = open(WIDE, scenes::instances_populated);
        click(&mut rt, "drawer-toggle");
        let [_, _, _, height] = rect(&rt, "drawer-body");
        rt.click("drawer-toggle");
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let leaving = rt.elements().into_iter().find(|e| {
            let key = e.key.as_deref();
            e.exiting && key == Some("drawer-body")
        });
        let leaving = leaving.expect("the log is still there");
        assert_eq!((leaving.rect[3], leaving.opacity), (height, 1.0));
        settle(&mut rt);
        assert!(!rt.elements().iter().any(|e| e.path.contains("drawer-body")));
    }

    #[test]
    fn ctrl_f_searches_the_log_while_it_covers_the_page() {
        let (mut rt, _end) = open(WIDE, scenes::instances_populated);
        click(&mut rt, "drawer-size");
        press(&mut rt, Key::Command('f'));
        press(&mut rt, Key::Text("farm".into()));
        let (shown, all) = read(&mut rt, |s| (s.log.shown_len(), s.log.len()));
        assert!((1..all).contains(&shown), "{shown} of {all} lines");
        assert_eq!(read(&mut rt, |s| s.page), Page::Instances);
    }
}
