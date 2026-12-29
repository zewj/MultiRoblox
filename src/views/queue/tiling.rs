//! Which layout windows are arranged in, and doing it now.

use crate::components::{Button, form, icons, panel};
use crate::config::TileLayout;
use crate::motion::{PRESS_SCALE, SPRING_SNAP};
use crate::state::Ui;
use crate::theme::theme;
use crate::util;
use rune::{El, Icon, Orientation, Tx, col, el, icon, row, text};

const UNSUPPORTED: &str = "MultiRoblox can't move windows on this system";
/// The monitor in a preview, 16 by 9.
const MONITOR: (f32, f32) = (112.0, 63.0);

pub fn card(s: &Ui) -> El {
    let t = theme();
    let supported = s.features().tiling;
    let chosen = s.config.rules.tile_layout;
    let open = s
        .rows
        .all()
        .iter()
        .filter(|row| row.view.has_window)
        .count();
    let blocked = match open {
        _ if !supported => Some(UNSUPPORTED),
        0 => Some("No client has a window open"),
        _ => None,
    };
    let presets = col()
        .key("layouts")
        .role("radiogroup")
        .label("Window layout")
        .orientation(Orientation::Horizontal)
        .focus_group()
        .w_full()
        .equal_columns(TileLayout::ALL.len())
        .gap(t.space.md)
        .children(TileLayout::ALL.map(|layout| preset(layout, layout == chosen, supported)));
    let arrange = Button::new("Arrange windows now")
        .key("arrange")
        .icon(picture(chosen))
        .blocked(blocked)
        .on_press(|s, tx| s.tile(s.config.rules.tile_layout, tx));
    let state = match blocked {
        Some(why) => format!("{why}."),
        None => format!("{} open.", util::count(open, "window")),
    };
    panel::card(
        "Window tiling",
        Some("For arranging the open windows here, and for launches that arrange theirs."),
        vec![
            presets,
            row()
                .w_full()
                .gap(t.space.md)
                .center_y()
                .child(arrange)
                .child(form::note(&icons::INFO, &state).shrink().min_w(0.0)),
        ],
    )
}

fn picture(layout: TileLayout) -> &'static Icon {
    match layout {
        TileLayout::Grid => &icons::GRID,
        TileLayout::Cascade => &icons::CASCADE,
        TileLayout::SideBySide => &icons::SIDE_BY_SIDE,
    }
}

fn key(layout: TileLayout) -> &'static str {
    match layout {
        TileLayout::Grid => "layout-grid",
        TileLayout::Cascade => "layout-cascade",
        TileLayout::SideBySide => "layout-side-by-side",
    }
}

fn preset(layout: TileLayout, chosen: bool, supported: bool) -> El {
    let t = theme();
    let ink = if supported {
        t.c.text_primary
    } else {
        t.c.text_muted
    };
    let (width, edge) = if chosen && supported {
        (2.0, t.c.accent)
    } else {
        (1.0, t.c.border_control)
    };
    let preset = col()
        .key(key(layout))
        .role("radio")
        .label(layout.label())
        .checked(chosen)
        .focusable(true)
        .padding(t.space.sm)
        .gap(t.space.sm)
        .radius(t.radius.control)
        .border(width, edge)
        .motion(SPRING_SNAP)
        .child(preview(layout, chosen && supported))
        .child(
            row()
                .w_full()
                .h(24.0)
                .px(t.space.xs)
                .gap(6.0)
                .center_y()
                .a11y_hidden()
                .child(icon(picture(layout), 16.0).color(ink))
                .child(text(layout.label()).font(t.ty.label).color(ink).grow(1.0))
                .children(chosen.then(|| {
                    icon(&icons::CHECK, 16.0).color(if supported { t.c.accent_text } else { ink })
                })),
        );
    if supported {
        preset
            .hover_fill(t.c.bg_elevated)
            .press_scale(PRESS_SCALE)
            .press_motion(SPRING_SNAP, SPRING_SNAP)
            .on_press(move |s: &mut Ui, tx: &mut Tx| {
                s.change(|config| config.rules.tile_layout = layout, tx);
            })
    } else {
        preset.aria_disabled(true).help(UNSUPPORTED)
    }
}

/// Four windows on a monitor, placed the way the layout places them.
fn preview(layout: TileLayout, lit: bool) -> El {
    let t = theme();
    let (w, h) = MONITOR;
    let (fill, edge) = if lit {
        (t.c.accent.alpha(0.22), t.c.accent_text)
    } else {
        (t.c.bg_elevated, t.c.border_control)
    };
    let windows = (0..4_u8).map(|i| {
        let (column, line) = (f32::from(i % 2), f32::from(i / 2));
        let n = f32::from(i);
        let [x, y, wide, high] = match layout {
            TileLayout::Grid => [column / 2.0, line / 2.0, 0.5, 0.5],
            TileLayout::Cascade => [n * 0.13, n * 0.13, 0.6, 0.6],
            TileLayout::SideBySide => [n / 4.0, 0.0, 0.25, 1.0],
        };
        // A point of the monitor shows on every side, so neighbours stay apart.
        el().absolute(x * w + 2.0, y * h + 2.0)
            .size(wide * w - 2.0, high * h - 2.0)
            .radius(2.0)
            .fill(t.c.bg_canvas)
            .child(
                el().w_full()
                    .h_full()
                    .radius(2.0)
                    .fill(fill)
                    .border(1.0, edge)
                    .motion(SPRING_SNAP),
            )
    });
    row()
        .w_full()
        .py(t.space.md)
        .justify_center()
        .radius(t.radius.control)
        .fill(t.c.bg_canvas)
        .a11y_hidden()
        .child(
            el().size(w + 2.0, h + 2.0)
                .radius(3.0)
                .border(1.0, t.c.border_subtle)
                .children(windows),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{click, open, press, sent};
    use crate::backend::{Features, SystemInfo, UiCommand, UiEvent};
    use crate::scenes;
    use rune::Key;

    /// Tall enough for the whole page.
    const TALL: (f32, f32) = (1180.0, 1400.0);

    fn chosen(commands: &[UiCommand]) -> Vec<TileLayout> {
        commands
            .iter()
            .map(|command| match command {
                UiCommand::Configure(config) => config.rules.tile_layout,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_layout_is_picked_with_the_mouse_or_the_arrow_keys() {
        let (mut rt, end) = open(TALL, scenes::queue_empty);
        click(&mut rt, "layout-cascade");
        press(&mut rt, Key::Right);
        assert_eq!(
            chosen(&sent(&end)),
            [TileLayout::Cascade, TileLayout::SideBySide]
        );
    }

    #[test]
    fn open_windows_are_arranged_in_the_picked_layout() {
        let (mut rt, end) = open(TALL, |s| {
            s.config.rules.tile_layout = TileLayout::SideBySide;
            scenes::queue_finished(s);
        });
        click(&mut rt, "arrange");
        assert_eq!(sent(&end), [UiCommand::Tile(TileLayout::SideBySide)]);
    }

    #[test]
    fn arranging_is_blocked_without_a_window_or_support() {
        let (mut rt, end) = open(TALL, scenes::queue_empty);
        click(&mut rt, "arrange");
        assert_eq!(sent(&end), []);

        let (mut rt, end) = open(TALL, |s| {
            scenes::queue_finished(s);
            let features = Features {
                simulated: true,
                tiling: false,
                autostart: false,
            };
            let system = SystemInfo {
                elevated: false,
                features,
            };
            s.apply(UiEvent::System(system), 0.0);
        });
        click(&mut rt, "arrange");
        click(&mut rt, "layout-cascade");
        assert_eq!(sent(&end), []);
    }
}
