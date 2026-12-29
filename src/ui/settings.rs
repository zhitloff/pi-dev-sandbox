//! Settings screen: navigation, browser selection and application data.

use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::state::{SettingsSection, State};
use crate::theme::{H2, HERO, MONO_SMALL, SMALL, TINY, Theme};

use super::components::*;
use super::dashboard::*;
use super::llm::*;
use super::proxy::*;

// ---------------------------------------------------------------------------
// Settings

pub(super) fn settings_content(s: &State, t: Theme) -> El {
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
        SettingsSection::Proxy => pane = pane.child(proxy_settings(s, t)),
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

pub(super) fn settings_section_copy(section: SettingsSection) -> (&'static str, &'static str) {
    match section {
        SettingsSection::Browser => (
            "Браузер для Pi Web",
            "Выберите браузер из установленных в системе. Кнопка «Открыть Pi Web» будет запускать его; выбор запоминается в config.txt.",
        ),
        SettingsSection::Llm => (
            "LLM-провайдеры",
            "Провайдеры и модели из pi-agent/models.json. Добавляйте и редактируйте серверы, выбирайте тип API и получайте список моделей по /models.",
        ),
        SettingsSection::Proxy => (
            "Прокси (nginx)",
            "Серверы, порты и проброс в nginx-proxy.conf. Добавьте server и location для новой LLM или сервиса на хосте — например, http://host.docker.internal:1234.",
        ),
        SettingsSection::Data => (
            "Данные и ядро",
            "Где приложение хранит данные, ядро песочницы и состояние Pi. Файлы создаются автоматически при запуске.",
        ),
    }
}

pub(super) fn settings_hero(s: &State, t: Theme) -> El {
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

pub(super) fn settings_nav(s: &State, t: Theme) -> El {
    let items = [
        (SettingsSection::Browser, "Браузер", "Браузер для Pi Web"),
        (SettingsSection::Llm, "LLM", "Провайдеры и модели"),
        (SettingsSection::Proxy, "Прокси (nginx)", "Проброс портов и серверы"),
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

pub(super) fn settings_nav_item(
    t: Theme,
    section: SettingsSection,
    title: &str,
    hint: &str,
    selected: bool,
) -> El {
    let key = match section {
        SettingsSection::Browser => "settings-nav-browser",
        SettingsSection::Llm => "settings-nav-llm",
        SettingsSection::Proxy => "settings-nav-proxy",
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

pub(super) fn browsers_card(s: &State, t: Theme) -> El {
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

pub(super) fn browser_option(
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

pub(super) fn data_card(s: &State, t: Theme) -> El {
    let core = format!(
        "{} (Dockerfile.pi, docker-compose.yaml, nginx-proxy.conf, pi-agent/)",
        s.paths.core_dir().display()
    );
    card(t)
        .key("data-card")
        .child(info_row(t, "Каталог данных", &s.paths.root.display().to_string(), true))
        .child(info_row(t, "Ядро песочницы (копия из pi.dev; nginx-proxy.conf правится в разделе «Прокси»)", &core, true))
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

