//! Semantic colours and text styles for the launcher's interface.

use rune::Color;
use rune::tok::TextStyle;

fn color(value: &str) -> Color {
    rune::hex(value).unwrap_or(Color::WHITE)
}

pub const HERO: TextStyle = TextStyle::new(26.0, 700.0).tracking(-0.3);
pub const H1: TextStyle = TextStyle::new(20.0, 680.0).tracking(-0.2);
pub const H2: TextStyle = TextStyle::new(15.0, 650.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 450.0);
pub const TINY: TextStyle = TextStyle::new(11.0, 500.0);
pub const MONO: TextStyle = TextStyle::new(12.0, 450.0).mono();
pub const MONO_SMALL: TextStyle = TextStyle::new(11.0, 450.0).mono();

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub bg_deep: Color,
    pub card: Color,
    pub card_border: Color,
    pub card_border_strong: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub separator: Color,
    pub control_track: Color,
    pub hover: Color,
    pub press: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub accent_hover: Color,
    pub accent_press: Color,
    pub accent_text: Color,
    pub on_accent: Color,
    pub good: Color,
    pub warn: Color,
    pub danger: Color,
    /// Dimming layer behind modal dialogs.
    pub scrim: Color,
}

impl Theme {
    pub fn current(dark: bool) -> Self {
        if dark {
            Self::dark_theme()
        } else {
            Self::light_theme()
        }
    }

    fn dark_theme() -> Self {
        let accent = color("#6C8CFF");
        Self {
            dark: true,
            bg: color("#161B25"),
            bg_deep: color("#11151D"),
            card: color("#1D2431"),
            card_border: color("#2D3748"),
            card_border_strong: color("#3F4C63"),
            text: color("#E8EDF7"),
            text_secondary: color("#9AA7BD"),
            text_muted: color("#6E7C94"),
            separator: color("#273142"),
            control_track: color("#222A38"),
            hover: color("#273041"),
            press: color("#2F3A4E"),
            accent,
            accent_alt: color("#9A7BFF"),
            accent_hover: color("#809CFF"),
            accent_press: color("#5878F0"),
            accent_text: color("#A3B5FF"),
            on_accent: color("#FFFFFF"),
            good: color("#4ADE80"),
            warn: color("#FBBF24"),
            danger: color("#F87171"),
            scrim: color("#000000").alpha(0.55),
        }
    }

    fn light_theme() -> Self {
        let accent = color("#4F6EF7");
        Self {
            dark: false,
            bg: color("#E6EAF2"),
            bg_deep: color("#DBE1EC"),
            card: color("#F6F8FB"),
            card_border: color("#CFD8E6"),
            card_border_strong: color("#B4C0D4"),
            text: color("#131A26"),
            text_secondary: color("#526079"),
            text_muted: color("#7B879C"),
            separator: color("#D7DFEB"),
            control_track: color("#DFE5F0"),
            hover: color("#E0E6F1"),
            press: color("#D3DCE9"),
            accent,
            accent_alt: color("#7C5CFC"),
            accent_hover: color("#3F5EEC"),
            accent_press: color("#3450D6"),
            accent_text: color("#3B57E0"),
            on_accent: color("#FFFFFF"),
            good: color("#16A34A"),
            warn: color("#D97706"),
            danger: color("#DC2626"),
            scrim: color("#000000").alpha(0.35),
        }
    }
}
