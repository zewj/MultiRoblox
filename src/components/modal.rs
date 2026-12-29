//! What every dialog shares: the scrim, and a panel with a title, a body and buttons.

use crate::components::Button;
use crate::components::icons;
use crate::components::panel;
use crate::motion;
use crate::state::Ui;
use crate::theme::theme;
use rune::{El, ScrollSpec, Shadow, col, el, row, text};

/// Stays free under every dialog, so a message never lies over its buttons.
pub const MESSAGE_STRIP: f32 = 72.0;

/// Dims the window behind a dialog. It stays when one dialog replaces another.
pub fn scrim((width, height): (f32, f32)) -> El {
    el().key("scrim")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(theme().c.scrim)
        .transition(motion::fade())
}

/// A quiet button at the left end of a dialog's buttons, its words in line with the body.
pub fn aside(button: El) -> El {
    row().grow(1.0).ml(-theme().space.md).child(button)
}

pub struct Dialog {
    pub key: &'static str,
    pub title: String,
    pub width: f32,
    pub body: Vec<El>,
    /// Right-aligned, with the main action last.
    pub buttons: Vec<El>,
}

impl Dialog {
    /// Escape, the close button and a click on the scrim all close it.
    pub fn build(self, window: (f32, f32)) -> El {
        self.frame(window, |panel| panel.role("dialog"))
    }

    /// For a question. A screen reader reads its body out as soon as it opens.
    pub fn ask(self, window: (f32, f32)) -> El {
        self.frame(window, |panel| {
            panel.role("alertdialog").described_by("dialog-body")
        })
    }

    fn frame(self, window: (f32, f32), purpose: impl FnOnce(El) -> El) -> El {
        let t = theme();
        let (width, height) = window;
        let margin = t.space.xxl;
        let header = row()
            .w_full()
            .h(48.0)
            .pl(t.space.lg)
            .pr(t.space.sm)
            .gap(t.space.sm)
            .justify_between()
            .center_y()
            .child(
                text(self.title.as_str())
                    .role("heading")
                    .font(t.ty.heading)
                    .color(t.c.text_primary)
                    .shrink()
                    .truncate(),
            )
            .child(
                Button::new("Close")
                    .key("dialog-close")
                    .icon(&icons::CLOSE)
                    .icon_only(true)
                    .quiet()
                    .small()
                    .on_press(|s, _| s.modal = None),
            );
        // As tall as its content until the panel reaches its limit, then it scrolls.
        let body = t.kit.scroll_bar(
            col()
                .key("dialog-body")
                .w_full()
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_edge_fade(t.space.lg)
                .child(
                    col()
                        .w_full()
                        .px(t.space.lg)
                        .pb(t.space.lg)
                        .gap(t.space.md)
                        .children(self.body),
                ),
        );
        let footer = (!self.buttons.is_empty()).then(|| {
            col().w_full().child(panel::divider()).child(
                row()
                    .w_full()
                    .px(t.space.lg)
                    .py(t.space.md)
                    .gap(t.space.sm)
                    .justify_end()
                    .center_y()
                    .children(self.buttons),
            )
        });
        let panel = col()
            .key("dialog-panel")
            .label(self.title.as_str())
            .modal(true, |s: &mut Ui| s.modal = None)
            // The first field gets the focus after it was drawn. This draws it again, with its ring.
            .on_focus_within_change(|_: &mut Ui, _, _| {})
            .w(self.width.min(width - 2.0 * margin))
            .max_h(height - margin - MESSAGE_STRIP)
            .radius(t.radius.modal)
            .fill(t.c.bg_surface)
            .border(1.0, t.c.border_control)
            .clip_rounded(t.radius.modal)
            .box_shadow(Shadow {
                y: 16.0,
                blur: 48.0,
                color: rune::Color::BLACK.alpha(0.5),
                ..Shadow::default()
            })
            .child(header)
            .child(body)
            .children(footer);
        // Of what leaves together, only the outermost element plays its exit.
        el().key(self.key)
            .absolute(0.0, 0.0)
            .size(width, height)
            .pt(margin)
            .pb(MESSAGE_STRIP)
            .center()
            .transition(motion::dialog())
            .child(purpose(panel))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::app::MIN_SIZE;
    use crate::app::tests::{WIDE, click, open, press, rect, settle, shows};
    use crate::scenes;
    use crate::state::{Modal, Page};
    use rune::{Key, KeyEvent, Mods, Runtime};

    /// Every word on screen, one element to a line.
    pub fn words(rt: &Runtime<Ui>) -> String {
        let elements = rt.elements();
        let shown = elements.iter().filter(|e| !e.exiting);
        let texts: Vec<&str> = shown.filter_map(|e| e.text.as_deref()).collect();
        texts.join("\n")
    }

    /// Why the button with this key can't be pressed.
    pub fn blocked(rt: &Runtime<Ui>, key: &str) -> Option<String> {
        let elements = rt.elements();
        let button = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("nothing is keyed {key}"));
        button
            .disabled
            .then(|| button.description.clone().unwrap_or_default())
    }

    fn focus(rt: &Runtime<Ui>) -> Option<&str> {
        rt.presented_focus_key()
    }

    #[test]
    fn tab_goes_round_inside_the_dialog() {
        let (mut rt, _end) = open(WIDE, scenes::confirm_kill_all);
        assert_eq!(focus(&rt), Some("confirm-cancel"));
        let mut seen = Vec::new();
        for _ in 0..6 {
            press(&mut rt, Key::Tab);
            seen.push(focus(&rt).unwrap_or_default().to_owned());
        }
        assert_eq!(seen[..3], seen[3..]);
        seen.truncate(3);
        seen.sort();
        assert_eq!(seen, ["confirm-cancel", "confirm-yes", "dialog-close"]);
    }

    #[test]
    fn the_focus_goes_back_to_the_button_that_opened_it() {
        let (mut rt, _end) = open(WIDE, |s| s.show(Page::Settings));
        rt.focus_by_role("button", "Reset to defaults");
        press(&mut rt, Key::Enter);
        assert_eq!(focus(&rt), Some("confirm-cancel"));
        press(&mut rt, Key::Escape);
        assert_eq!(focus(&rt), Some("reset-settings"));
    }

    #[test]
    fn escape_the_cross_and_a_click_beside_it_close_it() {
        let close: [fn(&mut Runtime<Ui>); 3] = [
            |rt| press(rt, Key::Escape),
            |rt| click(rt, "dialog-close"),
            |rt| {
                rt.pointer_down(20.0, 700.0);
                rt.pointer_up(20.0, 700.0);
                settle(rt);
            },
        ];
        for close in close {
            let (mut rt, _end) = open(WIDE, scenes::confirm_kill_all);
            assert!(shows(&rt, "confirm-kill-all"));
            close(&mut rt);
            assert!(rt.state.modal.is_none() && !shows(&rt, "confirm-kill-all"));
        }
    }

    #[test]
    fn a_long_body_scrolls_and_its_buttons_stay_in_view() {
        let (mut rt, _end) = open(MIN_SIZE, scenes::launch_dialog);
        rt.click_by_role("radio", "Game");
        settle(&mut rt);
        let bottom = |rt: &Runtime<Ui>, key| {
            let [_, y, _, h] = rect(rt, key);
            y + h
        };
        assert!(bottom(&rt, "dialog-panel") <= MIN_SIZE.1 - MESSAGE_STRIP);
        assert!(bottom(&rt, "launch-go") < bottom(&rt, "dialog-panel"));
        let scrolled = |rt: &Runtime<Ui>| rt.scroll_offset_f64("dialog-body").map(|(_, y)| y);
        assert_eq!(scrolled(&rt), Some(0.0));
        let [x, y, ..] = rect(&rt, "dialog-body");
        rt.wheel(x + 40.0, y + 40.0, -400.0);
        settle(&mut rt);
        assert!(scrolled(&rt) > Some(0.0));
    }

    /// How visible the panel is, how large, and how far down it sits, until it stops changing.
    fn frames(rt: &mut Runtime<Ui>) -> Vec<[f32; 3]> {
        let mut frames: Vec<[f32; 3]> = Vec::new();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let panel = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("dialog-panel"));
            let Some(panel) = panel else { break };
            frames.push([panel.opacity, panel.scale, panel.rect[1]]);
        }
        frames.dedup();
        frames
    }

    #[test]
    fn it_grows_in_and_leaves_the_way_it_came() {
        let (mut rt, _end) = open(WIDE, scenes::instances_populated);
        rt.update(|s, tx| {
            tx.animated();
            s.modal = Some(Modal::KillAll);
        });
        let opening = frames(&mut rt);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        let closing = frames(&mut rt);
        assert!(!shows(&rt, "scrim") && !shows(&rt, "dialog-panel"));

        let (first, last) = (opening[0], opening[opening.len() - 1]);
        assert!(first[0] < 0.1 && first[1] < 0.965, "{first:?}");
        assert_eq!(last[..2], [1.0, 1.0]);
        assert!(first[2] > last[2] + 8.0, "it rises into place");
        let grows = |[a, b]: &[[f32; 3]; 2]| a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2];
        assert!(opening.array_windows().all(grows), "{opening:?}");
        assert!(closing.len() < opening.len(), "leaving is quicker");
        let reversed: Vec<[f32; 3]> = closing.into_iter().rev().collect();
        assert!(reversed.array_windows().all(grows), "{reversed:?}");
    }

    #[test]
    fn under_reduce_motion_it_is_there_at_once() {
        let (mut rt, _end) = open(WIDE, |s| s.config.interface.reduce_motion = true);
        rt.update(|s, tx| {
            tx.animated();
            s.modal = Some(Modal::KillAll);
        });
        let opening = frames(&mut rt);
        assert_eq!((opening.len(), &opening[0][..2]), (1, &[1.0, 1.0][..]));
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        assert!(frames(&mut rt).is_empty());
    }

    #[test]
    fn the_window_stays_dim_when_one_dialog_replaces_another() {
        let (mut rt, _end) = open(WIDE, scenes::launch_dialog);
        rt.click("launch-save");
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.presented("scrim").map(|(_, opacity)| opacity), Some(1.0));
        }
        assert!(matches!(rt.state.modal, Some(Modal::EditProfile(_))));
    }
}
