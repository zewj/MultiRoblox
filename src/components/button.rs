//! Buttons. One is only finished by giving it its action, so none can be left without.

use crate::motion::{PRESS_SCALE, SPRING_SNAP};
use crate::state::Ui;
use crate::theme::{Tone, theme};
use rune::{Color, El, Icon, LoopSpec, Tx, icon, row, text};
use rune_kit::over;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Primary,
    Neutral,
    Quiet,
    Risky,
    Danger,
}

/// Turns while something is under way. Under Reduce Motion it is a still arc.
pub fn spinner(size: f32, ink: Color) -> El {
    icon(&super::icons::SPINNER, size)
        .color(ink)
        .looping(LoopSpec::rotation(0.9).fps(60.0))
        .a11y_hidden()
}

/// `Button::new("Launch").icon(&icons::LAUNCH).primary().on_press(|s, tx| ..)`
#[must_use]
pub struct Button {
    label: String,
    key: Option<String>,
    icon: Option<&'static Icon>,
    look: Look,
    small: bool,
    icon_only: bool,
    busy: bool,
    blocked: Option<String>,
    help: Option<String>,
    keys: &'static [&'static str],
}

impl Button {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            key: None,
            icon: None,
            look: Look::Neutral,
            small: false,
            icon_only: false,
            busy: false,
            blocked: None,
            help: None,
            keys: &[],
        }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The one main action of a view.
    pub fn primary(mut self) -> Self {
        self.look = Look::Primary;
        self
    }

    /// No fill or edge until it is hovered.
    pub fn quiet(mut self) -> Self {
        self.look = Look::Quiet;
        self
    }

    /// A dangerous action that asks first. Solid red is for the button that confirms it.
    pub fn risky(mut self) -> Self {
        self.look = Look::Risky;
        self
    }

    pub fn danger(mut self) -> Self {
        self.look = Look::Danger;
        self
    }

    /// 28 points high instead of 32.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Shows the label as a tooltip only.
    pub fn icon_only(mut self, on: bool) -> Self {
        self.icon_only = on;
        self
    }

    /// Work is under way: the icon becomes a spinner and presses do nothing.
    pub fn busy(mut self, on: bool) -> Self {
        self.busy = on;
        self
    }

    /// With a reason, the button can't be pressed and its tooltip says why.
    pub fn blocked(mut self, why: Option<impl Into<String>>) -> Self {
        self.blocked = why.map(Into::into);
        self
    }

    pub fn help(mut self, text: impl Into<String>) -> Self {
        self.help = Some(text.into());
        self
    }

    /// The shortcut that does the same.
    pub fn keys(mut self, keys: &'static [&'static str]) -> Self {
        self.keys = keys;
        self
    }

    pub fn on_press(self, act: impl Fn(&mut Ui, &mut Tx) + 'static) -> El {
        let t = theme();
        let c = &t.c;
        let height = if self.small { 28.0 } else { 32.0 };
        let clear = Color::TRANSPARENT;
        let (fill, hover, pressed, ink, edge) = match self.look {
            Look::Primary => (
                c.accent,
                c.accent_hover,
                c.accent_pressed,
                c.on_accent,
                clear,
            ),
            Look::Neutral => (
                c.bg_elevated,
                c.border_subtle,
                c.bg_surface,
                c.text_primary,
                c.border_control,
            ),
            Look::Quiet => (
                clear,
                c.bg_elevated,
                c.border_subtle,
                c.text_secondary,
                clear,
            ),
            Look::Risky => (
                c.bg_elevated,
                over(Tone::Failed.pill(), c.bg_elevated),
                over(Tone::Failed.pill(), c.bg_surface),
                Tone::Failed.text(),
                c.border_control,
            ),
            Look::Danger => (
                c.danger,
                c.danger_hover,
                c.danger_pressed,
                c.on_danger,
                clear,
            ),
        };
        let blocked = self.blocked.is_some();
        let (fill, ink, edge) = match (blocked, self.look) {
            (false, _) => (fill, ink, edge),
            (true, Look::Quiet) => (clear, c.icon_muted, clear),
            (true, _) => (c.bg_surface, c.icon_muted, c.border_subtle),
        };

        let picture = match (self.busy, self.icon) {
            (true, _) => Some(spinner(16.0, ink)),
            (false, picture) => picture.map(|picture| icon(picture, 16.0).color(ink)),
        };
        let mut button = row()
            .h(height)
            .center()
            .gap(6.0)
            .radius(t.radius.control)
            .fill(fill)
            .border(1.0, edge)
            .motion(SPRING_SNAP)
            .role("button")
            .label(self.label.as_str())
            .focusable(true)
            .children(picture.map(|picture| picture.a11y_hidden()));
        if self.icon_only {
            button = button.w(height);
        } else {
            let font = if self.small {
                t.ty.small_label
            } else {
                t.ty.label
            };
            button = button.px(if self.small { 10.0 } else { 12.0 }).child(
                text(self.label.as_str())
                    .font(font)
                    .color(ink)
                    .a11y_hidden(),
            );
        }
        if let Some(key) = self.key {
            button = button.key(key);
        }

        // Someone who can't press it still needs to learn why, so the reason beats other help.
        let help = match (&self.blocked, self.help, self.icon_only) {
            // An icon alone doesn't say what it is that can't be done.
            (Some(why), _, true) => Some(format!("{}. {why}", self.label)),
            (Some(why), _, false) => Some(why.clone()),
            (None, Some(help), _) => Some(help),
            (None, None, true) => Some(self.label),
            (None, None, false) => None,
        };
        if let Some(help) = help {
            button = button.description(help.as_str()).help(help);
        }
        if !self.keys.is_empty() {
            button = button.help_keys(self.keys.iter().copied());
        }
        if blocked || self.busy {
            return button.aria_disabled(true).cursor(rune::Cursor::NotAllowed);
        }
        button
            .hover_fill(hover)
            .press_fill(pressed)
            .hover_motion(SPRING_SNAP, SPRING_SNAP)
            .press_scale(PRESS_SCALE)
            .press_motion(SPRING_SNAP, SPRING_SNAP)
            .on_press(act)
    }
}
