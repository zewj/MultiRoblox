//! Colours, fonts and egui style: warm graphite, bone text, one lime accent.
//!
//! Why these choices: the app sits beside a full-screen game, so it is dark, but
//! warm (not the blue-black every tool uses) so it reads as an object, not a
//! default. Lime is the single accent and means "live" (lock held, the primary
//! action). Amber and red are status colours only. IBM Plex has a mechanical,
//! instrument-panel voice that suits a switchboard, and Plex Mono gives PIDs,
//! memory and uptime columns that line up.

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Visuals,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x14, 0x12, 0x0F);
pub const SURFACE: Color32 = Color32::from_rgb(0x1A, 0x18, 0x15);
pub const CARD: Color32 = Color32::from_rgb(0x21, 0x1E, 0x1A);
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x2B, 0x27, 0x23);
pub const INPUT: Color32 = Color32::from_rgb(0x10, 0x0E, 0x0C);
/// Hairlines between rows. Decorative only; controls use `EDGE`.
pub const HAIRLINE: Color32 = Color32::from_rgb(0x3A, 0x35, 0x2E);
/// Outline of every control (3:1 against the surfaces it sits on).
pub const EDGE: Color32 = Color32::from_rgb(0x6F, 0x68, 0x59);
pub const TEXT: Color32 = Color32::from_rgb(0xF1, 0xEB, 0xDD);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xB3, 0xA9, 0x95);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x9A, 0x90, 0x80);
pub const ACCENT: Color32 = Color32::from_rgb(0xC6, 0xF2, 0x4E);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xD8, 0xFA, 0x7A);
/// Text on top of the accent.
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x14, 0x12, 0x0F);
pub const WARN: Color32 = Color32::from_rgb(0xF2, 0xB7, 0x3F);
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x80, 0x78);

pub const RADIUS: u8 = 5;
pub const PANEL_RADIUS: u8 = 8;

pub fn semibold() -> FontFamily {
    FontFamily::Name("PlexSemiBold".into())
}

pub fn medium() -> FontFamily {
    FontFamily::Name("PlexMedium".into())
}

pub fn mono() -> FontFamily {
    FontFamily::Monospace
}

pub fn mono_medium() -> FontFamily {
    FontFamily::Name("PlexMonoMedium".into())
}

fn add_font(fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]) {
    fonts
        .font_data
        .insert(name.into(), Arc::new(FontData::from_static(bytes)));
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    add_font(
        &mut fonts,
        "PlexRegular",
        include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    );
    add_font(
        &mut fonts,
        "PlexMedium",
        include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"),
    );
    add_font(
        &mut fonts,
        "PlexSemiBold",
        include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    );
    add_font(
        &mut fonts,
        "PlexMono",
        include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    );
    add_font(
        &mut fonts,
        "PlexMonoMedium",
        include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf"),
    );
    let fallback = |family: FontFamily| -> Vec<String> {
        fonts.families.get(&family).cloned().unwrap_or_default()
    };
    let (prop_fallback, mono_fallback) = (
        fallback(FontFamily::Proportional),
        fallback(FontFamily::Monospace),
    );
    let with = |primary: &str, rest: &[String]| {
        let mut v = vec![primary.to_string()];
        v.extend(rest.iter().cloned());
        v
    };
    let entries = [
        (
            FontFamily::Proportional,
            with("PlexRegular", &prop_fallback),
        ),
        (medium(), with("PlexMedium", &prop_fallback)),
        (semibold(), with("PlexSemiBold", &prop_fallback)),
        (FontFamily::Monospace, with("PlexMono", &mono_fallback)),
        (mono_medium(), with("PlexMonoMedium", &mono_fallback)),
    ];
    for (family, list) in entries {
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);

    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.weak_text_color = Some(TEXT_DIM);
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.window_stroke = Stroke::new(1.0, HAIRLINE);
    visuals.window_corner_radius = CornerRadius::same(PANEL_RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS);
    visuals.extreme_bg_color = INPUT;
    visuals.text_edit_bg_color = Some(INPUT);
    visuals.faint_bg_color = ROW_HOVER;
    visuals.code_bg_color = INPUT;
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = DANGER;
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    visuals.striped = false;

    let r = CornerRadius::same(RADIUS);
    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = CARD;
    w.noninteractive.weak_bg_fill = CARD;
    w.noninteractive.bg_stroke = Stroke::new(1.0, HAIRLINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = ROW_HOVER;
    w.inactive.weak_bg_fill = ROW_HOVER;
    w.inactive.bg_stroke = Stroke::new(1.0, EDGE);
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.corner_radius = r;
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = Color32::from_rgb(0x38, 0x33, 0x2D);
    w.hovered.weak_bg_fill = Color32::from_rgb(0x38, 0x33, 0x2D);
    w.hovered.bg_stroke = Stroke::new(1.0, TEXT_MUTED);
    w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    // egui also uses the "active" look for the keyboard-focused widget, so this
    // 2px lime outline doubles as the visible focus ring.
    w.active.bg_fill = Color32::from_rgb(0x45, 0x3F, 0x37);
    w.active.weak_bg_fill = Color32::from_rgb(0x45, 0x3F, 0x37);
    w.active.bg_stroke = Stroke::new(2.0, ACCENT);
    w.active.fg_stroke = Stroke::new(1.0, TEXT);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = ROW_HOVER;
    w.open.weak_bg_fill = ROW_HOVER;
    w.open.bg_stroke = Stroke::new(1.0, EDGE);
    w.open.fg_stroke = Stroke::new(1.0, TEXT);
    w.open.corner_radius = r;

    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 6.0);
        style.spacing.interact_size = egui::vec2(40.0, 32.0);
        style.spacing.window_margin = Margin::same(16);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.text_edit_width = 280.0;
        style.spacing.scroll.floating = false;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.bar_inner_margin = 6.0;
        style.spacing.scroll.bar_outer_margin = 0.0;
        style.spacing.scroll.handle_min_length = 24.0;
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, medium())),
            (TextStyle::Heading, FontId::new(22.0, semibold())),
            (TextStyle::Monospace, FontId::new(13.0, mono())),
        ]
        .into();
    });
}
