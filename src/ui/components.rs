//! Shared presentational components (buttons, pills, cards, logo).

use std::sync::OnceLock;

use rune::{
    Color, El, ImageLimits, LineCap, Pixels, Shadow, Shape, SurfaceFit, Tx, canvas, col, el,
    raster_rgba_contain, row, text,
};

use crate::state::State;
use crate::theme::{SMALL, TINY, Theme};

use super::dashboard::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Subtle,
}

pub(super) fn button<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

pub(super) fn button_tx<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

pub(super) fn button_element(t: Theme, kind: ButtonKind, label: String, enabled: bool) -> El {
    let (bg, fg, border) = if !enabled {
        (t.control_track, t.text_secondary, None)
    } else {
        match kind {
            ButtonKind::Primary => (t.accent, t.on_accent, None),
            ButtonKind::Secondary => (t.card, t.text, Some(t.card_border_strong)),
            ButtonKind::Ghost => (Color::TRANSPARENT, t.text_secondary, None),
            ButtonKind::Danger => (t.danger.alpha(0.14), t.danger, Some(t.danger.alpha(0.32))),
            ButtonKind::Subtle => (t.control_track, t.text, None),
        }
    };
    let hover = match kind {
        ButtonKind::Primary => t.accent_hover,
        ButtonKind::Danger => t.danger.alpha(0.22),
        ButtonKind::Secondary => t.hover,
        _ => t.hover,
    };
    let press = match kind {
        ButtonKind::Primary => t.accent_press,
        _ => t.press,
    };
    let mut element = el()
        .px(14.0)
        .py(7.0)
        .min_h(34.0)
        .radius(9.0)
        .center()
        .focusable(enabled)
        .role("button")
        .label(label.clone())
        .disabled(!enabled)
        .fill(bg)
        .hover_fill(hover)
        .press_fill(press)
        .child(text(label).font(SMALL).color(fg));
    if let Some(border) = border {
        element = element.border(1.0, border).border_layout();
    }
    if let Some(shadow) = (enabled && kind == ButtonKind::Primary).then_some(t.accent.alpha(0.28)) {
        element = element.box_shadow(Shadow {
            x: 0.0,
            y: 2.0,
            blur: 14.0,
            spread: 0.0,
            color: shadow,
            inset: false,
        });
    }
    if enabled { element } else { element.opacity(0.55) }
}

pub(super) fn pill(_t: Theme, label: &str, color: Color) -> El {
    row()
        .px(10.0)
        .py(4.0)
        .radius(999.0)
        .gap(6.0)
        .center_y()
        .w_fit()
        .h_fit()
        .fill(color.alpha(0.14))
        .border(1.0, color.alpha(0.30))
        .border_layout()
        .child(el().size(6.0, 6.0).radius(3.0).fill(color))
        .child(text(label.to_string()).font(TINY).color(color))
}

pub(super) fn card(t: Theme) -> El {
    col()
        .w_full()
        .gap(14.0)
        .padding(18.0)
        .radius(14.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
}

pub(super) fn spinner(color: Color, size: f32, angle: f32) -> El {
    let shape = Shape::new()
        .view_box(20.0, 20.0)
        .stroke_svg("M10 2.2 A7.8 7.8 0 1 1 2.2 10", 2.4, LineCap::Round, color);
    canvas(shape).size(size, size).rotate(angle)
}

pub(super) fn callout(t: Theme, color: Color, message: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .padding(11.0)
        .radius(10.0)
        .items_start()
        .fill(color.alpha(0.12))
        .border(1.0, color.alpha(0.28))
        .border_layout()
        .child(el().size(7.0, 7.0).radius(3.5).fill(color).mt(5.0))
        .child(
            text(message.to_string())
                .font(SMALL)
                .color(t.text)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

pub(super) fn stat_tile(t: Theme, label: &str, value: &str, hint: &str, value_color: Color) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .gap(2.0)
        .padding(12.0)
        .radius(11.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
        .child(text(label.to_string()).font(TINY).color(t.text_secondary))
        .child(text(value.to_string()).font(CARD_CELL).color(value_color).truncate())
        .child(text(hint.to_string()).font(TINY).color(t.text_muted).truncate())
}

pub(super) fn theme_button(t: Theme, dark: bool) -> El {
    el()
        .key("theme-toggle")
        .px(10.0)
        .py(6.0)
        .radius(8.0)
        .center()
        .focusable(true)
        .role("button")
        .label("Переключить тему")
        .fill(t.control_track)
        .hover_fill(t.hover)
        .press_fill(t.press)
        .on_press(move |s: &mut State| s.theme_override = Some(!dark))
        .child(
            text(if dark { "Светлая" } else { "Тёмная" }.to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
}

pub(super) fn settings_button(t: Theme, open: bool) -> El {
    el()
        .key("settings-toggle")
        .px(10.0)
        .py(6.0)
        .radius(8.0)
        .center()
        .focusable(true)
        .role("button")
        .label(if open { "Назад" } else { "Настройки" })
        .fill(if open { t.accent.alpha(0.18) } else { t.control_track })
        .hover_fill(if open { t.accent.alpha(0.26) } else { t.hover })
        .press_fill(t.press)
        .on_press(|s: &mut State| s.show_settings = !s.show_settings)
        .child(
            text(if open { "← Назад" } else { "Настройки" }.to_string())
                .font(TINY)
                .color(if open { t.accent_text } else { t.text_secondary }),
        )
}

/// The app bundle icon (`assets/icon.png`), decoded once and shared by the header logo.
pub(super) fn app_icon_pixels() -> &'static Pixels {
    static ICON: OnceLock<Pixels> = OnceLock::new();
    ICON.get_or_init(|| {
        const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");
        // 256 px stays sharp for the 48 pt logo on HiDPI; the icon's own transparent margin
        // leaves the rounded tile at 42 pt, matching the old logo box.
        match raster_rgba_contain(ICON_PNG, 256, 256, ImageLimits::new()) {
            Ok((w, h, rgba)) => Pixels::from_rgba(w, h, rgba),
            Err(_) => Pixels::new(),
        }
    })
}

pub(super) fn logo() -> El {
    el()
        .size(48.0, 48.0)
        .ml(-3.0)
        .pixels_fit(app_icon_pixels(), SurfaceFit::Fit)
}

