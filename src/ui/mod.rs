//! The whole interface: sandbox dashboard, working directory picker, browser settings and logs.

mod components;
mod dashboard;
mod llm;
mod proxy;
mod settings;

use rune::{Color, Cx, El, col, el, row, text};

use crate::state::{Service, SettingsSection, State};
use crate::theme::{H1, SMALL, TINY, Theme};

use components::*;
use dashboard::*;
use llm::*;
use proxy::*;
use settings::*;

#[cfg(target_os = "macos")]
const TITLEBAR_BAND: f32 = 28.0;
#[cfg(not(target_os = "macos"))]
const TITLEBAR_BAND: f32 = 0.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.theme_override.unwrap_or_else(|| cx.system_dark());
    let t = Theme::current(dark);
    let content = if s.show_settings {
        settings_content(s, t)
    } else {
        main_content(s, t)
    };
    let mut root = col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(titlebar_band(t))
        .child(header(s, t, dark))
        .child(content);
    // Dropdowns and dialogs are drawn over the whole window, not inside the scrolling pane.
    if s.show_settings && s.settings_section == SettingsSection::Llm {
        if let Some(menu) = llm_type_menu(s, t) {
            root = root.child(menu);
        }
        if let Some(dialog) = llm_delete_dialog(s, t) {
            root = root.child(dialog);
        }
    }
    if s.show_settings
        && s.settings_section == SettingsSection::Proxy
        && let Some(dialog) = proxy_delete_dialog(s, t)
    {
        root = root.child(dialog);
    }
    root
}

fn titlebar_band(t: Theme) -> El {
    el().w_full().h(TITLEBAR_BAND).fill(t.bg).window_drag()
}

// ---------------------------------------------------------------------------
// Header

fn status_pill(s: &State, t: Theme) -> (&'static str, Color) {
    match &s.service {
        Service::Unknown => ("Проверка…", t.accent),
        Service::Stopped => ("Остановлен", t.text_secondary),
        Service::Starting => ("Запуск…", t.warn),
        Service::Restarting => ("Перезапуск…", t.warn),
        Service::Stopping => ("Остановка…", t.warn),
        Service::Running { web_ready } => {
            if !s.snapshot.all_running() {
                ("Частично", t.warn)
            } else if *web_ready {
                ("Работает", t.good)
            } else {
                ("Запуск…", t.warn)
            }
        }
        Service::Failed(_) | Service::Unavailable(_) => ("Ошибка", t.danger),
    }
}

fn header(s: &State, t: Theme, dark: bool) -> El {
    let (label, color) = status_pill(s, t);
    row()
        .w_full()
        .px(24.0)
        .pt(6.0)
        .pb(14.0)
        .gap(12.0)
        .center_y()
        .child(logo())
        .child(
            col()
                .gap(1.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(text("pi-dev-sandbox").font(H1).color(t.text))
                        .child(
                            text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .font(TINY)
                                .color(t.text_muted)
                                .px(6.0)
                                .py(2.0)
                                .radius(6.0)
                                .fill(t.control_track),
                        ),
                )
                .child(
                    text("Docker-песочница для Pi coding agent · Pi Web")
                        .font(SMALL)
                        .color(t.text_secondary)
                        .truncate(),
                ),
        )
        .child(pill(t, label, color))
        .child(settings_button(t, s.show_settings))
        .child(theme_button(t, dark))
}
