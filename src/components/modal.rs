//! The frame every dialog shares: scrim, panel, title, body and buttons.

use crate::components::Button;
use crate::components::icons;
use crate::components::panel;
use crate::motion;
use crate::state::Ui;
use crate::theme::theme;
use rune::{El, ScrollSpec, Shadow, col, el, row, text};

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
        let t = theme();
        let (width, height) = window;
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
        // As tall as its content, until the panel can't grow any further.
        let body = t.kit.scroll_bar(
            col()
                .key("dialog-body")
                .w_full()
                .min_h(0.0)
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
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
            .role("dialog")
            .label(self.title.as_str())
            .modal(true, |s: &mut Ui| s.modal = None)
            .w(self.width.min(width - 2.0 * t.space.xxl))
            .max_h(height - 2.0 * t.space.xxl)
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
            .transition(motion::dialog())
            .child(header)
            .child(body)
            .children(footer);
        el().key(self.key)
            .absolute(0.0, 0.0)
            .size(width, height)
            .center()
            .fill(t.c.scrim)
            .transition(motion::fade())
            .child(panel)
    }
}
