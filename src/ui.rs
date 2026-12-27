//! The whole interface: sandbox dashboard, working directory picker, browser settings and logs.

use std::sync::OnceLock;

use rune::{
    Align, Color, Cx, El, FileDialogOptions, HasPopup, ImageLimits, LineCap, Pixels, ScrollSpec,
    Shadow, Shape, Side, SurfaceFit, TextEdit, TextStyle, Tx, canvas, col, el, raster_rgba_contain,
    row, text, text_input,
};

use crate::config::Config;
use crate::models::{
    DeleteTarget, ModelForm, PROVIDER_TYPES, ProviderForm, RemoteModels, provider_type_label,
};
use crate::protocol::{SERVICES, ServiceState, clip_line};
use crate::state::{Service, SettingsSection, State};
use crate::theme::{H1, H2, HERO, MONO, MONO_SMALL, SMALL, TINY, Theme};

#[cfg(target_os = "macos")]
const TITLEBAR_BAND: f32 = 28.0;
#[cfg(not(target_os = "macos"))]
const TITLEBAR_BAND: f32 = 0.0;

#[cfg(target_os = "macos")]
const REVEAL_LABEL: &str = "Открыть в Finder";
#[cfg(not(target_os = "macos"))]
const REVEAL_LABEL: &str = "Открыть папку";

const CARD_CELL: TextStyle = TextStyle::new(17.0, 680.0).tracking(-0.1);

const SERVICE_HINTS: [&str; 3] = [
    "CLI-агент · образ pi-sandbox",
    "веб-интерфейс · порт 30141",
    "nginx-прокси · LLM :8003, :8008",
];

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
    root
}

fn titlebar_band(t: Theme) -> El {
    el().w_full().h(TITLEBAR_BAND).fill(t.bg).window_drag()
}

// ---------------------------------------------------------------------------
// Shared components

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Subtle,
}

fn button<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

fn button_tx<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

fn button_element(t: Theme, kind: ButtonKind, label: String, enabled: bool) -> El {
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

fn pill(_t: Theme, label: &str, color: Color) -> El {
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

fn card(t: Theme) -> El {
    col()
        .w_full()
        .gap(14.0)
        .padding(18.0)
        .radius(14.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
}

fn spinner(color: Color, size: f32, angle: f32) -> El {
    let shape = Shape::new()
        .view_box(20.0, 20.0)
        .stroke_svg("M10 2.2 A7.8 7.8 0 1 1 2.2 10", 2.4, LineCap::Round, color);
    canvas(shape).size(size, size).rotate(angle)
}

fn callout(t: Theme, color: Color, message: &str) -> El {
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

fn stat_tile(t: Theme, label: &str, value: &str, hint: &str, value_color: Color) -> El {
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

fn theme_button(t: Theme, dark: bool) -> El {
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

fn settings_button(t: Theme, open: bool) -> El {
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
fn app_icon_pixels() -> &'static Pixels {
    static ICON: OnceLock<Pixels> = OnceLock::new();
    ICON.get_or_init(|| {
        const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
        // 256 px stays sharp for the 48 pt logo on HiDPI; the icon's own transparent margin
        // leaves the rounded tile at 42 pt, matching the old logo box.
        match raster_rgba_contain(ICON_PNG, 256, 256, ImageLimits::new()) {
            Ok((w, h, rgba)) => Pixels::from_rgba(w, h, rgba),
            Err(_) => Pixels::new(),
        }
    })
}

fn logo() -> El {
    el()
        .size(48.0, 48.0)
        .ml(-3.0)
        .pixels_fit(app_icon_pixels(), SurfaceFit::Fit)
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

// ---------------------------------------------------------------------------
// Main dashboard

fn restart_required_message(s: &State) -> Option<&'static str> {
    if !s.restart_required() {
        return None;
    }
    Some(if s.llm_config_changed && s.pending_workdir_change() {
        "Изменены настройки LLM и рабочий каталог. Перезапустите сервис кнопкой «Перезапустить», чтобы применить изменения."
    } else if s.llm_config_changed {
        "Настройки LLM изменены. Перезапустите сервис кнопкой «Перезапустить», чтобы применить изменения."
    } else {
        "Рабочий каталог изменён. Перезапустите сервис кнопкой «Перезапустить», чтобы применить изменения."
    })
}

fn main_content(s: &State, t: Theme) -> El {
    let mut content = col()
        .key("content")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .px(24.0)
        .pb(22.0)
        .gap(14.0)
        .child(hero(s, t));
    if let Some(message) = restart_required_message(s) {
        content = content.child(callout(t, t.danger, message).key("restart-required"));
    }
    content = content
        .child(workdir_card(s, t))
        .child(
            row()
                .w_full()
                .gap(14.0)
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(browser_card(s, t)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(about_card(s, t)),
                ),
        )
        .child(logs_card(s, t));
    if let Some(toast) = toast_el(s, t) {
        content = content.child(toast);
    }
    content.child(footer(s, t))
}

struct HeroCopy {
    badge: &'static str,
    tint: Color,
    title: String,
    subtitle: String,
}

fn hero_copy(s: &State, t: Theme) -> HeroCopy {
    let workdir = s.effective_workdir();
    let workdir_name = workdir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| workdir.display().to_string());
    match &s.service {
        Service::Unknown => HeroCopy {
            badge: "Проверка",
            tint: t.accent,
            title: "Проверяем окружение…".into(),
            subtitle: "Ищем Docker и контейнеры песочницы.".into(),
        },
        Service::Stopped => HeroCopy {
            badge: "Остановлен",
            tint: t.text_secondary,
            title: "Песочница остановлена".into(),
            subtitle: "Нажмите «Запустить» — Docker Compose соберёт образ pi-sandbox (при необходимости) и поднимет контейнеры pi, pi-web и proxy.".into(),
        },
        Service::Starting => HeroCopy {
            badge: "Запуск",
            tint: t.warn,
            title: "Запускаем песочницу…".into(),
            subtitle: "Собираем образ и запускаем контейнеры pi, pi-web и proxy. Первый запуск может занять несколько минут.".into(),
        },
        Service::Restarting => HeroCopy {
            badge: "Перезапуск",
            tint: t.warn,
            title: "Перезапускаем контейнеры…".into(),
            subtitle: "Пересоздаём контейнеры с текущим рабочим каталогом и настройками.".into(),
        },
        Service::Stopping => HeroCopy {
            badge: "Остановка",
            tint: t.warn,
            title: "Останавливаем песочницу…".into(),
            subtitle: "Останавливаем и удаляем контейнеры. Файлы проекта и состояние Pi сохраняются.".into(),
        },
        Service::Running { web_ready } => {
            if !s.snapshot.all_running() {
                HeroCopy {
                    badge: "Частично",
                    tint: t.warn,
                    title: "Песочница работает не полностью".into(),
                    subtitle: "Часть контейнеров не запущена — нажмите «Перезапустить» или загляните в журнал.".into(),
                }
            } else if *web_ready {
                HeroCopy {
                    badge: "Работает",
                    tint: t.good,
                    title: "Песочница работает".into(),
                    subtitle: format!("Pi Web доступен на 127.0.0.1:30141. Агент работает в каталоге {workdir_name}."),
                }
            } else {
                HeroCopy {
                    badge: "Запуск",
                    tint: t.warn,
                    title: "Песочница запущена".into(),
                    subtitle: "Ждём, пока Pi Web начнёт отвечать на 127.0.0.1:30141…".into(),
                }
            }
        }
        Service::Failed(_) | Service::Unavailable(_) => HeroCopy {
            badge: "Ошибка",
            tint: t.danger,
            title: "Песочница недоступна".into(),
            subtitle: "Проверьте сообщение об ошибке и попробуйте запустить песочницу снова.".into(),
        },
    }
}

fn hero(s: &State, t: Theme) -> El {
    let copy = hero_copy(s, t);
    let mut body = col()
        .w_full()
        .gap(14.0)
        .child(
            row()
                .key("hero-top")
                .w_full()
                .gap(18.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(7.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(pill(t, copy.badge, copy.tint))
                        .child(text(copy.title).font(HERO).color(t.text))
                        .child(
                            text(copy.subtitle)
                                .font(SMALL)
                                .color(t.text_secondary)
                                .wrap(),
                        ),
                )
                .child(hero_actions(s, t)),
        );

    if let Some(message) = s.service.error() {
        body = body.child(callout(t, t.danger, message).key("hero-error"));
    } else if s.service.is_busy() {
        let fallback = match s.service {
            Service::Starting => "Собираем образ и запускаем контейнеры…",
            Service::Restarting => "Пересоздаём контейнеры…",
            _ => "Останавливаем контейнеры…",
        };
        let detail = s
            .logs
            .last()
            .map(|line| clip_line(line, 110))
            .filter(|line| !line.is_empty())
            .unwrap_or_else(|| fallback.to_string());
        body = body.child(
            row()
                .key("hero-loading")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(spinner(if copy.tint == t.warn { t.warn } else { t.accent }, 18.0, s.spinner))
                .child(
                    text(detail)
                        .font(SMALL)
                        .color(t.text_secondary)
                        .truncate()
                        .shrink(),
                ),
        );
    } else if let Service::Running { web_ready } = s.service {
        if !s.snapshot.all_running() && !s.snapshot.error.is_some() {
            body = body.child(
                callout(
                    t,
                    t.warn,
                    &format!(
                        "Не запущены сервисы: {}. Нажмите «Перезапустить», чтобы поднять их снова.",
                        s.snapshot.stopped_names().join(", ")
                    ),
                )
                .key("hero-error"),
            );
        } else if !web_ready {
            body = body.child(
                row()
                    .key("hero-loading")
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(spinner(t.warn, 18.0, s.spinner))
                    .child(
                        text("Pi Web запускается — ждём ответа на 127.0.0.1:30141…".to_string())
                            .font(SMALL)
                            .color(t.text_secondary)
                            .truncate()
                            .shrink(),
                    ),
            );
        }
    }

    let running = matches!(s.service, Service::Running { .. });
    let mut tiles = row().key("hero-tiles").w_full().gap(10.0);
    for (index, name) in SERVICES.iter().enumerate() {
        let service = &s.snapshot.services[index];
        let (value, color) = if s.snapshot.error.is_some() {
            ("—".to_string(), t.text_secondary)
        } else {
            let label = if service.name == *name {
                service.status_label()
            } else {
                "нет контейнера".to_string()
            };
            (label, service_tone(service, t))
        };
        tiles = tiles.child(
            stat_tile(t, name, &value, SERVICE_HINTS[index], color)
                .key(format!("service-tile-{name}")),
        );
    }

    body = body
        .child(el().key("hero-separator").w_full().h(1.0).fill(t.separator))
        .child(endpoint_row(s, t, running).key("hero-endpoint"))
        .child(tiles);

    col()
        .key("hero")
        .w_full()
        .padding(20.0)
        .radius(16.0)
        .fill(copy.tint.alpha(if t.dark { 0.09 } else { 0.06 }))
        .border(1.0, copy.tint.alpha(0.28))
        .border_layout()
        .child(body)
}

fn service_tone(svc: &ServiceState, t: Theme) -> Color {
    if svc.is_running() {
        if svc.health.eq_ignore_ascii_case("starting") {
            t.warn
        } else {
            t.good
        }
    } else {
        let state = svc.state.to_ascii_lowercase();
        match state.as_str() {
            "" | "exited" | "created" | "paused" => t.text_secondary,
            "restarting" => t.warn,
            _ => t.danger,
        }
    }
}

fn hero_actions(s: &State, t: Theme) -> El {
    let workdir_ok = !s.workdir_invalid;
    match &s.service {
        Service::Unknown => button_element(t, ButtonKind::Primary, "Подождите…".into(), false),
        Service::Stopped => button_tx(t, ButtonKind::Primary, "Запустить", workdir_ok, |s: &mut State, tx: &mut Tx| {
            s.request_start(tx)
        })
        .key("start-button"),
        Service::Running { .. } => row()
            .gap(8.0)
            .center_y()
            .child(
                button_tx(t, ButtonKind::Secondary, "Перезапустить", workdir_ok, |s: &mut State, tx: &mut Tx| {
                    s.request_restart(tx)
                })
                .key("restart-button"),
            )
            .child(
                button_tx(t, ButtonKind::Danger, "Остановить", true, |s: &mut State, tx: &mut Tx| {
                    s.request_stop(tx)
                })
                .key("stop-button"),
            ),
        Service::Starting => row()
            .gap(8.0)
            .center_y()
            .child(button_element(t, ButtonKind::Primary, "Запуск…".into(), false))
            .child(
                button_tx(t, ButtonKind::Secondary, "Отменить", true, |s: &mut State, tx: &mut Tx| {
                    s.request_stop(tx)
                })
                .key("cancel-button"),
            ),
        Service::Restarting => row()
            .gap(8.0)
            .center_y()
            .child(button_element(t, ButtonKind::Primary, "Перезапуск…".into(), false))
            .child(
                button_tx(t, ButtonKind::Secondary, "Отменить", true, |s: &mut State, tx: &mut Tx| {
                    s.request_stop(tx)
                })
                .key("cancel-button"),
            ),
        Service::Stopping => button_element(t, ButtonKind::Primary, "Остановка…".into(), false),
        Service::Failed(_) | Service::Unavailable(_) => {
            let docker_found = !s.snapshot.checked || s.snapshot.docker_found;
            let mut actions = row().gap(8.0).center_y();
            if s.snapshot.docker_daemon_down && s.snapshot.docker_app {
                actions = actions.child(
                    button_tx(
                        t,
                        ButtonKind::Secondary,
                        "Запустить Docker",
                        true,
                        |s: &mut State, tx: &mut Tx| s.open_docker_desktop(tx),
                    )
                    .key("start-docker-button"),
                );
            }
            actions = actions.child(
                button_tx(
                    t,
                    ButtonKind::Primary,
                    "Запустить снова",
                    docker_found && workdir_ok,
                    |s: &mut State, tx: &mut Tx| s.request_start(tx),
                )
                .key("start-button"),
            );
            actions
        }
    }
}

fn endpoint_row(s: &State, t: Theme, running: bool) -> El {
    let url = Config::web_url();
    let web_ready = matches!(s.service, Service::Running { web_ready: true });
    let browser = s.selected_browser_name();
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            col()
                .gap(3.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    row()
                        .gap(4.0)
                        .w_full()
                        .child(text("Pi Web".to_string()).font(TINY).color(t.text_secondary))
                        .child(
                            text(format!("· откроется в: {browser}"))
                                .font(TINY)
                                .color(t.text_muted)
                                .truncate()
                                .shrink()
                                .grow(1.0),
                        ),
                )
                .child(
                    text(url.clone())
                        .key("web-url")
                        .font(MONO)
                        .color(if running { t.text } else { t.text_secondary })
                        .truncate_middle(),
                ),
        )
        .child(
            button_tx(t, ButtonKind::Subtle, "Копировать", true, move |s: &mut State, tx: &mut Tx| {
                tx.copy(url.clone());
                let now = tx.clock();
                s.show_toast("Адрес скопирован", now, tx);
            })
            .key("copy-button"),
        )
        .child(
            button_tx(
                t,
                ButtonKind::Primary,
                "Открыть Pi Web",
                web_ready,
                |s: &mut State, tx: &mut Tx| s.open_pi_web(tx),
            )
            .key("open-browser-button"),
        )
}

// ---------------------------------------------------------------------------
// Working directory

fn workdir_card(s: &State, t: Theme) -> El {
    let workdir = s.effective_workdir();
    let head = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .items_start()
        .child(
            col()
                .gap(3.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(text("Рабочий каталог".to_string()).font(H2).color(t.text))
                .child(
                    text(
                        "Монтируется в /workspace контейнеров pi и pi-web — файлы, созданные агентом, сразу видны на компьютере."
                            .to_string(),
                    )
                    .font(TINY)
                    .color(t.text_muted)
                    .wrap(),
                ),
        )
        .child(
            button_tx(t, ButtonKind::Subtle, REVEAL_LABEL, workdir.is_dir(), |s: &mut State, tx: &mut Tx| {
                s.reveal_workdir(tx)
            })
            .key("reveal-workdir-button"),
        );

    let input = text_input(&s.workdir_edit, MONO)
        .key("workdir-input")
        .single_line()
        .label("Рабочий каталог")
        .grow(1.0)
        .min_w(0.0)
        .h(34.0)
        .px(10.0)
        .py(8.0)
        .radius(8.0)
        .fill(t.bg)
        .border(
            1.0,
            if s.workdir_invalid {
                t.danger
            } else {
                t.card_border_strong
            },
        )
        .border_layout()
        .color(t.text)
        .caret_color(t.accent)
        .on_edit(|s: &mut State| &mut s.workdir_edit)
        .on_input_change(|s: &mut State, _tx| s.commit_workdir());

    let pick = button_tx(t, ButtonKind::Secondary, "Выбрать папку…", true, |s: &mut State, tx: &mut Tx| {
        let current = s.effective_workdir();
        let directory = current.is_dir().then_some(current);
        tx.open_folder(
            FileDialogOptions {
                title: "Выберите рабочий каталог".into(),
                directory,
                confirm_label: Some("Выбрать".into()),
                ..Default::default()
            },
            |s: &mut State, result, tx| match result {
                Ok(Some(path)) => s.set_workdir(path, tx),
                Ok(None) => {}
                Err(err) => {
                    let now = tx.clock();
                    s.show_toast(
                        format!("Не удалось открыть диалог: {}", clip_line(&err.to_string(), 80)),
                        now,
                        tx,
                    );
                }
            },
        );
    })
    .key("pick-workdir-button");

    let (hint, hint_color) = if s.workdir_invalid {
        (
            "Каталог не найден — исправьте путь или выберите папку кнопкой.".to_string(),
            t.danger,
        )
    } else if s.pending_workdir_change() {
        (
            "Сохранено — нажмите «Перезапустить», чтобы применить к контейнерам.".to_string(),
            t.warn,
        )
    } else if s.service.is_running() {
        ("Используется контейнерами · смонтирован в /workspace.".to_string(), t.text_muted)
    } else {
        ("Будет смонтирован в /workspace при запуске.".to_string(), t.text_muted)
    };

    card(t)
        .key("workdir-card")
        .child(head)
        .child(row().w_full().gap(8.0).center_y().child(input).child(pick))
        .child(text(hint).key("workdir-hint").font(TINY).color(hint_color).wrap())
}

// ---------------------------------------------------------------------------
// Browser summary and about cards

fn info_row(t: Theme, label: &str, value: &str, mono: bool) -> El {
    let content = text(value.to_string())
        .font(if mono { MONO_SMALL } else { SMALL })
        .color(if mono { t.text_secondary } else { t.text });
    col()
        .w_full()
        .gap(2.0)
        .child(text(label.to_string()).font(TINY).color(t.text_muted))
        .child(if mono {
            content.truncate_middle()
        } else {
            content.wrap()
        })
}

fn browser_card(s: &State, t: Theme) -> El {
    let name = s.selected_browser_name();
    let detail = match s.selected_browser() {
        Some(browser) => browser.path.display().to_string(),
        None if !s.browsers_loaded => "Ищем установленные браузеры…".to_string(),
        None if s.config.browser.is_some() => {
            "Выбранный браузер не найден — откроем в системном по умолчанию.".to_string()
        }
        None => "Браузер по умолчанию, как в системе.".to_string(),
    };
    let mut body = col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Браузер для Pi Web".to_string()).font(H2).color(t.text))
                .child(
                    button(t, ButtonKind::Ghost, "Изменить", true, |s: &mut State| {
                        s.show_settings = true;
                        s.settings_section = SettingsSection::Browser;
                    })
                    .key("open-settings-button"),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(4.0)
                .padding(12.0)
                .radius(11.0)
                .fill(t.control_track)
                .border(1.0, t.card_border)
                .border_layout()
                .child(text(name).key("selected-browser").font(CARD_CELL).color(t.text).truncate())
                .child(text(detail).font(TINY).color(t.text_muted).truncate_middle()),
        )
        .child(
            text(
                "Кнопка «Открыть Pi Web» запускает выбранный браузер. Список — установленные в системе браузеры; выбор запоминается."
                    .to_string(),
            )
            .font(TINY)
            .color(t.text_muted)
            .wrap(),
        );
    if s.browser_missing() {
        body = body.child(callout(
            t,
            t.warn,
            "Выбранный ранее браузер не найден. Выберите другой в настройках — пока откроем в системном.",
        ));
    }
    col().key("browser-card").w_full().child(card(t).child(body))
}

fn about_card(s: &State, t: Theme) -> El {
    let core = format!(
        "{} · Dockerfile.pi, docker-compose.yaml, nginx-proxy.conf, pi-agent",
        s.paths.core_dir().display()
    );
    let agent = format!("{} → /root/.pi/agent", s.paths.pi_agent_dir().display());
    col().key("about-card").w_full().child(
        card(t)
            .child(text("О песочнице".to_string()).font(H2).color(t.text))
            .child(info_row(
                t,
                "Ядро (скопировано из pi.dev)",
                &core,
                true,
            ))
            .child(el().w_full().h(1.0).fill(t.separator))
            .child(info_row(
                t,
                "Сервисы",
                "pi — CLI-агент · pi-web — веб-UI :30141 · proxy — nginx",
                false,
            ))
            .child(info_row(
                t,
                "Локальная LLM",
                "proxy:8003 и proxy:8008 → host.docker.internal (nginx-proxy.conf)",
                false,
            ))
            .child(info_row(
                t,
                "Сеть",
                "isolated_network без выхода в интернет; proxy — единственный мост к LLM",
                false,
            ))
            .child(info_row(t, "Состояние Pi и Pi Web", &agent, true)),
    )
}

// ---------------------------------------------------------------------------
// Logs

fn logs_card(s: &State, t: Theme) -> El {
    let preview = s
        .logs
        .last()
        .map(|line| clip_line(line, 120))
        .unwrap_or_else(|| "Пока пусто".into());
    let head = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(text("Журнал".to_string()).font(H2).color(t.text))
                .child(
                    text(if s.logs_open {
                        "Вывод docker compose и служебные сообщения".to_string()
                    } else {
                        preview
                    })
                    .font(TINY)
                    .color(t.text_muted)
                    .truncate_middle(),
                ),
        )
        .child(
            button(
                t,
                ButtonKind::Ghost,
                if s.logs_open { "Скрыть" } else { "Показать" },
                true,
                |s: &mut State| s.logs_open = !s.logs_open,
            )
            .key("logs-toggle"),
        );

    let mut panel = col()
        .key("log-view")
        .w_full()
        .h(190.0)
        .padding(12.0)
        .gap(2.0)
        .radius(10.0)
        .fill(t.bg_deep)
        .border(1.0, t.card_border)
        .border_layout()
        .scroll(ScrollSpec::stick_bottom());
    if s.logs.is_empty() {
        panel = panel.child(
            text("Журнал появится после первого запуска или проверки статуса.".to_string())
                .font(MONO_SMALL)
                .color(t.text_muted),
        );
    } else {
        for line in s.logs.iter().rev().take(220).rev() {
            panel = panel.child(
                text(line.clone())
                    .font(MONO_SMALL)
                    .color(log_color(line, t))
                    .wrap(),
            );
        }
    }

    let mut c = card(t).child(head);
    if s.logs_open {
        c = c.child(panel);
    }
    col().key("logs-card").w_full().child(c)
}

fn log_color(line: &str, t: Theme) -> Color {
    let lower = line.to_ascii_lowercase();
    if lower.contains("ошибка")
        || lower.contains("error")
        || lower.contains("failed")
        || lower.contains("cannot")
        || lower.contains("traceback")
    {
        t.danger
    } else if lower.contains("список") || lower.contains("запущена") || lower.contains("перезапущены")
    {
        t.good
    } else if lower.contains("warn") || lower.contains("отменяем") {
        t.warn
    } else {
        t.text_secondary
    }
}

fn toast_el(s: &State, t: Theme) -> Option<El> {
    let message = s.toast.as_ref()?;
    Some(
        row()
            .w_full()
            .justify_center()
            .child(
                row()
                    .key("toast")
                    .px(14.0)
                    .py(8.0)
                    .radius(999.0)
                    .gap(8.0)
                    .center_y()
                    .w_fit()
                    .fill(t.good.alpha(0.16))
                    .border(1.0, t.good.alpha(0.35))
                    .border_layout()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(t.good))
                    .child(text(message.clone()).font(SMALL).color(t.text)),
            ),
    )
}

fn footer(s: &State, t: Theme) -> El {
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text("Данные приложения:".to_string())
                .font(TINY)
                .color(t.text_muted),
        )
        .child(
            text(s.paths.root.display().to_string())
                .font(MONO_SMALL)
                .color(t.text_muted)
                .truncate_middle()
                .shrink()
                .grow(1.0),
        )
        .child(
            text(format!("v{}", env!("CARGO_PKG_VERSION")))
                .font(TINY)
                .color(t.text_muted),
        )
}

// ---------------------------------------------------------------------------
// Settings

fn settings_content(s: &State, t: Theme) -> El {
    let mut pane = col()
        .key("settings-pane")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .pr(4.0)
        .pb(4.0)
        .gap(14.0)
        .child(settings_hero(s, t));
    match s.settings_section {
        SettingsSection::Browser => pane = pane.child(browsers_card(s, t)),
        SettingsSection::Llm => {
            pane = pane.child(llm_providers_card(s, t));
            if let Some(detail) = llm_detail_card(s, t) {
                pane = pane.child(detail);
            }
        }
        SettingsSection::Data => pane = pane.child(data_card(s, t)),
    }
    if let Some(toast) = toast_el(s, t) {
        pane = pane.child(toast);
    }
    row()
        .key("settings-content")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(18.0)
        .px(24.0)
        .pb(22.0)
        .child(settings_nav(s, t))
        .child(pane.child(footer(s, t)))
}

fn settings_section_copy(section: SettingsSection) -> (&'static str, &'static str) {
    match section {
        SettingsSection::Browser => (
            "Браузер для Pi Web",
            "Выберите браузер из установленных в системе. Кнопка «Открыть Pi Web» будет запускать его; выбор запоминается в config.txt.",
        ),
        SettingsSection::Llm => (
            "LLM-провайдеры",
            "Провайдеры и модели из pi-agent/models.json. Добавляйте и редактируйте серверы, выбирайте тип API и получайте список моделей по /models.",
        ),
        SettingsSection::Data => (
            "Данные и ядро",
            "Где приложение хранит данные, ядро песочницы и состояние Pi. Файлы создаются автоматически при запуске.",
        ),
    }
}

fn settings_hero(s: &State, t: Theme) -> El {
    let (title, subtitle) = settings_section_copy(s.settings_section);
    col()
        .key("settings-hero")
        .w_full()
        .padding(20.0)
        .radius(16.0)
        .fill(t.accent.alpha(if t.dark { 0.09 } else { 0.06 }))
        .border(1.0, t.accent.alpha(0.28))
        .border_layout()
        .child(
            row()
                .w_full()
                .gap(18.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(7.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(pill(t, "Настройки", t.accent))
                        .child(text(title.to_string()).font(HERO).color(t.text))
                        .child(
                            text(subtitle.to_string())
                                .font(SMALL)
                                .color(t.text_secondary)
                                .wrap(),
                        ),
                )
                .child(
                    button(t, ButtonKind::Secondary, "← Назад", true, |s: &mut State| {
                        s.show_settings = false
                    })
                    .key("settings-back-button"),
                ),
        )
}

fn settings_nav(s: &State, t: Theme) -> El {
    let items = [
        (SettingsSection::Browser, "Браузер", "Браузер для Pi Web"),
        (SettingsSection::Llm, "LLM", "Провайдеры и модели"),
        (SettingsSection::Data, "Данные и ядро", "Каталоги и файлы"),
    ];
    let mut list = col().w_full().gap(6.0);
    for (section, title, hint) in items {
        list = list.child(settings_nav_item(
            t,
            section,
            title,
            hint,
            s.settings_section == section,
        ));
    }
    col()
        .key("settings-nav")
        .w(232.0)
        .h_full()
        .min_h(0.0)
        .shrink()
        .padding(14.0)
        .gap(10.0)
        .radius(14.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
        .child(text("Разделы".to_string()).font(TINY).color(t.text_muted))
        .child(list)
}

fn settings_nav_item(
    t: Theme,
    section: SettingsSection,
    title: &str,
    hint: &str,
    selected: bool,
) -> El {
    let key = match section {
        SettingsSection::Browser => "settings-nav-browser",
        SettingsSection::Llm => "settings-nav-llm",
        SettingsSection::Data => "settings-nav-data",
    };
    let mark = if selected {
        el().size(18.0, 18.0)
            .radius(9.0)
            .center()
            .fill(t.accent)
            .child(
                text("✓".to_string())
                    .font(TextStyle::new(11.0, 700.0))
                    .color(t.on_accent),
            )
    } else {
        el().size(18.0, 18.0)
            .radius(9.0)
            .border(1.5, t.card_border_strong)
            .border_layout()
            .fill(Color::TRANSPARENT)
    };
    row()
        .key(key)
        .w_full()
        .gap(11.0)
        .padding(11.0)
        .radius(10.0)
        .center_y()
        .focusable(true)
        .role("button")
        .label(title.to_string())
        .fill(if selected {
            t.accent.alpha(if t.dark { 0.14 } else { 0.10 })
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if selected { t.accent.alpha(0.22) } else { t.hover })
        .press_fill(t.press)
        .border(
            1.0,
            if selected {
                t.accent.alpha(0.55)
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .on_press(move |s: &mut State| s.settings_section = section)
        .child(mark)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .gap(2.0)
                .child(
                    text(title.to_string())
                        .font(SMALL)
                        .color(if selected { t.accent_text } else { t.text })
                        .truncate(),
                )
                .child(text(hint.to_string()).font(TINY).color(t.text_muted).truncate()),
        )
}

fn browsers_card(s: &State, t: Theme) -> El {
    let head = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(text("Установленные браузеры".to_string()).font(H2).color(t.text))
        .child(
            button_tx(
                t,
                ButtonKind::Secondary,
                "Обновить список",
                !s.browsers_scanning,
                |s: &mut State, tx: &mut Tx| s.refresh_browsers(tx),
            )
            .key("refresh-browsers-button"),
        );

    let mut list = col()
        .w_full()
        .gap(8.0)
        .child(browser_option(
            t,
            0,
            "Системный браузер",
            "Как в системе по умолчанию — без выбора конкретного приложения",
            s.config.browser.is_none(),
            |s: &mut State, tx: &mut Tx| s.select_browser(None, tx),
        ));
    for (index, browser) in s.browsers.iter().enumerate() {
        let selected = s.config.browser.as_deref() == Some(browser.id.as_str());
        let id = Some(browser.id.clone());
        list = list.child(browser_option(
            t,
            index + 1,
            &browser.name,
            &browser.path.display().to_string(),
            selected,
            move |s: &mut State, tx: &mut Tx| s.select_browser(id.clone(), tx),
        ));
    }
    if s.browsers_scanning {
        list = list.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .padding(4.0)
                .child(spinner(t.accent, 16.0, s.spinner))
                .child(
                    text("Ищем установленные браузеры…".to_string())
                        .font(TINY)
                        .color(t.text_secondary),
                ),
        );
    } else if !s.browsers_loaded {
        list = list.child(
            text("Поиск браузеров…".to_string())
                .font(TINY)
                .color(t.text_muted),
        );
    } else if s.browsers.is_empty() {
        list = list.child(
            text(
                "Установленные браузеры не найдены — Pi Web откроется в системном браузере по умолчанию."
                    .to_string(),
            )
            .font(TINY)
            .color(t.text_muted)
            .wrap(),
        );
    }

    let foot = row()
        .w_full()
        .gap(10.0)
        .justify_between()
        .center_y()
        .child(
            text(format!("Установлено браузеров: {}", s.browsers.len()))
                .font(TINY)
                .color(t.text_muted),
        )
        .child(
            text("Выбор сохраняется в config.txt".to_string())
                .font(TINY)
                .color(t.text_muted),
        );

    card(t)
        .key("browsers-card")
        .child(head)
        .child(list)
        .child(el().w_full().h(1.0).fill(t.separator))
        .child(foot)
}

fn browser_option(
    t: Theme,
    index: usize,
    name: &str,
    detail: &str,
    selected: bool,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let mark = if selected {
        el().size(18.0, 18.0)
            .radius(9.0)
            .center()
            .fill(t.accent)
            .child(
                text("✓".to_string())
                    .font(TextStyle::new(11.0, 700.0))
                    .color(t.on_accent),
            )
    } else {
        el().size(18.0, 18.0)
            .radius(9.0)
            .border(1.5, t.card_border_strong)
            .border_layout()
            .fill(Color::TRANSPARENT)
    };
    row()
        .key(format!("browser-option-{index}"))
        .w_full()
        .gap(12.0)
        .padding(11.0)
        .radius(10.0)
        .center_y()
        .focusable(true)
        .role("radio")
        .label(name.to_string())
        .checked(selected)
        .fill(if selected {
            t.accent.alpha(if t.dark { 0.14 } else { 0.10 })
        } else {
            t.control_track
        })
        .hover_fill(if selected { t.accent.alpha(0.22) } else { t.hover })
        .press_fill(t.press)
        .border(
            1.0,
            if selected {
                t.accent.alpha(0.55)
            } else {
                t.card_border
            },
        )
        .border_layout()
        .on_press(on_press)
        .child(mark)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .gap(2.0)
                .child(text(name.to_string()).font(SMALL).color(t.text).truncate())
                .child(
                    text(detail.to_string())
                        .font(MONO_SMALL)
                        .color(t.text_muted)
                        .truncate_middle(),
                ),
        )
}

fn data_card(s: &State, t: Theme) -> El {
    let core = format!(
        "{} (Dockerfile.pi, docker-compose.yaml, nginx-proxy.conf, pi-agent/)",
        s.paths.core_dir().display()
    );
    card(t)
        .key("data-card")
        .child(info_row(t, "Каталог данных", &s.paths.root.display().to_string(), true))
        .child(info_row(t, "Ядро песочницы (копия из pi.dev)", &core, true))
        .child(info_row(
            t,
            "Состояние Pi и Pi Web",
            &s.paths.pi_agent_dir().display().to_string(),
            true,
        ))
        .child(info_row(
            t,
            "Каталог по умолчанию",
            &s.paths.default_workspace().display().to_string(),
            true,
        ))
        .child(info_row(
            t,
            "Compose-файл запуска (генерируется автоматически)",
            &s.paths.compose_file().display().to_string(),
            true,
        ))
}

// ---------------------------------------------------------------------------
// LLM providers and models (settings section)

fn llm_field(
    t: Theme,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    editable: bool,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    let input = text_input(edit, MONO)
        .single_line()
        .label(label.to_string())
        .h(34.0)
        .px(10.0)
        .py(8.0)
        .radius(8.0)
        .border(
            1.0,
            if editable {
                t.card_border_strong
            } else {
                t.card_border
            },
        )
        .border_layout()
        .fill(if editable { t.bg } else { t.control_track })
        .color(t.text);
    let input = if editable {
        input
            .placeholder(placeholder.to_string(), t.text_secondary.alpha(0.55))
            .caret_color(t.accent)
            .on_edit(access)
    } else {
        input.read_only(true)
    };
    col()
        .w_full()
        .gap(5.0)
        .child(
            text(label.to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
        .child(input)
}

fn llm_table_cell(
    t: Theme,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    editable: bool,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    let input = text_input(edit, MONO_SMALL)
        .single_line()
        .label(label.to_string())
        .h(32.0)
        .px(8.0)
        .py(8.0)
        .radius(7.0)
        .border(1.0, t.card_border)
        .border_layout()
        .fill(if editable { t.bg } else { t.control_track })
        .color(t.text);
    if editable {
        input
            .placeholder(placeholder.to_string(), t.text_secondary.alpha(0.55))
            .caret_color(t.accent)
            .on_edit(access)
    } else {
        input.read_only(true)
    }
}

fn llm_table_head(t: Theme, label: &str) -> El {
    text(label.to_string())
        .font(TINY)
        .color(t.text_secondary)
        .px(2.0)
}

fn llm_providers_card(s: &State, t: Theme) -> El {
    let count = s.llm.providers.len();
    let mut body = col().w_full().gap(8.0);
    if let Some(error) = &s.llm.load_error {
        body = body.child(
            callout(
                t,
                t.danger,
                &format!("Не удалось прочитать pi-agent/models.json: {error}"),
            )
            .key("llm-load-error"),
        );
    } else if s.llm.providers.is_empty() {
        body = body.child(
            text(
                "Провайдеры не настроены. Добавьте сервер — например, локальную LLM на http://proxy:8003/v1."
                    .to_string(),
            )
            .key("llm-providers-empty")
            .font(TINY)
            .color(t.text_muted)
            .wrap(),
        );
    } else {
        for (index, provider) in s.llm.providers.iter().enumerate() {
            body = body.child(llm_provider_row(
                t,
                index,
                provider,
                index == s.llm.selected,
            ));
        }
    }
    let head = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(text("Провайдеры".to_string()).font(H2).color(t.text))
                .child(
                    text(format!(
                        "Настроено: {count} · сохраняется в pi-agent/models.json"
                    ))
                    .font(TINY)
                    .color(t.text_muted)
                    .truncate(),
                ),
        )
        .child(
            button(
                t,
                ButtonKind::Primary,
                "Добавить провайдера",
                s.llm.load_error.is_none(),
                |s: &mut State| s.add_llm_provider(),
            )
            .key("add-llm-provider-button"),
        );
    card(t).key("llm-providers-card").child(head).child(body)
}

fn llm_provider_row(t: Theme, index: usize, provider: &ProviderForm, selected: bool) -> El {
    let title = provider.label();
    let subtitle = if provider.base_url.text.trim().is_empty() {
        "адрес не задан".to_string()
    } else {
        provider.base_url.text.trim().to_string()
    };
    let type_label = provider_type_label(&provider.api);
    let mut right = row()
        .gap(6.0)
        .center_y()
        .child(pill(
            t,
            &format!("моделей: {}", provider.models.len()),
            if selected { t.accent_text } else { t.text_secondary },
        ));
    if provider.original_key.is_none() {
        right = right.child(pill(t, "не сохранён", t.warn));
    }
    row()
        .key(format!("llm-provider-{index}"))
        .w_full()
        .gap(11.0)
        .padding(11.0)
        .radius(10.0)
        .center_y()
        .focusable(true)
        .role("button")
        .label(title.clone())
        .fill(if selected {
            t.accent.alpha(if t.dark { 0.14 } else { 0.10 })
        } else {
            t.control_track
        })
        .hover_fill(if selected { t.accent.alpha(0.22) } else { t.hover })
        .press_fill(t.press)
        .border(
            1.0,
            if selected {
                t.accent.alpha(0.55)
            } else {
                t.card_border
            },
        )
        .border_layout()
        .on_press(move |s: &mut State| s.select_llm_provider(index))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .gap(2.0)
                .child(
                    text(title)
                        .font(SMALL)
                        .color(if selected { t.accent_text } else { t.text })
                        .truncate(),
                )
                .child(
                    text(subtitle)
                        .font(MONO_SMALL)
                        .color(t.text_muted)
                        .truncate_middle(),
                )
                .child(
                    text(format!("{type_label} · {}", provider.api))
                        .font(TINY)
                        .color(t.text_secondary)
                        .truncate(),
                ),
        )
        .child(right)
}

fn llm_detail_card(s: &State, t: Theme) -> Option<El> {
    let index = s.llm.selected;
    let provider = s.llm.providers.get(index)?;
    let editing = provider.editing;
    let type_menu_open = s.llm.type_menu_open == Some(index);
    let subtitle = if provider.original_key.is_none() {
        "Новый провайдер — заполните поля и нажмите «Сохранить»."
    } else if editing {
        "Поля открыты для правки — изменения запишутся в models.json после «Сохранить»."
    } else {
        "Чтобы изменить ключ, адрес или тип API, нажмите «Редактировать»."
    };
    let mut actions = row().gap(8.0).center_y();
    if editing {
        actions = actions
            .child(
                button(
                    t,
                    ButtonKind::Secondary,
                    "Отмена",
                    true,
                    move |s: &mut State| {
                        s.llm.cancel_edit(index);
                        s.llm.pending_delete = None;
                    },
                )
                .key("llm-cancel-button"),
            )
            .child(
                button_tx(t, ButtonKind::Primary, "Сохранить", true, |s: &mut State, tx: &mut Tx| {
                    s.save_llm_settings(tx)
                })
                .key("llm-save-button"),
            );
    } else {
        actions = actions.child(
            button(t, ButtonKind::Secondary, "Редактировать", true, move |s: &mut State| {
                s.llm.error = None;
                s.llm.type_menu_open = None;
                if let Some(provider) = s.llm.providers.get_mut(index) {
                    provider.editing = true;
                }
            })
            .key("llm-edit-button"),
        );
    }
    actions = actions.child(
        button(t, ButtonKind::Danger, "Удалить", true, move |s: &mut State| {
            s.llm.pending_delete = Some(DeleteTarget::Provider { index });
        })
        .key("llm-delete-provider-button"),
    );

    let mut body = card(t)
        .key("llm-detail-card")
        .child(
            col()
                .key("llm-detail-head")
                .w_full()
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .justify_between()
                        .center_y()
                        .child(
                            text("Настройки провайдера".to_string())
                                .font(H2)
                                .color(t.text),
                        )
                        .child(actions),
                )
                .child(
                    text(subtitle.to_string())
                        .font(TINY)
                        .color(t.text_muted)
                        .wrap(),
                ),
        );
    if let Some(error) = &s.llm.error {
        body = body.child(callout(t, t.danger, error).key("llm-error"));
    }
    body = body
        .child(
            row()
                .key("llm-identity-fields")
                .w_full()
                .gap(10.0)
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(
                            llm_field(
                                t,
                                "ID (ключ)",
                                &provider.id,
                                "lmstudio",
                                editing,
                                move |s: &mut State| &mut s.llm.providers[index].id,
                            )
                            .key("llm-id-field"),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(
                            llm_field(
                                t,
                                "Отображаемое имя",
                                &provider.name,
                                "LM Studio",
                                editing,
                                move |s: &mut State| &mut s.llm.providers[index].name,
                            )
                            .key("llm-name-field"),
                        ),
                ),
        )
        .child(
            llm_field(
                t,
                "Base URL",
                &provider.base_url,
                "http://proxy:8003/v1",
                editing,
                move |s: &mut State| &mut s.llm.providers[index].base_url,
            )
            .key("llm-base-url-field"),
        )
        .child(
            llm_field(
                t,
                "API-ключ",
                &provider.api_key,
                "local или $OPENAI_API_KEY",
                editing,
                move |s: &mut State| &mut s.llm.providers[index].api_key,
            )
            .key("llm-api-key-field"),
        )
        .child(
            if editing {
                llm_type_picker(t, index, &provider.api, type_menu_open)
            } else {
                llm_type_readonly(t, &provider.api)
            }
            .key("llm-type-block"),
        );

    let url = provider.models_url();
    let loading = matches!(provider.remote, RemoteModels::Loading);
    let url_hint = if url.is_empty() {
        "Укажите Base URL — список запросится по адресу <Base URL>/models".to_string()
    } else {
        format!("GET {url}")
    };
    let mut model_actions = row().gap(8.0).center_y();
    if editing {
        model_actions = model_actions.child(
            button(t, ButtonKind::Secondary, "Добавить модель", true, move |s: &mut State| {
                s.llm.error = None;
                if let Some(provider) = s.llm.providers.get_mut(index) {
                    provider.models.push(ModelForm::blank());
                }
            })
            .key("llm-add-model-button"),
        );
    }
    model_actions = model_actions.child(
        button_tx(
            t,
            ButtonKind::Secondary,
            if loading {
                "Запрашиваю…"
            } else {
                "Получить модели по /models"
            },
            !loading && !url.is_empty(),
            move |s: &mut State, tx: &mut Tx| s.fetch_llm_models(index, tx),
        )
        .key("llm-fetch-models-button"),
    );
    body = body
        .child(el().key("llm-models-separator").w_full().h(1.0).fill(t.separator))
        .child(
            row()
                .key("llm-models-head")
                .w_full()
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(text("Модели".to_string()).font(H2).color(t.text))
                        .child(
                            text(format!("Моделей: {}", provider.models.len()))
                                .font(TINY)
                                .color(t.text_muted),
                        ),
                )
                .child(model_actions),
        )
        .child(
            text(url_hint)
                .key("llm-models-url")
                .font(MONO_SMALL)
                .color(t.text_muted)
                .truncate_middle(),
        );
    if let Some(remote) = llm_remote_card(s, t, provider, index) {
        body = body.child(remote);
    }
    if provider.models.is_empty() {
        body = body.child(
            text(
                "Модели не перечислены. Добавьте вручную или получите список с сервера по /models."
                    .to_string(),
            )
            .key("llm-models-empty")
            .font(TINY)
            .color(t.text_muted)
            .wrap(),
        );
    } else {
        body = body.child(llm_models_table(t, provider, index));
    }
    body = body.child(
        text(format!(
            "Файл: {} · изменения применятся после перезапуска контейнеров.",
            s.models_file().display()
        ))
        .key("llm-models-file")
        .font(TINY)
        .color(t.text_muted)
        .truncate_middle(),
    );
    Some(body)
}

fn llm_type_readonly(t: Theme, api: &str) -> El {
    let api = api.trim();
    let hint = PROVIDER_TYPES
        .iter()
        .find(|kind| kind.id == api)
        .map(|kind| kind.hint)
        .unwrap_or("Тип из models.json сохраняется как есть");
    col()
        .w_full()
        .gap(5.0)
        .child(
            text("Тип провайдера (API)".to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
        .child(
            col()
                .w_full()
                .gap(2.0)
                .padding(10.0)
                .radius(8.0)
                .fill(t.control_track)
                .border(1.0, t.card_border)
                .border_layout()
                .child(
                    text(provider_type_label(api))
                        .font(SMALL)
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{} · {hint}",
                        if api.is_empty() { "тип не задан" } else { api }
                    ))
                    .font(TINY)
                    .color(t.text_muted)
                    .truncate(),
                ),
        )
}

fn llm_type_picker(t: Theme, index: usize, current: &str, open: bool) -> El {
    let current = current.trim();
    let (value, color) = if current.is_empty() {
        ("Выберите тип API".to_string(), t.text_secondary.alpha(0.55))
    } else {
        (
            format!("{} · {}", provider_type_label(current), current),
            t.text,
        )
    };
    col()
        .w_full()
        .gap(5.0)
        .child(
            text("Тип провайдера (API)".to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
        .child(
            row()
                .key(format!("llm-type-trigger-{index}"))
                .w_full()
                .h(34.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(8.0)
                .border(1.0, if open { t.accent } else { t.card_border_strong })
                .border_layout()
                .fill(t.bg)
                .focusable(true)
                .role("combobox")
                .label("Тип провайдера (API)")
                .has_popup(HasPopup::Listbox)
                .expanded(open)
                .on_press(move |s: &mut State| {
                    s.llm.type_menu_open =
                        (s.llm.type_menu_open != Some(index)).then_some(index);
                })
                .child(
                    text(value)
                        .font(SMALL)
                        .color(color)
                        .grow(1.0)
                        .truncate(),
                )
                .child(text("▾".to_string()).font(SMALL).color(t.text_secondary)),
        )
}

/// Dropdown of provider API types. Rendered at the window root so scrolling doesn't clip it.
fn llm_type_menu(s: &State, t: Theme) -> Option<El> {
    if s.settings_section != SettingsSection::Llm {
        return None;
    }
    let index = s.llm.type_menu_open?;
    let provider = s.llm.providers.get(index)?;
    if !provider.editing {
        return None;
    }
    let current = provider.api.trim().to_string();
    let mut options = col()
        .w_full()
        .gap(2.0)
        .max_h(340.0)
        .scroll(ScrollSpec::default());
    // A type that came from models.json but isn't in the known list stays first.
    if !current.is_empty() && !PROVIDER_TYPES.iter().any(|kind| kind.id == current) {
        options = options.child(llm_type_option(
            t,
            index,
            &current,
            &current,
            "Текущий тип из models.json — сохраняется как есть",
            true,
        ));
        options = options.child(el().w_full().h(1.0).fill(t.separator));
    }
    for kind in &PROVIDER_TYPES {
        options = options.child(llm_type_option(
            t,
            index,
            kind.id,
            kind.label,
            kind.hint,
            current == kind.id,
        ));
    }
    Some(
        col()
            .key("llm-type-menu")
            .w(460.0)
            .max_h(380.0)
            .gap(6.0)
            .padding(8.0)
            .radius(10.0)
            .fill(t.card)
            .border(1.0, t.card_border)
            .border_layout()
            .box_shadow(Shadow {
                x: 0.0,
                y: 10.0,
                blur: 32.0,
                spread: 0.0,
                color: t.scrim,
                inset: false,
            })
            .modal(true, |s: &mut State| s.llm.type_menu_open = None)
            .anchored(
                format!("llm-type-trigger-{index}"),
                Side::Bottom,
                Align::Start,
                4.0,
            )
            .child(options),
    )
}

fn llm_type_option(
    t: Theme,
    index: usize,
    id: &str,
    label: &str,
    hint: &str,
    selected: bool,
) -> El {
    let chosen = id.to_string();
    row()
        .w_full()
        .gap(8.0)
        .padding(8.0)
        .radius(7.0)
        .hover_fill(t.hover)
        .focusable(true)
        .role("option")
        .label(label.to_string())
        .checked(selected)
        .on_press(move |s: &mut State| {
            s.llm.error = None;
            s.llm.type_menu_open = None;
            if let Some(provider) = s.llm.providers.get_mut(index) {
                provider.api = chosen.clone();
            }
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .gap(1.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(label.to_string())
                                .font(SMALL)
                                .color(if selected { t.accent_text } else { t.text })
                                .grow(1.0)
                                .truncate(),
                        )
                        .child(
                            text(if selected { "✓" } else { "" }.to_string())
                                .font(SMALL)
                                .color(t.accent_text),
                        ),
                )
                .child(
                    text(format!("{id} · {hint}"))
                        .font(TINY)
                        .color(t.text_muted)
                        .truncate(),
                ),
        )
}

fn llm_remote_card(s: &State, t: Theme, provider: &ProviderForm, index: usize) -> Option<El> {
    if matches!(provider.remote, RemoteModels::Idle) {
        return None;
    }
    let ids = match &provider.remote {
        RemoteModels::Loaded(ids) => Some(ids),
        _ => None,
    };
    let missing = ids.map(|ids| ids.iter().filter(|id| !provider.has_model(id)).count());
    let url = provider.models_url();
    let mut head = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(
            col()
                .gap(1.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    text("Модели на сервере".to_string())
                        .font(SMALL)
                        .color(t.text),
                )
                .child(
                    text(if url.is_empty() {
                        "Сначала укажите Base URL провайдера.".to_string()
                    } else {
                        url
                    })
                    .font(MONO_SMALL)
                    .color(t.text_muted)
                    .truncate_middle(),
                ),
        );
    if let Some(missing) = missing {
        head = head.child(
            button_tx(
                t,
                ButtonKind::Secondary,
                format!("Добавить все ({missing})"),
                missing > 0,
                move |s: &mut State, tx: &mut Tx| {
                    let mut added = 0;
                    if let Some(provider) = s.llm.providers.get_mut(index) {
                        added = provider.add_remote_models();
                        if added > 0 {
                            provider.editing = true;
                        }
                    }
                    if added > 0 {
                        s.llm.error = None;
                        let now = tx.clock();
                        s.show_toast(
                            format!("Добавлено моделей: {added} — сохраните изменения"),
                            now,
                            tx,
                        );
                    }
                },
            )
            .key("llm-add-all-models-button"),
        );
    }
    let mut body = col()
        .key("llm-remote-card")
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(10.0)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .border_layout()
        .child(head);
    match &provider.remote {
        RemoteModels::Loading => {
            body = body.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(spinner(t.accent, 16.0, s.spinner))
                    .child(
                        text("Запрашиваем список моделей…".to_string())
                            .font(TINY)
                            .color(t.text_secondary),
                    ),
            );
        }
        RemoteModels::Failed(message) => {
            body = body.child(callout(
                t,
                t.danger,
                &format!("Не удалось получить модели: {message}"),
            ));
        }
        RemoteModels::Loaded(ids) => {
            if ids.is_empty() {
                body = body.child(
                    text("Сервер вернул пустой список моделей.".to_string())
                        .font(TINY)
                        .color(t.text_secondary),
                );
            } else {
                let mut list = col()
                    .w_full()
                    .gap(2.0)
                    .max_h(240.0)
                    .scroll(ScrollSpec::default());
                for (model_index, id) in ids.iter().enumerate() {
                    let present = provider.has_model(id);
                    let action = if present {
                        pill(t, "уже добавлена", t.text_secondary)
                    } else {
                        let id = id.clone();
                        button(t, ButtonKind::Subtle, "Добавить", true, move |s: &mut State| {
                            if let Some(provider) = s.llm.providers.get_mut(index)
                                && provider.add_model(&id)
                            {
                                provider.editing = true;
                            }
                            s.llm.error = None;
                        })
                    };
                    list = list.child(
                        row()
                            .key(format!("llm-remote-model-{model_index}"))
                            .w_full()
                            .gap(10.0)
                            .padding(6.0)
                            .radius(7.0)
                            .center_y()
                            .justify_between()
                            .hover_fill(t.hover)
                            .child(
                                text(id.clone())
                                    .font(MONO_SMALL)
                                    .color(t.text)
                                    .truncate()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .shrink(),
                            )
                            .child(action),
                    );
                }
                body = body.child(list);
            }
        }
        RemoteModels::Idle => {}
    }
    Some(body)
}

fn llm_models_table(t: Theme, provider: &ProviderForm, index: usize) -> El {
    let editing = provider.editing;
    let mut table = col()
        .key("llm-models-table")
        .w_full()
        .gap(0.0)
        .radius(10.0)
        .border(1.0, t.card_border)
        .border_layout()
        .child(
            row()
                .w_full()
                .gap(8.0)
                .padding(8.0)
                .child(
                    col()
                        .grow(1.2)
                        .min_w(0.0)
                        .child(llm_table_head(t, "ID модели")),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(llm_table_head(t, "Имя")),
                )
                .child(col().w(74.0).child(llm_table_head(t, "Контекст")))
                .child(col().w(64.0).child(llm_table_head(t, "Токены")))
                .child(col().w(116.0).child(llm_table_head(t, "Действия"))),
        )
        .child(el().w_full().h(1.0).fill(t.separator));
    for (model_index, model) in provider.models.iter().enumerate() {
        if model_index > 0 {
            table = table.child(el().w_full().h(1.0).fill(t.separator));
        }
        table = table.child(
            row()
                .key(format!("llm-model-row-{model_index}"))
                .w_full()
                .gap(8.0)
                .padding(8.0)
                .center_y()
                .hover_fill(t.hover)
                .child(
                    col()
                        .grow(1.2)
                        .min_w(0.0)
                        .child(llm_table_cell(
                            t,
                            "ID модели",
                            &model.id,
                            "qwen3.6-35b",
                            editing,
                            move |s: &mut State| {
                                &mut s.llm.providers[index].models[model_index].id
                            },
                        )),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(llm_table_cell(
                            t,
                            "Имя",
                            &model.name,
                            "Qwen 3.6 35B",
                            editing,
                            move |s: &mut State| {
                                &mut s.llm.providers[index].models[model_index].name
                            },
                        )),
                )
                .child(
                    col()
                        .w(74.0)
                        .child(llm_table_cell(
                            t,
                            "Контекст",
                            &model.context_window,
                            "128000",
                            editing,
                            move |s: &mut State| {
                                &mut s.llm.providers[index].models[model_index].context_window
                            },
                        )),
                )
                .child(
                    col()
                        .w(64.0)
                        .child(llm_table_cell(
                            t,
                            "Токены",
                            &model.max_tokens,
                            "16384",
                            editing,
                            move |s: &mut State| {
                                &mut s.llm.providers[index].models[model_index].max_tokens
                            },
                        )),
                )
                .child(
                    col().w(116.0).center_y().child(
                        button(
                            t,
                            ButtonKind::Ghost,
                            "Удалить модель",
                            editing,
                            move |s: &mut State| {
                                s.llm.pending_delete = Some(DeleteTarget::Model {
                                    provider: index,
                                    model: model_index,
                                });
                            },
                        )
                        .key(format!("llm-delete-model-{model_index}")),
                    ),
                ),
        );
    }
    table
}

fn llm_delete_dialog(s: &State, t: Theme) -> Option<El> {
    let target = s.llm.pending_delete?;
    let (title, message, confirm) = match target {
        DeleteTarget::Provider { index } => {
            let name = s.llm.provider_label(index);
            let models = s.llm.providers.get(index).map_or(0, |p| p.models.len());
            let message = if models == 0 {
                format!("Провайдер «{name}» будет удалён из pi-agent/models.json.")
            } else {
                format!(
                    "Провайдер «{name}» и его модели ({models}) будут удалены из pi-agent/models.json."
                )
            };
            ("Удалить провайдера?".to_string(), message, "Удалить провайдера")
        }
        DeleteTarget::Model { provider, model } => {
            let name = s.llm.model_label(provider, model);
            let owner = s.llm.provider_label(provider);
            (
                "Удалить модель?".to_string(),
                format!(
                    "Модель «{name}» будет удалена из провайдера «{owner}» после нажатия «Сохранить»."
                ),
                "Удалить модель",
            )
        }
    };
    Some(
        el().key("llm-delete-dialog")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(t.scrim)
            .center()
            .child(
                col()
                    .w(460.0)
                    .gap(16.0)
                    .padding(20.0)
                    .radius(12.0)
                    .fill(t.card)
                    .border(1.0, t.card_border)
                    .border_layout()
                    .box_shadow(Shadow {
                        x: 0.0,
                        y: 14.0,
                        blur: 48.0,
                        spread: 0.0,
                        color: t.scrim,
                        inset: false,
                    })
                    .role("dialog")
                    .label(title.clone())
                    .modal(true, |s: &mut State| s.llm.pending_delete = None)
                    .child(
                        col()
                            .w_full()
                            .gap(6.0)
                            .child(text(title).font(H2).color(t.text))
                            .child(
                                text(message)
                                    .font(SMALL)
                                    .color(t.text_secondary)
                                    .wrap(),
                            ),
                    )
                    .child(
                        row()
                            .w_full()
                            .justify_end()
                            .gap(8.0)
                            .child(
                                button(t, ButtonKind::Secondary, "Отмена", true, |s: &mut State| {
                                    s.llm.pending_delete = None;
                                })
                                .key("llm-delete-cancel"),
                            )
                            .child(
                                button_tx(t, ButtonKind::Danger, confirm, true, |s: &mut State, tx: &mut Tx| {
                                    s.confirm_llm_delete(tx);
                                })
                                .key("llm-delete-confirm"),
                            ),
                    ),
            ),
    )
}
