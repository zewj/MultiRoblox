//! What pages are made of: headers, cards, lists of facts, empty states and scrolling.

use crate::components::Button;
use crate::components::icons;
use crate::motion;
use crate::theme::theme;
use crate::toasts;
use rune::{Align, El, Icon, ScrollSpec, col, el, icon, row, text};

/// The page's name, one line on what it is for, and its actions on the right.
pub fn page_header(title: &str, detail: &str, actions: Vec<El>) -> El {
    let t = theme();
    let detail = (!detail.is_empty()).then(|| {
        text(detail)
            .font(t.ty.body)
            .color(t.c.text_secondary)
            .wrap()
    });
    row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(t.space.lg)
        .child(
            col()
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .role("heading")
                        .font(t.ty.title)
                        .color(t.c.text_primary),
                )
                .children(detail),
        )
        .child(row().gap(t.space.sm).center_y().children(actions))
}

/// A bordered surface with nothing in it yet.
pub fn surface() -> El {
    let t = theme();
    col()
        .w_full()
        .radius(t.radius.card)
        .fill(t.c.bg_surface)
        .border(1.0, t.c.border_subtle)
}

/// A titled group of settings or facts.
pub fn card(title: &str, detail: Option<&str>, body: Vec<El>) -> El {
    let t = theme();
    surface().child(
        col()
            .w_full()
            .padding(t.space.lg)
            .gap(t.space.md)
            .child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(
                        text(title)
                            .role("heading")
                            .font(t.ty.heading)
                            .color(t.c.text_primary),
                    )
                    .children(detail.map(|detail| {
                        text(detail)
                            .font(t.ty.small)
                            .color(t.c.text_secondary)
                            .wrap()
                    })),
            )
            .children(body),
    )
}

pub fn divider() -> El {
    el().w_full()
        .h(1.0)
        .fill(theme().c.border_subtle)
        .a11y_hidden()
}

/// One fact: what it is on the left, its value on the right.
pub fn fact(label: &str, value: El) -> El {
    let t = theme();
    row()
        .w_full()
        .min_h(24.0)
        .gap(t.space.lg)
        .justify_between()
        .center_y()
        .child(text(label).font(t.ty.body).color(t.c.text_secondary))
        .child(row().shrink().min_w(0.0).justify_end().child(value))
}

/// The usual value for a [`fact`].
pub fn value(words: impl Into<String>) -> El {
    let t = theme();
    let words = words.into();
    text(words.as_str())
        .font(t.ty.number)
        .color(t.c.text_primary)
        .shrink()
        .truncate()
        .help_when_truncated(words)
}

/// A path, code or id that can be copied.
pub fn copyable(key: &str, what: &str, words: &str) -> El {
    let value = code(words).truncate_middle().help_when_truncated(words);
    with_copy(key, what, words, value)
}

/// Every entry of a list. Without its middle, two numbers would read like one.
pub fn copyable_list(key: &str, what: &str, words: &str) -> El {
    with_copy(key, what, words, code(words).wrap())
}

fn code(words: &str) -> El {
    let t = theme();
    text(words).font(t.ty.code).color(t.c.text_primary).shrink()
}

fn with_copy(key: &str, what: &str, words: &str, value: El) -> El {
    let t = theme();
    let (what, copied) = (what.to_owned(), words.to_owned());
    row()
        .shrink()
        .min_w(0.0)
        .gap(t.space.xs)
        .center_y()
        .child(value)
        .child(
            Button::new(format!("Copy {what}"))
                .key(key)
                .icon(&icons::COPY)
                .icon_only(true)
                .quiet()
                .small()
                .on_press(move |_, tx| toasts::copy(&what, &copied, tx)),
        )
}

/// Says why there is nothing here and what to do about it.
pub fn empty_state(picture: &'static Icon, title: &str, detail: &str, actions: Vec<El>) -> El {
    let t = theme();
    col()
        .key("empty-state")
        .w_full()
        .grow(1.0)
        .center()
        .gap(t.space.sm)
        .padding(t.space.xl)
        .transition(motion::fade())
        .child(icon(picture, 32.0).color(t.c.icon_muted).a11y_hidden())
        .child(
            text(title)
                .role("heading")
                .font(t.ty.heading)
                .color(t.c.text_primary)
                .pt(t.space.xs),
        )
        .child(
            text(detail)
                .font(t.ty.body)
                .color(t.c.text_secondary)
                .max_w(420.0)
                .wrap()
                .align(Align::Center),
        )
        .child(
            row()
                .pt(t.space.sm)
                .gap(t.space.sm)
                .center_y()
                .children(actions),
        )
}

/// Takes the space that is left and scrolls. Everything above it needs a bounded height.
pub fn scrolling(key: &'static str, content: El) -> El {
    theme().kit.scroll_bar(
        col()
            .key(key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(content),
    )
}

/// A page of cards: scrolls as a whole and keeps a comfortable reading width.
pub fn page(key: &'static str, header: El, cards: Vec<El>) -> El {
    let t = theme();
    scrolling(
        key,
        col()
            .w_full()
            .max_w(1040.0)
            .padding(t.space.lg)
            .gap(t.space.lg)
            .child(header)
            .children(cards),
    )
}
