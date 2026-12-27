//! The whole interface: sandbox dashboard, working directory picker, browser settings and logs.

use rune::{
    Color, Cx, El, FileDialogOptions, LineCap, ScrollSpec, Shadow, Shape, TextStyle, Tx, canvas,
    col, el, row, text, text_input,
};

use crate::config::Config;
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
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(titlebar_band(t))
        .child(header(s, t, dark))
        .child(content)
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

fn logo(t: Theme) -> El {
    el()
        .size(42.0, 42.0)
        .radius(12.0)
        .center()
        .linear_gradient(2.2, [(0.0, t.accent_hover), (1.0, t.accent_alt)])
        .box_shadow(Shadow {
            x: 0.0,
            y: 4.0,
            blur: 18.0,
            spread: 0.0,
            color: t.accent.alpha(if t.dark { 0.45 } else { 0.28 }),
            inset: false,
        })
        .child(
            text("π".to_string())
                .font(TextStyle::new(25.0, 750.0))
                .color(t.on_accent),
        )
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
        .child(logo(t))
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
        .child(hero(s, t))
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
