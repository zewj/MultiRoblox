//! The navigation on the left.

use super::{RAIL_NARROW, RAIL_WIDE, Room};
use crate::components::{badge, icons};
use crate::instance::InstanceState;
use crate::logging::Severity;
use crate::motion::{PRESS_SCALE, SPRING_LAYOUT, SPRING_SNAP, fade};
use crate::rows::Filter;
use crate::state::{Page, Ui};
use crate::theme::{Tone, theme};
use rune::{
    Color, Current, Cursor, El, FocusGroupAxis, Icon, Side, Tx, col, el, icon, row, spacer, text,
};

const REPOSITORY: &str = "https://github.com/zewj/MultiRoblox";

const ITEM: f32 = 36.0;
const GAP: f32 = 4.0;
const EDGE: f32 = 8.0;
const PICTURE: f32 = 18.0;
/// Puts the icons in the middle of the folded rail, so folding never moves them.
const PICTURE_INSET: f32 = (RAIL_NARROW - PICTURE) / 2.0 - EDGE;

pub fn view(s: &Ui, room: Room) -> El {
    let t = theme();
    let folded = room.rail_collapsed;
    let current = Page::ALL.iter().position(|page| *page == s.page);
    let pages = col()
        .key("rail-pages")
        .w_full()
        .gap(GAP)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_active(key(s.page))
        .children(current.into_iter().flat_map(highlight))
        .children(Page::ALL.map(|page| item(s, page, folded)));
    col()
        .key("rail")
        .role("navigation")
        .label("Pages")
        .w(room.rail)
        .h_full()
        .px(EDGE)
        .py(t.space.md)
        .gap(GAP)
        .fill(t.c.bg_rail)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.c.border_subtle)
        .clip_fade_x_edges(0.0, EDGE)
        .child(pages)
        .child(spacer())
        .children((!folded).then(disclaimer))
        .child(repository(folded))
        .child(fold(room))
}

fn key(page: Page) -> &'static str {
    match page {
        Page::Instances => "rail-instances",
        Page::Profiles => "rail-profiles",
        Page::Queue => "rail-queue",
        Page::Diagnostics => "rail-diagnostics",
        Page::Settings => "rail-settings",
    }
}

fn picture(page: Page) -> &'static Icon {
    match page {
        Page::Instances => &icons::INSTANCES,
        Page::Profiles => &icons::PROFILES,
        Page::Queue => &icons::QUEUE,
        Page::Diagnostics => &icons::DIAGNOSTICS,
        Page::Settings => &icons::SETTINGS,
    }
}

/// The current page's pill and the bar on it. Both glide to the page that opens, with the edge
/// that leads running ahead of the one that follows.
fn highlight(at: usize) -> [El; 2] {
    let t = theme();
    let top = at as f32 * (ITEM + GAP);
    [
        el().key("rail-indicator")
            .absolute(0.0, top)
            .w_full()
            .h(ITEM)
            .radius(t.radius.control)
            .fill(t.c.bg_elevated),
        el().key("rail-bar")
            .absolute(0.0, top + 10.0)
            .size(3.0, ITEM - 20.0)
            .radius(1.5)
            .fill(t.c.accent),
    ]
    .map(|part| part.lead(SPRING_SNAP, SPRING_LAYOUT).a11y_hidden())
}

/// What a page has waiting for someone: how many, and of what.
fn count(s: &Ui, page: Page) -> Option<(Tone, usize, &'static str)> {
    let (tone, amount, what) = match page {
        Page::Instances => (Tone::Running, s.rows.count(Filter::Running), "running"),
        Page::Queue => {
            let queued = |row: &&crate::rows::Row| row.view.state == InstanceState::Queued;
            (
                Tone::Launching,
                s.rows.all().iter().filter(queued).count(),
                "waiting",
            )
        }
        Page::Diagnostics => match s.log.count(Severity::Error) {
            1 => (Tone::Failed, 1, "error"),
            errors => (Tone::Failed, errors, "errors"),
        },
        Page::Profiles | Page::Settings => return None,
    };
    (amount > 0).then_some((tone, amount, what))
}

fn item(s: &Ui, page: Page, folded: bool) -> El {
    let t = theme();
    let current = s.page == page;
    let count = count(s, page);
    let name = match count {
        Some((_, amount, what)) => format!("{}, {amount} {what}", page.label()),
        None => page.label().to_owned(),
    };
    let ink = if current {
        t.c.text_primary
    } else {
        t.c.text_secondary
    };
    let mut item = line(picture(page), page.label(), &name, ink, folded)
        .key(key(page))
        .role("button")
        .on_press(move |s: &mut Ui| s.show(page));
    if let Some((tone, amount, _)) = count {
        item = item.child(if folded {
            dot(tone)
        } else {
            badge::count(tone, amount).key("count").a11y_hidden()
        });
    }
    if current {
        item.current(Current::Page)
    } else {
        lit_by_hover(item)
    }
}

/// The badge of a folded item. The number is in its tooltip.
fn dot(tone: Tone) -> El {
    el().key("dot")
        .absolute(PICTURE_INSET + PICTURE - 4.0, 6.0)
        .size(9.0, 9.0)
        .radius(theme().radius.round)
        .fill(tone.hue())
        .border(2.0, theme().c.bg_rail)
        .a11y_hidden()
}

/// A row of the rail: an icon, and words that leave before the closing edge reaches them.
fn line(picture: &'static Icon, words: &str, name: &str, ink: Color, folded: bool) -> El {
    let t = theme();
    let inked = |part: El| {
        part.color(ink)
            .group_color(t.c.text_primary)
            .group_motion(SPRING_SNAP, SPRING_SNAP)
            .a11y_hidden()
    };
    let line = row()
        .w_full()
        .h(ITEM)
        .pl(PICTURE_INSET)
        .pr(6.0)
        .gap(6.0)
        .center_y()
        .radius(t.radius.control)
        .label(name)
        .focusable(true)
        .focus_ring(2.0, -2.0, t.c.border_focus)
        .cursor(Cursor::Pointer)
        .motion(SPRING_SNAP)
        .frame_motion(SPRING_LAYOUT)
        .press_scale(PRESS_SCALE)
        .child(inked(icon(picture, PICTURE)));
    if folded {
        line.help(name).help_side(Side::Right)
    } else {
        line.child(inked(
            text(words)
                .key("words")
                .font(t.ty.label)
                .pl(t.space.xs)
                .grow(1.0)
                .shrink()
                .truncate()
                .transition(fade()),
        ))
    }
}

fn lit_by_hover(line: El) -> El {
    line.hover_group()
        .hover_fill(theme().c.bg_surface)
        .hover_motion(SPRING_SNAP, SPRING_SNAP)
}

fn disclaimer() -> El {
    let t = theme();
    text("Community tool. Not affiliated with Roblox Corporation.")
        .key("rail-disclaimer")
        .font(t.ty.small)
        .color(t.c.text_muted)
        .wrap()
        .w(RAIL_WIDE - 2.0 * (EDGE + PICTURE_INSET))
        .mx(PICTURE_INSET)
        .mb(t.space.sm)
        .transition(fade())
}

fn repository(folded: bool) -> El {
    let words = "View on GitHub";
    let ink = theme().c.text_secondary;
    lit_by_hover(line(&icons::EXTERNAL, words, words, ink, folded))
        .key("rail-repository")
        .href(REPOSITORY)
}

fn fold(room: Room) -> El {
    let t = theme();
    let folded = room.rail_collapsed;
    let name = if folded {
        "Expand navigation"
    } else {
        "Collapse navigation"
    };
    let button = |ink| {
        line(&icons::SIDEBAR, "Collapse", name, ink, folded)
            .key("rail-fold")
            .role("button")
            .expanded(!folded)
    };
    if room.rail_forced {
        let why = "Make the window wider to expand the navigation";
        return button(t.c.icon_muted)
            .aria_disabled(true)
            .cursor(Cursor::NotAllowed)
            .description(why)
            .help(why);
    }
    lit_by_hover(button(t.c.text_secondary)).on_press(move |s: &mut Ui, tx: &mut Tx| {
        s.change(|config| config.interface.rail_collapsed = !folded, tx);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, focused, open, press, rect, sent};
    use crate::backend::UiCommand;
    use crate::scenes;
    use rune::{ElementInfo, Key, Runtime};

    fn element(rt: &Runtime<Ui>, wanted: &str) -> ElementInfo {
        let mut all = rt.elements().into_iter();
        all.find(|e| !e.exiting && e.key.as_deref() == Some(wanted))
            .unwrap_or_else(|| panic!("nothing is keyed {wanted}"))
    }

    #[test]
    fn every_page_opens_from_the_rail_and_the_highlight_follows() {
        let (mut rt, _end) = open(WIDE, |_| ());
        for page in Page::ALL.into_iter().rev() {
            click(&mut rt, key(page));
            rt.update(|s, _| assert_eq!(s.page, page));
            assert_eq!(rect(&rt, "rail-indicator"), rect(&rt, key(page)));
        }
    }

    #[test]
    fn arrow_keys_move_between_the_pages_and_enter_opens_one() {
        let (mut rt, _end) = open(WIDE, |s| s.page = Page::Queue);
        rt.update(|_, tx| tx.focus("rail-queue", true));
        for (pressed, expected) in [
            (Key::Down, "rail-diagnostics"),
            (Key::Home, "rail-instances"),
            (Key::End, "rail-settings"),
            (Key::Up, "rail-diagnostics"),
        ] {
            press(&mut rt, pressed);
            assert_eq!(focused(&rt), expected);
        }
        rt.update(|s, _| assert_eq!(s.page, Page::Queue));
        press(&mut rt, Key::Enter);
        rt.update(|s, _| assert_eq!(s.page, Page::Diagnostics));
    }

    #[test]
    fn counts_are_part_of_the_names_in_both_forms() {
        for folded in [false, true] {
            let (rt, _end) = open(WIDE, |s| {
                scenes::instances_populated(s);
                s.config.interface.rail_collapsed = folded;
            });
            for (page, name) in [
                (Page::Instances, "Instances, 3 running"),
                (Page::Queue, "Queue & rules"),
                (Page::Diagnostics, "Diagnostics & logs, 1 error"),
            ] {
                let item = element(&rt, key(page));
                assert_eq!(item.accessible_name.as_deref(), Some(name));
                assert_eq!(
                    item.help.is_some(),
                    folded,
                    "a tooltip when there are no words"
                );
            }
        }
    }

    #[test]
    fn folding_is_remembered_unless_the_window_forces_it() {
        let (mut rt, end) = open(WIDE, |_| ());
        for (folded, width) in [(true, RAIL_NARROW), (false, RAIL_WIDE)] {
            click(&mut rt, "rail-fold");
            assert_eq!(rect(&rt, "rail")[2], width);
            assert_eq!(element(&rt, "rail-fold").expanded, Some(!folded));
            match sent(&end).as_slice() {
                [UiCommand::Configure(config)] => {
                    assert_eq!(config.interface.rail_collapsed, folded);
                }
                other => panic!("{other:?}"),
            }
        }
        let (mut rt, end) = open(MIN_SIZE, |_| ());
        click(&mut rt, "rail-fold");
        assert_eq!(sent(&end), []);
        let fold = element(&rt, "rail-fold");
        assert!(fold.disabled && fold.help.is_some_and(|why| why.contains("wider")));
    }

    #[test]
    fn the_repository_opens_in_the_browser() {
        let (mut rt, _end) = open(WIDE, |_| ());
        click(&mut rt, "rail-repository");
        assert_eq!(rt.take_url_requests(), [REPOSITORY]);
    }
}
