//! Design tokens: one dark theme, and Rune's ready-made controls dressed in it.

use crate::config::Density;
use crate::instance::InstanceState;
use rune::tok::TextStyle;
use rune::{Color, Shadow};
use rune_kit::{CheckboxColors, FieldMetrics, Kit, PaletteFocus, PaletteSeed, SwitchLook};
use std::sync::OnceLock;

/// Bundled so the window looks the same on every system.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf"),
];
pub const FONT_FAMILIES: (&str, &str) = ("IBM Plex Sans", "IBM Plex Mono");

const RUNNING: u32 = 0x22C55E;
const LAUNCHING: u32 = 0xF59E0B;
const STOPPED: u32 = 0x94A3B8;
const FAILED: u32 = 0xEF4444;
const FAILED_LIGHT: u32 = 0xF87171;
const MUTEX: u32 = 0x38BDF8;
const ACCENT: u32 = 0x4F7CFF;
const ACCENT_LIGHT: u32 = 0x6690FF;

/// The windows in the app's mark: title bar, then the top and bottom of the page under it.
pub const MARK: [[u32; 3]; 3] = [
    [0x553FB9, 0x6A55FF, 0x7857FF],
    [0x6C47B9, 0x855EFF, 0x9763FF],
    [0xB95B53, 0xFF727B, 0xFF9260],
];

/// What a colour says. It never says it alone: words or an icon go with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Running,
    Launching,
    Stopped,
    Failed,
    Mutex,
    Accent,
}

impl Tone {
    /// For dots, bars and icons.
    pub fn hue(self) -> Color {
        Color::srgb(match self {
            Tone::Running => RUNNING,
            Tone::Launching => LAUNCHING,
            Tone::Stopped => STOPPED,
            Tone::Failed => FAILED,
            Tone::Mutex => MUTEX,
            Tone::Accent => ACCENT,
        })
    }

    /// The hue as text. Red and the accent are too dark for that, so they get a lighter step.
    pub fn text(self) -> Color {
        match self {
            Tone::Failed => Color::srgb(FAILED_LIGHT),
            Tone::Accent => Color::srgb(ACCENT_LIGHT),
            Tone::Running | Tone::Launching | Tone::Stopped | Tone::Mutex => self.hue(),
        }
    }

    pub fn pill(self) -> Color {
        self.hue().alpha(0.14)
    }

    pub fn edge(self) -> Color {
        self.hue().alpha(0.35)
    }
}

impl From<&InstanceState> for Tone {
    fn from(state: &InstanceState) -> Self {
        match state {
            InstanceState::Running => Tone::Running,
            InstanceState::Queued | InstanceState::PreparingLock | InstanceState::Spawning => {
                Tone::Launching
            }
            InstanceState::Idle | InstanceState::Stopping | InstanceState::Exited(_) => {
                Tone::Stopped
            }
            InstanceState::Failed(_) => Tone::Failed,
        }
    }
}

pub struct Colors {
    pub bg_canvas: Color,
    pub bg_rail: Color,
    pub bg_surface: Color,
    pub bg_elevated: Color,
    /// Dividers. Too faint to show where a control is.
    pub border_subtle: Color,
    /// The edge of a control: at least 3:1 on every surface.
    pub border_control: Color,
    pub border_focus: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    /// Icons and shapes only: too dim for reading.
    pub icon_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub accent_text: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub danger_hover: Color,
    pub danger_pressed: Color,
    pub on_danger: Color,
    /// Dims the page behind a dialog.
    pub scrim: Color,
}

pub struct Space {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
}

pub struct Radii {
    pub control: f32,
    pub card: f32,
    pub modal: f32,
    pub round: f32,
}

pub struct Typography {
    pub title: TextStyle,
    pub heading: TextStyle,
    pub body: TextStyle,
    pub label: TextStyle,
    pub small: TextStyle,
    pub small_label: TextStyle,
    /// Counters and times. Every digit is equally wide, so they don't jitter.
    pub number: TextStyle,
    pub small_number: TextStyle,
    /// The big value on a summary card.
    pub figure: TextStyle,
    /// Log lines, paths and error codes.
    pub code: TextStyle,
}

pub struct Theme {
    pub c: Colors,
    pub space: Space,
    pub radius: Radii,
    pub ty: Typography,
    /// Dresses Rune's ready-made controls.
    pub kit: Kit,
}

pub fn row_height(density: Density) -> f32 {
    match density {
        Density::Compact => 32.0,
        Density::Comfortable => 42.0,
    }
}

pub fn theme() -> &'static Theme {
    // Translucent tokens depend on how the window blends.
    static THEMES: [OnceLock<Theme>; 2] = [const { OnceLock::new() }; 2];
    THEMES[rune::theme::blends_srgb() as usize].get_or_init(build)
}

fn build() -> Theme {
    const TABULAR: &str = "'tnum' 1";
    let c = Colors {
        bg_canvas: Color::srgb(0x0A0B0E),
        bg_rail: Color::srgb(0x0F1116),
        bg_surface: Color::srgb(0x14171F),
        bg_elevated: Color::srgb(0x1C202B),
        border_subtle: Color::srgb(0x232836),
        border_control: Color::srgb(0x626D82),
        border_focus: Color::srgb(ACCENT),
        text_primary: Color::srgb(0xF1F5F9),
        text_secondary: Color::srgb(0x94A3B8),
        // The brief's #64748B only reaches 3.4:1 to 4.1:1, so text uses a lighter step of it.
        text_muted: Color::srgb(0x8290A6),
        icon_muted: Color::srgb(0x64748B),
        accent: Color::srgb(ACCENT),
        accent_hover: Color::srgb(ACCENT_LIGHT),
        // The brief's #3B63D6 leaves neither a white nor a dark label readable.
        accent_pressed: Color::srgb(0x4873F2),
        accent_text: Color::srgb(ACCENT_LIGHT),
        on_accent: Color::srgb(0x0A0B0E),
        danger: Color::srgb(FAILED),
        danger_hover: Color::srgb(FAILED_LIGHT),
        danger_pressed: Color::srgb(0xE84141),
        on_danger: Color::srgb(0x0A0B0E),
        scrim: Color::BLACK.alpha(0.62),
    };
    let radius = Radii {
        control: 6.0,
        card: 8.0,
        modal: 10.0,
        round: 999.0,
    };
    let kit = kit(&c, &radius);
    Theme {
        c,
        space: Space {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 20.0,
            xxl: 24.0,
        },
        radius,
        ty: Typography {
            title: TextStyle::new(18.0, 600.0).lh(24.0).tracking(-0.1),
            heading: TextStyle::new(14.0, 600.0).lh(20.0),
            body: TextStyle::new(13.0, 400.0).lh(18.0),
            label: TextStyle::new(13.0, 500.0).lh(18.0),
            small: TextStyle::new(12.0, 400.0).lh(16.0),
            small_label: TextStyle::new(12.0, 500.0).lh(16.0),
            number: TextStyle::new(13.0, 400.0).lh(18.0).features(TABULAR),
            small_number: TextStyle::new(12.0, 500.0).lh(16.0).features(TABULAR),
            figure: TextStyle::new(20.0, 600.0).lh(26.0).features(TABULAR),
            code: TextStyle::new(12.0, 400.0).lh(18.0).mono(),
        },
        kit,
    }
}

fn kit(tokens: &Colors, radius: &Radii) -> Kit {
    let seed = PaletteSeed {
        bg: tokens.bg_surface,
        fg: tokens.text_primary,
        accent: tokens.accent,
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Ink);
    kit.radius.sm = radius.control;
    kit.radius.md = radius.control;
    kit.radius.lg = radius.card;

    let c = &mut kit.c;
    c.text_accent = tokens.accent_text;
    c.icon_accent = tokens.accent;
    c.bg_icon_button_contrast = tokens.accent;
    c.submit_fg = tokens.on_accent;
    c.submit_icon = tokens.on_accent;
    c.submit_highlight = Color::TRANSPARENT;
    c.submit_hover = Color::WHITE.alpha(0.12);
    c.contrast_pressed = Color::BLACK.alpha(0.05);
    c.knob_on = Color::WHITE;
    c.border_active = tokens.accent;
    c.border_focus = tokens.border_focus;

    c.text_base = tokens.text_primary;
    c.text_muted = tokens.text_secondary;
    c.text_weak = tokens.text_secondary;
    c.text_faint = tokens.text_muted;
    c.icon_muted = tokens.text_secondary;
    c.std_icon = tokens.text_secondary;

    c.border_base = tokens.border_subtle;
    c.border_muted = tokens.border_control;
    c.border_weak = tokens.border_control;
    c.border_strong = tokens.border_control;
    c.std_border = tokens.border_control;
    c.border_hover = tokens.text_secondary;

    c.danger.fg = Tone::Failed.text();
    c.danger.icon = tokens.danger;
    c.danger.border = tokens.danger;

    // Switched off, a switch is nearly as dark as its card, so it needs an edge.
    kit.metrics.switch_look = Some(SwitchLook {
        track_border: 1.0,
        track_border_off: tokens.border_control,
        ..SwitchLook::flat(&kit)
    });
    kit.metrics.checkbox = Some(CheckboxColors {
        fill: tokens.accent,
        border: tokens.accent,
        mark: tokens.on_accent,
        ..CheckboxColors::kit(&kit)
    });
    kit.metrics.field = Some(FieldMetrics {
        focus_width: 2.0,
        focus_offset: -2.0,
        ..FieldMetrics::kit(&kit)
    });

    kit.ring = Some(|c| c.border_strong);
    // Inside the edge, like every other border here. Outside it, fields stick out of their column.
    let outline = vec![Shadow {
        spread: 1.0,
        color: tokens.border_control,
        inset: true,
        ..Shadow::default()
    }];
    kit.elevation.button_neutral = outline.clone();
    kit.elevation = kit.elevation.with_input(outline);
    kit
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_kit::over;

    fn ratio(a: Color, b: Color) -> f32 {
        // Colours hold linear light, which is what WCAG's luminance is defined on.
        let light = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    const TONES: [Tone; 6] = [
        Tone::Running,
        Tone::Launching,
        Tone::Stopped,
        Tone::Failed,
        Tone::Mutex,
        Tone::Accent,
    ];

    #[test]
    fn colours_meet_wcag_contrast_on_every_surface() {
        assert!((ratio(Color::WHITE, Color::BLACK) - 21.0).abs() < 0.01);
        let t = theme();
        let (c, k) = (&t.c, &t.kit.c);
        let mut checks = vec![
            ("label on accent", c.on_accent, c.accent, 4.5),
            ("label on hovered accent", c.on_accent, c.accent_hover, 4.5),
            (
                "label on pressed accent",
                c.on_accent,
                c.accent_pressed,
                4.5,
            ),
            ("label on danger", c.on_danger, c.danger, 4.5),
            ("label on hovered danger", c.on_danger, c.danger_hover, 4.5),
            (
                "label on pressed danger",
                c.on_danger,
                c.danger_pressed,
                4.5,
            ),
            (
                "kit label on hovered accent",
                k.submit_fg,
                over(k.submit_hover, c.accent),
                4.5,
            ),
            (
                "kit label on pressed accent",
                k.submit_fg,
                over(k.contrast_pressed, c.accent),
                4.5,
            ),
            (
                "error on the kit's error fill",
                k.danger.fg,
                k.danger.bg,
                4.5,
            ),
        ];
        for bg in [c.bg_canvas, c.bg_rail, c.bg_surface, c.bg_elevated] {
            checks.extend([
                ("primary text", c.text_primary, bg, 4.5),
                ("secondary text", c.text_secondary, bg, 4.5),
                ("muted text", c.text_muted, bg, 4.5),
                ("accent text", c.accent_text, bg, 4.5),
                ("placeholder", k.text_faint, bg, 4.5),
                ("muted icon", c.icon_muted, bg, 3.0),
                ("control edge", c.border_control, bg, 3.0),
                ("focus ring", c.border_focus, bg, 3.0),
            ]);
            for tone in TONES {
                checks.extend([
                    ("status text", tone.text(), bg, 4.5),
                    (
                        "status text on its pill",
                        tone.text(),
                        over(tone.pill(), bg),
                        4.5,
                    ),
                    ("status dot", tone.hue(), over(tone.pill(), bg), 3.0),
                ]);
            }
        }
        let failures: Vec<_> = checks
            .into_iter()
            .filter(|(_, a, b, least)| ratio(*a, *b) < *least)
            .map(|(what, a, b, least)| format!("{what}: {:.2} < {least}", ratio(a, b)))
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn both_bundled_fonts_are_used() {
        let text = rune::text::TextSystem::new(FONTS, FONT_FAMILIES);
        let family = |family| text.resolved_family(family);
        assert_eq!(
            family(rune::tok::Family::Sans).as_deref(),
            Some("IBM Plex Sans")
        );
        assert_eq!(
            family(rune::tok::Family::Mono).as_deref(),
            Some("IBM Plex Mono")
        );
    }

    #[test]
    fn numbers_never_change_width() {
        let mut text = rune::text::TextSystem::new(FONTS, FONT_FAMILIES);
        let ty = &theme().ty;
        for style in [ty.number, ty.small_number, ty.figure, ty.code] {
            let widths: Vec<f32> = ('0'..='9')
                .map(|digit| {
                    let digits = digit.to_string().repeat(4);
                    text.layout_rich(&digits, &[], style, 1.0, None).width()
                })
                .collect();
            assert!(
                widths.iter().all(|width| (width - widths[0]).abs() < 0.01),
                "{widths:?}"
            );
        }
    }
}
