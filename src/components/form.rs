//! Inputs with their labels, hints and errors.

use crate::motion::SPRING_SNAP;
use crate::state::Ui;
use crate::theme::theme;
use rune::{El, Icon, Key, TextEdit, Tx, col, icon, row, text};
use rune_kit::{
    NumberField, NumberFieldState, SegmentedControl, SegmentedLook, Select, SelectAppearance,
    Switch, TextInput,
};
use std::rc::Rc;

fn words(label: &str, detail: &str) -> El {
    let t = theme();
    let detail = (!detail.is_empty()).then(|| {
        text(detail)
            .font(t.ty.small)
            .color(t.c.text_secondary)
            .wrap()
    });
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0)
        .child(text(label).font(t.ty.label).color(t.c.text_primary).wrap())
        .children(detail)
}

fn line(words: El, control: El) -> El {
    row()
        .w_full()
        .min_h(36.0)
        .gap(theme().space.lg)
        .justify_between()
        .center_y()
        .child(words)
        .child(control)
}

/// What a setting does on the left, its control on the right.
pub fn setting(label: &str, detail: &str, control: El) -> El {
    line(words(label, detail), control)
}

/// A switch with its explanation, which can be clicked too. With `blocked` it can't be used, and
/// that reason replaces the explanation.
pub fn toggle(
    key: &str,
    label: &str,
    detail: &str,
    on: bool,
    blocked: Option<&str>,
    set: impl Fn(&mut Ui, bool, &mut Tx) + 'static,
) -> El {
    let detail = blocked.unwrap_or(detail);
    let mut words = words(label, detail);
    let mut switch = Switch::new(on).key(key).label(label).hide_label().flat();
    if blocked.is_some() {
        switch = switch.state(rune_kit::State::Disabled);
    } else {
        let set = Rc::new(set);
        let flip = Rc::clone(&set);
        switch = switch.on_toggle_tx(move |s: &mut Ui, tx| set(s, !on, tx));
        // The switch already says all of this to a screen reader and takes the keyboard.
        words = words
            .on_press(move |s: &mut Ui, tx: &mut Tx| flip(s, !on, tx))
            .focusable(false)
            .a11y_hidden();
    }
    let switch = switch
        .build(&theme().kit)
        .description(detail)
        // It is drawn 16 high, which is too small a target.
        .min_h(24.0);
    line(words, switch)
}

/// A text field under its label. An error replaces the hint.
pub fn field(label: &str, hint: &str, error: Option<&str>, control: El) -> El {
    let t = theme();
    let note = match error {
        Some(error) => Some(
            text(error)
                .key("error")
                .role("alert")
                .font(t.ty.small)
                .color(t.kit.c.danger.fg)
                .wrap(),
        ),
        None if hint.is_empty() => None,
        None => Some(
            text(hint)
                .key("hint")
                .font(t.ty.small)
                .color(t.c.text_muted)
                .wrap(),
        ),
    };
    col()
        .w_full()
        .gap(6.0)
        .child(text(label).font(t.ty.small_label).color(t.c.text_secondary))
        .child(control)
        .children(note)
}

/// `edit` picks the field's text out of the state. Key the element that `build` returns.
pub fn text_input(
    label: &str,
    placeholder: &str,
    value: &TextEdit,
    edit: impl for<'a> Fn(&'a mut Ui) -> &'a mut TextEdit + 'static,
) -> TextInput {
    TextInput::new(value)
        .label(label)
        .width(None)
        .placeholder(placeholder)
        .on_edit(edit)
}

pub fn search(
    key: &str,
    label: &str,
    value: &TextEdit,
    edit: impl for<'a> Fn(&'a mut Ui) -> &'a mut TextEdit + Copy + 'static,
    changed: impl Fn(&mut Ui, &mut Tx) + Copy + 'static,
) -> El {
    let mut input = text_input(label, label, value, edit)
        .leading_icon(&super::icons::SEARCH)
        // Escape closes what is open here too. Only when nothing is does it leave the field.
        .on_key_preview(|s: &mut Ui, event, _| event.key == Key::Escape && s.escape())
        .on_change(changed);
    if !value.text.is_empty() {
        let field = key.to_owned();
        input = input
            .clear_button()
            .clear_button_label("Clear the search")
            .on_action(move |s: &mut Ui, tx| {
                edit(s).clear();
                changed(s, tx);
                tx.focus(field.as_str(), false);
            });
    }
    input.build(&theme().kit).key(key)
}

/// A whole number with stepper buttons. `commit` runs once a valid value is settled.
pub struct Number<'a> {
    pub key: &'static str,
    pub label: &'a str,
    pub suffix: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub value: &'a NumberFieldState,
}

impl Number<'_> {
    pub fn build(
        self,
        edit: impl for<'a> Fn(&'a mut Ui) -> &'a mut NumberFieldState + 'static,
        commit: impl Fn(&mut Ui, f64) + 'static,
    ) -> El {
        let field = NumberField::new(self.value)
            .label(self.label)
            .range(self.min..=self.max)
            .integer()
            .step(self.step)
            .stepper(true)
            .allow_empty(false)
            // Any lower and the stepper's buttons shrink below 24 points.
            .height(32.0)
            .on_edit(edit)
            .on_commit(move |s: &mut Ui, value: Option<f64>| {
                if let Some(value) = value {
                    commit(s, value);
                }
            });
        let field = if self.suffix.is_empty() {
            field
        } else {
            field.suffix(self.suffix)
        };
        field.build(&theme().kit).key(self.key)
    }
}

/// A few choices side by side, with a pill that slides to the chosen one.
pub struct Choice<'a> {
    pub label: &'a str,
    pub icon: Option<&'static Icon>,
    pub count: Option<usize>,
}

impl<'a> Choice<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            count: None,
        }
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }
}

pub fn choices(
    key: &'static str,
    label: &str,
    choices: &[Choice<'_>],
    chosen: usize,
    pick: impl Fn(&mut Ui, usize, &mut Tx) + Clone + 'static,
) -> El {
    let t = theme();
    let labels: Vec<&str> = choices.iter().map(|choice| choice.label).collect();
    let mut control = SegmentedControl::new(&labels, Some(chosen))
        .key(key)
        .label(label)
        .fit()
        .look(SegmentedLook {
            track_fill: t.c.bg_rail,
            track_border_width: 1.0,
            track_border_color: t.c.border_subtle,
            indicator_fill: t.c.bg_elevated,
            indicator_border_width: 1.0,
            indicator_border_color: t.c.border_control,
            indicator_elevated: false,
            hover_fill: t.c.bg_elevated,
            active_ink: t.c.text_primary,
            inactive_ink: t.c.text_secondary,
            flat: false,
        });
    for (i, choice) in choices.iter().enumerate() {
        if let Some(icon) = choice.icon {
            control = control.icon(i, icon);
        }
        if let Some(count) = choice.count {
            let ink = if i == chosen {
                t.c.text_primary
            } else {
                t.c.text_muted
            };
            let count = count.to_string();
            control = control
                .trailing(
                    i,
                    text(count.as_str())
                        .font(t.ty.small_number)
                        .color(ink)
                        .motion(SPRING_SNAP)
                        .a11y_hidden(),
                )
                .description(i, count);
        }
    }
    control.on_pick(pick).build(&t.kit)
}

/// A drop-down. Only one is open at a time.
pub fn select(
    s: &Ui,
    key: &'static str,
    label: &str,
    names: &[&str],
    current: &str,
    layer: &mut Vec<El>,
    choose: impl Fn(&mut Ui, &str, &mut Tx) + Clone + 'static,
) -> El {
    Select::new(key, names)
        .label(label)
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .match_trigger_width()
        .menu_min_width(160.0)
        .max_height(320.0)
        .press_on_return(true)
        .open(s.open_menu == Some(key))
        .on_toggle(move |s: &mut Ui| {
            s.open_menu = (s.open_menu != Some(key)).then_some(key);
        })
        .on_close(move |s: &mut Ui| {
            if s.open_menu == Some(key) {
                s.open_menu = None;
            }
        })
        .on_choose(move |s: &mut Ui, name: &str, tx: &mut Tx| {
            s.open_menu = None;
            choose(s, name, tx);
        })
        .build(&theme().kit, layer)
        .max_w_full()
}

/// A keyboard shortcut, drawn as keycaps.
pub fn keycaps(keys: &[&str]) -> El {
    let t = theme();
    row()
        .gap(t.space.xs)
        .center_y()
        .children(keys.iter().map(|key| {
            row()
                .h(22.0)
                .min_w(22.0)
                .px(6.0)
                .center()
                .radius(t.radius.control)
                .fill(t.c.bg_elevated)
                .border(1.0, t.c.border_control)
                .child(text(*key).font(t.ty.small_label).color(t.c.text_primary))
        }))
}

/// An icon with a line of help, for something people should know before they act.
pub fn note(picture: &'static Icon, words: &str) -> El {
    let t = theme();
    row()
        .w_full()
        .gap(t.space.sm)
        .items_start()
        .child(
            icon(picture, 14.0)
                .color(t.c.text_secondary)
                .mt(1.0)
                .a11y_hidden(),
        )
        .child(
            text(words)
                .font(t.ty.small)
                .color(t.c.text_secondary)
                .shrink()
                .wrap(),
        )
}
