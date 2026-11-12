//! Reusable bits of chrome: panels, status lamp, toggle, buttons and text styles.

use crate::theme;
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, Sense, Stroke, Ui,
    Widget,
};

/// A bordered block. Used for settings groups and preset editors, not for every thing.
pub fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::HAIRLINE))
        .corner_radius(CornerRadius::same(theme::PANEL_RADIUS))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn title(text: &str) -> RichText {
    RichText::new(text)
        .size(16.0)
        .family(theme::semibold())
        .color(theme::TEXT)
}

pub fn muted(text: &str) -> RichText {
    RichText::new(text).size(13.0).color(theme::TEXT_MUTED)
}

pub fn small_dim(text: &str) -> RichText {
    RichText::new(text).size(12.0).color(theme::TEXT_DIM)
}

/// Numbers that must line up: PIDs, memory, uptime.
pub fn num(text: impl Into<String>) -> RichText {
    RichText::new(text.into())
        .size(13.0)
        .family(theme::mono())
        .color(theme::TEXT)
}

pub fn section(ui: &mut Ui, heading: &str, sub: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(title(heading));
        if !sub.is_empty() {
            ui.label(muted(sub));
        }
    });
}

/// A dot plus a word: a status readout. The dot only ever marks a real state.
pub fn lamp(ui: &mut Ui, text: &str, color: Color32) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color);
        ui.label(
            RichText::new(text)
                .size(13.5)
                .family(theme::medium())
                .color(theme::TEXT),
        );
    })
    .response
}

/// Square-cornered switch; draws a focus ring when reached by keyboard.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = egui::vec2(44.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(response.id, *on);
        let off = Color32::from_rgb(0x3A, 0x35, 0x2E);
        let bg = off.lerp_to_gamma(theme::ACCENT, t);
        let radius = CornerRadius::same(6);
        let painter = ui.painter();
        painter.rect_filled(rect, radius, bg);
        let ring = if response.has_focus() {
            Stroke::new(2.0, theme::TEXT)
        } else if response.hovered() {
            Stroke::new(1.0, theme::TEXT_MUTED)
        } else {
            Stroke::new(1.0, theme::EDGE)
        };
        painter.rect_stroke(rect, radius, ring, egui::StrokeKind::Inside);
        let thumb = egui::Rect::from_min_size(
            egui::pos2(
                egui::lerp((rect.left() + 4.0)..=(rect.right() - 4.0 - 16.0), t),
                rect.top() + 4.0,
            ),
            egui::vec2(16.0, 16.0),
        );
        let thumb_color = if *on {
            theme::ON_ACCENT
        } else {
            theme::TEXT_MUTED
        };
        painter.rect_filled(thumb, CornerRadius::same(3), thumb_color);
    }
    response
}

#[derive(Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Ghost,
    Danger,
}

fn styled_button(ui: &mut Ui, text: &str, kind: ButtonKind, small: bool) -> Response {
    let (fill, stroke, fg, hover_fill, focus) = match kind {
        ButtonKind::Primary => (
            theme::ACCENT,
            Stroke::NONE,
            theme::ON_ACCENT,
            theme::ACCENT_HOVER,
            Stroke::new(2.0, theme::TEXT),
        ),
        ButtonKind::Ghost => (
            Color32::TRANSPARENT,
            Stroke::new(1.0, theme::EDGE),
            theme::TEXT,
            Color32::from_rgb(0x38, 0x33, 0x2D),
            Stroke::new(2.0, theme::ACCENT),
        ),
        ButtonKind::Danger => (
            Color32::TRANSPARENT,
            Stroke::new(1.0, theme::DANGER),
            theme::DANGER,
            theme::DANGER.gamma_multiply(0.16),
            Stroke::new(2.0, theme::ACCENT),
        ),
    };
    let (size, height, pad) = if small {
        (12.5, 28.0, egui::vec2(10.0, 4.0))
    } else {
        (14.0, 36.0, egui::vec2(16.0, 6.0))
    };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = pad;
        let v = &mut ui.style_mut().visuals.widgets;
        for w in [&mut v.hovered, &mut v.active] {
            w.weak_bg_fill = hover_fill;
            w.bg_fill = hover_fill;
        }
        v.inactive.weak_bg_fill = fill;
        v.inactive.bg_fill = fill;
        v.hovered.bg_stroke = if matches!(kind, ButtonKind::Primary) {
            Stroke::NONE
        } else {
            stroke
        };
        v.active.bg_stroke = focus;
        egui::Button::new(
            RichText::new(text)
                .size(size)
                .family(theme::medium())
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .min_size(egui::vec2(0.0, height))
        .ui(ui)
    })
    .inner
}

pub fn button(ui: &mut Ui, text: &str, kind: ButtonKind) -> Response {
    styled_button(ui, text, kind, false)
}

pub fn small_button(ui: &mut Ui, text: &str, kind: ButtonKind) -> Response {
    styled_button(ui, text, kind, true)
}

/// A settings row: title + description on the left, a toggle on the right.
pub fn setting_row(ui: &mut Ui, heading: &str, description: &str, value: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(48.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                RichText::new(heading)
                    .size(14.0)
                    .family(theme::medium())
                    .color(theme::TEXT),
            );
            ui.label(muted(description));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = toggle(ui, value).changed();
        });
    });
    changed
}

pub fn divider(ui: &mut Ui) {
    let rect = ui.available_rect_before_wrap();
    let y = rect.top() + 4.0;
    ui.painter()
        .hline(rect.x_range(), y, Stroke::new(1.0, theme::HAIRLINE));
    ui.add_space(9.0);
}
