//! Main dashboard: hero summary, service tiles, working directory, browser summary and logs.

use rune::{
    Color, El, FileDialogOptions, ScrollSpec, TextStyle, Tx, col, el, row, text, text_input,
};

use crate::config::Config;
use crate::protocol::{SERVICES, ServiceState, clip_line};
use crate::state::{Service, SettingsSection, State};
use crate::theme::{H2, HERO, MONO, MONO_SMALL, SMALL, TINY, Theme};

use super::components::*;

#[cfg(target_os = "macos")]
pub(super) const REVEAL_LABEL: &str = "Открыть в Finder";
#[cfg(not(target_os = "macos"))]
pub(super) const REVEAL_LABEL: &str = "Открыть папку";

pub(super) const CARD_CELL: TextStyle = TextStyle::new(17.0, 680.0).tracking(-0.1);

pub(super) const SERVICE_HINTS: [&str; 3] = [
    "CLI-агент · образ pi-sandbox",
    "веб-интерфейс · порт 30141",
    "nginx-прокси · LLM :8003, :8008",
];

// ---------------------------------------------------------------------------
// Main dashboard

pub(super) fn restart_required_message(s: &State) -> Option<String> {
    if !s.restart_required() {
        return None;
    }
    let mut changed = Vec::new();
    if s.llm_config_changed {
        changed.push("настройки LLM");
    }
    if s.nginx_config_changed {
        changed.push("настройки nginx");
    }
    if s.pending_workdir_change() {
        changed.push("рабочий каталог");
    }
    let what = if changed.is_empty() {
        "Настройки".to_string()
    } else if changed.len() == 1 {
        format!("Изменены {}", changed[0])
    } else {
        format!("Изменены: {}", changed.join(", "))
    };
    Some(format!(
        "{what}. Перезапустите сервис кнопкой «Перезапустить», чтобы применить изменения."
    ))
}

pub(super) fn main_content(s: &State, t: Theme) -> El {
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
        content = content.child(callout(t, t.danger, &message).key("restart-required"));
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

pub(super) struct HeroCopy {
    badge: &'static str,
    tint: Color,
    title: String,
    subtitle: String,
}

pub(super) fn hero_copy(s: &State, t: Theme) -> HeroCopy {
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

pub(super) fn hero(s: &State, t: Theme) -> El {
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

pub(super) fn service_tone(svc: &ServiceState, t: Theme) -> Color {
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

pub(super) fn hero_actions(s: &State, t: Theme) -> El {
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

pub(super) fn endpoint_row(s: &State, t: Theme, running: bool) -> El {
    let url = Config::web_url();
    let web_ready = matches!(s.service, Service::Running { web_ready: true });
    let pi_running = s.pi_running();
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
                ButtonKind::Secondary,
                "Открыть терминал",
                pi_running,
                |s: &mut State, tx: &mut Tx| s.open_pi_terminal(tx),
            )
            .key("open-terminal-button"),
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

pub(super) fn workdir_card(s: &State, t: Theme) -> El {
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

pub(super) fn info_row(t: Theme, label: &str, value: &str, mono: bool) -> El {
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

pub(super) fn browser_card(s: &State, t: Theme) -> El {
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

pub(super) fn about_card(s: &State, t: Theme) -> El {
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

pub(super) fn logs_card(s: &State, t: Theme) -> El {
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

pub(super) fn log_color(line: &str, t: Theme) -> Color {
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

pub(super) fn toast_el(s: &State, t: Theme) -> Option<El> {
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

pub(super) fn footer(s: &State, t: Theme) -> El {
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

