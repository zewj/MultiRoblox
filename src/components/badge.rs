//! Pills and dots that say what state something is in.

use crate::instance::InstanceState;
use crate::motion::{SPRING_PULSE, SPRING_SNAP};
use crate::theme::{Tone, theme};
use rune::{El, Icon, el, icon, row, text};

/// Breathes while `pulse` is on. Always put words beside it.
pub fn dot(tone: Tone, pulse: bool) -> El {
    let dot = el()
        .size(7.0, 7.0)
        .radius(theme().radius.round)
        .fill(tone.hue())
        .motion(SPRING_SNAP)
        .a11y_hidden();
    if pulse {
        dot.looping(SPRING_PULSE)
    } else {
        dot
    }
}

/// An empty pill.
pub fn frame(tone: Tone) -> El {
    let t = theme();
    row()
        .h(22.0)
        .px(t.space.sm)
        .gap(6.0)
        .center_y()
        .radius(t.radius.round)
        .fill(tone.pill())
        .border(1.0, tone.edge())
        .motion(SPRING_SNAP)
}

pub fn pill(tone: Tone, label: &str, pulse: bool) -> El {
    frame(tone)
        .child(dot(tone, pulse))
        .child(text(label).font(theme().ty.small_label).color(tone.text()))
}

pub fn icon_pill(tone: Tone, picture: &'static Icon, label: &str) -> El {
    frame(tone)
        .child(icon(picture, 13.0).color(tone.text()).a11y_hidden())
        .child(text(label).font(theme().ty.small_label).color(tone.text()))
}

pub fn state_badge(state: &InstanceState) -> El {
    let pulse = state.holds_launch_slot() || *state == InstanceState::Stopping;
    pill(Tone::from(state), state.label(), pulse)
}

/// A small counter such as the one beside a page name.
pub fn count(tone: Tone, amount: usize) -> El {
    row()
        .h(18.0)
        .min_w(18.0)
        .px(5.0)
        .center()
        .radius(theme().radius.round)
        .fill(tone.pill())
        .child(
            text(amount.to_string())
                .font(theme().ty.small_number)
                .color(tone.text()),
        )
}

/// A plain word such as a tag. Not a state, so it has no colour.
pub fn tag(label: &str) -> El {
    let t = theme();
    row()
        .h(20.0)
        .px(7.0)
        .center_y()
        .radius(t.radius.control)
        .fill(t.c.border_subtle)
        .child(text(label).font(t.ty.small).color(t.c.text_secondary))
}
