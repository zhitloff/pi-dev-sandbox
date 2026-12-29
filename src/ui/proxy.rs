//! Nginx proxy settings section: servers, locations and the raw config.

use rune::{Color, El, Shadow, TextEdit, Tx, col, el, row, text, text_input};

use crate::proxy::{EditorMode, LocationForm, ServerForm};
use crate::state::State;
use crate::theme::{H2, MONO, MONO_SMALL, SMALL, TINY, Theme};

use super::components::*;

/// Content of the "Прокси (nginx)" settings section.
pub(super) fn proxy_settings(s: &State, t: Theme) -> El {
    let mut content = col().w_full().gap(14.0).child(proxy_toolbar(s, t));
    if let Some(error) = &s.proxy.load_error {
        content = content.child(
            callout(
                t,
                t.danger,
                &format!("Не удалось прочитать nginx-proxy.conf: {error}"),
            )
            .key("proxy-load-error"),
        );
    }
    if let Some(error) = &s.proxy.error {
        content = content.child(callout(t, t.danger, error).key("proxy-error"));
    }
    for (index, warning) in s.proxy.warnings.iter().enumerate() {
        content = content.child(
            row()
                .key(format!("proxy-warning-{index}"))
                .w_full()
                .gap(10.0)
                .padding(11.0)
                .radius(10.0)
                .items_start()
                .fill(t.warn.alpha(0.12))
                .border(1.0, t.warn.alpha(0.28))
                .border_layout()
                .child(el().size(7.0, 7.0).radius(3.5).fill(t.warn).mt(5.0))
                .child(
                    text(warning.clone())
                        .font(SMALL)
                        .color(t.text)
                        .wrap()
                        .grow(1.0)
                        .shrink(),
                ),
        );
    }
    match s.proxy.mode {
        EditorMode::Raw => content = content.child(proxy_raw_card(s, t)),
        EditorMode::Form => {
            content = content.child(proxy_servers_card(s, t));
            if let Some(detail) = proxy_server_detail(s, t) {
                content = content.child(detail);
            }
        }
    }
    content
}

fn proxy_toolbar(s: &State, t: Theme) -> El {
    let mode = segmented(
        t,
        [
            proxy_segment(
                t,
                "Форма",
                "proxy-mode-form",
                s.proxy.mode == EditorMode::Form,
                |s: &mut State| {
                    if s.proxy.mode == EditorMode::Raw {
                        s.proxy.enter_form_mode();
                    }
                },
            ),
            proxy_segment(
                t,
                "nginx.conf",
                "proxy-mode-raw",
                s.proxy.mode == EditorMode::Raw,
                |s: &mut State| {
                    if s.proxy.mode == EditorMode::Form {
                        s.proxy.enter_raw_mode();
                    }
                },
            ),
        ],
    );
    let dirty = if s.proxy.dirty {
        pill(t, "есть несохранённые изменения", t.warn)
    } else {
        pill(t, "сохранено", t.good)
    };
    let title_text = match s.proxy.mode {
        EditorMode::Form => "Серверы и location",
        EditorMode::Raw => "nginx-proxy.conf целиком",
    };
    card(t)
        .key("proxy-toolbar-card")
        .child(
            row()
                .w_full()
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(3.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(text(title_text.to_string()).font(H2).color(t.text))
                        .child(
                            text(
                                "Проброс портов на хосте через proxy к сервисам и LLM. Изменения применятся после перезапуска контейнеров."
                                    .to_string(),
                            )
                            .font(TINY)
                            .color(t.text_muted)
                            .wrap(),
                        ),
                )
                .child(mode),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(dirty)
                .child(el().grow(1.0))
                .child(
                    button(t, ButtonKind::Secondary, "Проверить", true, |s: &mut State| {
                        s.proxy.validate();
                        s.proxy.error = None;
                    })
                    .key("proxy-validate-button"),
                )
                .child(
                    button_tx(
                        t,
                        ButtonKind::Primary,
                        "Сохранить",
                        s.proxy.load_error.is_none(),
                        |s: &mut State, tx: &mut Tx| s.save_proxy_settings(tx),
                    )
                    .key("proxy-save-button"),
                ),
        )
        .child(
            text(format!(
                "Файл: {} · правится в форме или вручную; комментарии и неизвестные блоки сохраняются.",
                s.proxy_conf_path().display()
            ))
            .key("proxy-conf-file")
            .font(TINY)
            .color(t.text_muted)
            .truncate_middle(),
        )
}

fn segmented(t: Theme, children: impl IntoIterator<Item = El>) -> El {
    row()
        .w_fit()
        .gap(2.0)
        .padding(3.0)
        .radius(9.0)
        .fill(t.control_track)
        .children(children)
}

fn proxy_segment(
    t: Theme,
    label: &str,
    key: &str,
    active: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .px(12.0)
        .py(6.0)
        .radius(7.0)
        .center()
        .focusable(true)
        .role("tab")
        .label(label.to_string())
        .checked(active)
        .fill(if active { t.bg } else { Color::TRANSPARENT })
        .hover_fill(if active { t.bg } else { t.hover })
        .on_press(on_press)
        .child(
            text(label.to_string())
                .font(SMALL)
                .color(if active { t.text } else { t.text_secondary }),
        )
}

fn proxy_servers_card(s: &State, t: Theme) -> El {
    let count = s.proxy.visible_count();
    let current = s.proxy.selection().map(|(index, _)| index);
    let mut list = col().w_full().gap(6.0);
    for (index, server) in s.proxy.visible_servers() {
        let selected = Some(index) == current;
        let target = server
            .locations
            .first()
            .map(|location| location.proxy_pass.text.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "—".into());
        let listen = server.listen.text.trim();
        let title = if listen.is_empty() {
            "Без порта".to_string()
        } else {
            format!(":{listen}")
        };
        list = list.child(
            row()
                .key(format!("proxy-server-{index}"))
                .w_full()
                .justify_between()
                .center_y()
                .gap(10.0)
                .padding(10.0)
                .radius(9.0)
                .focusable(true)
                .role("button")
                .label(title.clone())
                .fill(if selected {
                    t.accent.alpha(if t.dark { 0.14 } else { 0.10 })
                } else {
                    t.control_track
                })
                .hover_fill(if selected {
                    t.accent.alpha(0.22)
                } else {
                    t.hover
                })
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
                .on_press(move |s: &mut State| s.proxy.selected = index)
                .child(
                    col()
                        .gap(2.0)
                        .min_w(0.0)
                        .shrink()
                        .grow(1.0)
                        .child(
                            text(title)
                                .font(SMALL)
                                .color(if selected { t.accent_text } else { t.text }),
                        )
                        .child(
                            text(target)
                                .font(MONO_SMALL)
                                .color(t.text_secondary)
                                .truncate_middle(),
                        ),
                )
                .child(pill(
                    t,
                    &format!("{}", server.locations.len()),
                    if selected { t.accent_text } else { t.text_secondary },
                )),
        );
    }
    if s.proxy.servers.iter().any(ServerForm::is_fixed) {
        list = list.child(
            text("Доступ к Pi Web (порт 30141) закреплён и здесь не редактируется.".to_string())
                .font(TINY)
                .color(t.text_secondary)
                .wrap(),
        );
    }
    card(t)
        .key("proxy-servers-card")
        .child(
            row()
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
                        .child(text("Серверы".to_string()).font(H2).color(t.text))
                        .child(
                            text(format!("{count} {}", server_word(count)))
                                .font(TINY)
                                .color(t.text_muted),
                        ),
                )
                .child(
                    button(
                        t,
                        ButtonKind::Primary,
                        "Добавить сервер",
                        s.proxy.load_error.is_none(),
                        |s: &mut State| {
                            s.proxy.error = None;
                            s.proxy.add_blank();
                        },
                    )
                    .key("proxy-add-server-button"),
                ),
        )
        .child(list)
}

fn server_word(count: usize) -> &'static str {
    let last_two = count % 100;
    let last = count % 10;
    if (11..=14).contains(&last_two) {
        "серверов"
    } else if last == 1 {
        "сервер"
    } else if (2..=4).contains(&last) {
        "сервера"
    } else {
        "серверов"
    }
}

fn proxy_server_detail(s: &State, t: Theme) -> Option<El> {
    let Some((index, server)) = s.proxy.selection() else {
        return Some(
            card(t)
                .key("proxy-no-servers")
                .child(
                    text("Нет серверов".to_string())
                        .font(H2)
                        .color(t.text),
                )
                .child(
                    text(
                        "Добавьте первый server — например, локальную LLM на порту 1234: proxy_pass http://host.docker.internal:1234."
                            .to_string(),
                    )
                    .font(SMALL)
                    .color(t.text_secondary)
                    .wrap(),
                ),
        );
    };
    let editing = server.editing;
    let toggle = if editing {
        button(t, ButtonKind::Primary, "Готово", true, move |s: &mut State| {
            if let Some(server) = s.proxy.servers.get_mut(index) {
                server.editing = false;
            }
        })
        .key("proxy-server-done-button")
    } else {
        button(
            t,
            ButtonKind::Secondary,
            "Редактировать",
            true,
            move |s: &mut State| {
                s.proxy.error = None;
                if let Some(server) = s.proxy.servers.get_mut(index) {
                    server.editing = true;
                }
            },
        )
        .key("proxy-server-edit-button")
    };
    let subtitle = if editing {
        "Поля открыты для правки — изменения вступят в силу после сохранения."
    } else {
        "Порт на хосте и имя сервера, которое ждёт nginx. Чтобы изменить, нажмите «Редактировать»."
    };
    let actions = row()
        .gap(8.0)
        .center_y()
        .child(toggle)
        .child(
            button(t, ButtonKind::Danger, "Удалить", true, move |s: &mut State| {
                s.proxy.pending_delete = Some(index);
            })
            .key("proxy-server-delete-button"),
        );
    let mut detail = card(t)
        .key("proxy-detail-card")
        .child(
            row()
                .w_full()
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(3.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(text("Блок server".to_string()).font(H2).color(t.text))
                        .child(
                            text(subtitle.to_string())
                                .font(TINY)
                                .color(t.text_muted)
                                .wrap(),
                        ),
                )
                .child(actions),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_start()
                .child(
                    col().grow(1.0).min_w(0.0).child(proxy_field(
                        t,
                        "listen",
                        &server.listen,
                        "8080",
                        editing,
                        move |s: &mut State| &mut s.proxy.servers[index].listen,
                    )),
                )
                .child(
                    col().grow(1.0).min_w(0.0).child(proxy_field(
                        t,
                        "server_name",
                        &server.server_name,
                        "localhost",
                        editing,
                        move |s: &mut State| &mut s.proxy.servers[index].server_name,
                    )),
                ),
        )
        .child(proxy_area(
            t,
            "Доп. директивы server",
            &server.extra,
            "client_max_body_size 10m;",
            76.0,
            editing,
            move |s: &mut State| &mut s.proxy.servers[index].extra,
        ))
        .child(el().w_full().h(1.0).fill(t.separator))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(text("Location".to_string()).font(H2).color(t.text))
                        .child(
                            text("Куда nginx отправляет запросы и какие заголовки подставляет.".to_string())
                                .font(TINY)
                                .color(t.text_muted)
                                .wrap(),
                        ),
                )
                .child(
                    button(
                        t,
                        ButtonKind::Secondary,
                        "Добавить location",
                        editing,
                        move |s: &mut State| {
                            if let Some(server) = s.proxy.servers.get_mut(index) {
                                server.locations.push(LocationForm::blank());
                            }
                            s.proxy.dirty = true;
                        },
                    )
                    .key("proxy-add-location-button"),
                ),
        );
    if server.locations.is_empty() {
        detail = detail.child(
            text("Нет location — сервер не будет проксировать запросы.".to_string())
                .font(SMALL)
                .color(t.text_secondary),
        );
    } else {
        for (location_index, location) in server.locations.iter().enumerate() {
            detail = detail.child(proxy_location_card(
                t,
                location,
                index,
                location_index,
                editing,
            ));
        }
    }
    Some(detail)
}

fn proxy_field(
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
        .px(9.0)
        .py(8.0)
        .radius(7.0)
        .border(1.0, if editable { t.card_border_strong } else { t.card_border })
        .border_layout()
        .fill(if editable { t.bg } else { t.control_track })
        .color(t.text);
    let input = if editable {
        input
            .placeholder(placeholder.to_string(), t.text_secondary.alpha(0.55))
            .caret_color(t.accent)
            .on_edit(access)
            .on_input_change(|s: &mut State, _tx| s.proxy.dirty = true)
    } else {
        input.read_only(true)
    };
    col()
        .w_full()
        .gap(5.0)
        .child(text(label.to_string()).font(TINY).color(t.text_secondary))
        .child(input)
}

fn proxy_area(
    t: Theme,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    min_height: f32,
    editable: bool,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    let input = text_input(edit, MONO)
        .label(label.to_string())
        .min_h(min_height)
        .return_inserts_newline(true)
        .padding(10.0)
        .radius(7.0)
        .border(1.0, if editable { t.card_border_strong } else { t.card_border })
        .border_layout()
        .fill(if editable { t.bg } else { t.control_track })
        .color(t.text);
    let input = if editable {
        input
            .placeholder(placeholder.to_string(), t.text_secondary.alpha(0.55))
            .caret_color(t.accent)
            .on_edit(access)
            .on_input_change(|s: &mut State, _tx| s.proxy.dirty = true)
    } else {
        input.read_only(true)
    };
    col()
        .w_full()
        .gap(5.0)
        .child(text(label.to_string()).font(TINY).color(t.text_secondary))
        .child(input)
}

fn proxy_location_card(
    t: Theme,
    location: &LocationForm,
    server_index: usize,
    location_index: usize,
    editing: bool,
) -> El {
    col()
        .key(format!("proxy-location-{location_index}"))
        .w_full()
        .gap(10.0)
        .padding(12.0)
        .radius(10.0)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .border_layout()
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text(format!("location {}", location_index + 1))
                        .font(TINY)
                        .color(t.text_secondary),
                )
                .child(
                    button(
                        t,
                        ButtonKind::Ghost,
                        "Удалить location",
                        editing,
                        move |s: &mut State| {
                            if let Some(server) = s.proxy.servers.get_mut(server_index)
                                && location_index < server.locations.len()
                            {
                                server.locations.remove(location_index);
                            }
                            s.proxy.dirty = true;
                        },
                    )
                    .key(format!("proxy-remove-location-{location_index}")),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_start()
                .child(
                    col().grow(1.0).min_w(0.0).child(proxy_field(
                        t,
                        "Путь",
                        &location.path,
                        "/",
                        editing,
                        move |s: &mut State| {
                            &mut s.proxy.servers[server_index].locations[location_index].path
                        },
                    )),
                )
                .child(
                    col().grow(1.0).min_w(0.0).child(proxy_field(
                        t,
                        "proxy_pass",
                        &location.proxy_pass,
                        "http://host.docker.internal:1234",
                        editing,
                        move |s: &mut State| {
                            &mut s.proxy.servers[server_index].locations[location_index].proxy_pass
                        },
                    )),
                ),
        )
        .child(proxy_field(
            t,
            "Заголовок Host",
            &location.host_header,
            "$host",
            editing,
            move |s: &mut State| {
                &mut s.proxy.servers[server_index].locations[location_index].host_header
            },
        ))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(proxy_toggle_row(
                    t,
                    "HTTP/1.1",
                    "Нужен llama-server и некоторым локальным API.",
                    "http-1-1",
                    location.http_version_11,
                    editing,
                    move |s: &mut State| {
                        if let Some(location) = s
                            .proxy
                            .servers
                            .get_mut(server_index)
                            .and_then(|server| server.locations.get_mut(location_index))
                        {
                            location.http_version_11 = !location.http_version_11;
                        }
                        s.proxy.dirty = true;
                    },
                ))
                .child(proxy_toggle_row(
                    t,
                    "Без буферизации",
                    "Стриминг ответов модели без задержки.",
                    "no-buffering",
                    location.buffering_off,
                    editing,
                    move |s: &mut State| {
                        if let Some(location) = s
                            .proxy
                            .servers
                            .get_mut(server_index)
                            .and_then(|server| server.locations.get_mut(location_index))
                        {
                            location.buffering_off = !location.buffering_off;
                        }
                        s.proxy.dirty = true;
                    },
                )),
        )
        .child(proxy_area(
            t,
            "Доп. директивы location",
            &location.extra,
            "proxy_read_timeout 3600s;",
            68.0,
            editing,
            move |s: &mut State| {
                &mut s.proxy.servers[server_index].locations[location_index].extra
            },
        ))
}

fn proxy_toggle_row(
    t: Theme,
    label: &str,
    hint: &str,
    key: &str,
    value: bool,
    enabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let switch = el()
        .key(format!("proxy-switch-{key}"))
        .size(38.0, 22.0)
        .radius(11.0)
        .focusable(enabled)
        .role("switch")
        .label(label.to_string())
        .checked(value)
        .disabled(!enabled)
        .fill(if value { t.accent } else { t.control_track })
        .border(
            1.0,
            if value {
                t.accent
            } else {
                t.card_border_strong
            },
        )
        .border_layout()
        .child(
            el()
                .size(16.0, 16.0)
                .radius(8.0)
                .fill(if value { t.on_accent } else { t.text_secondary })
                .ml(if value { 19.0 } else { 3.0 })
                .mt(2.0),
        );
    let mut switch = switch;
    if enabled {
        switch = switch.on_press(on_press);
    } else {
        switch = switch.opacity(0.5);
    }
    row()
        .grow(1.0)
        .min_w(190.0)
        .gap(12.0)
        .justify_between()
        .center_y()
        .padding(10.0)
        .radius(8.0)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .border_layout()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(text(label.to_string()).font(SMALL).color(t.text))
                .child(text(hint.to_string()).font(TINY).color(t.text_secondary)),
        )
        .child(switch)
}

fn proxy_raw_card(s: &State, t: Theme) -> El {
    let editor = text_input(&s.proxy.raw, MONO)
        .key("proxy-raw-editor")
        .label("Текстовый редактор nginx-proxy.conf".to_string())
        .placeholder("events {\n}\n\nhttp {\n}".to_string(), t.text_secondary.alpha(0.55))
        .min_h(430.0)
        .return_inserts_newline(true)
        .padding(12.0)
        .radius(9.0)
        .fill(t.bg)
        .border(1.0, t.card_border)
        .border_layout()
        .color(t.text)
        .caret_color(t.accent)
        .on_edit(|s: &mut State| &mut s.proxy.raw)
        .on_input_change(|s: &mut State, _tx| s.proxy.dirty = true);
    card(t)
        .key("proxy-raw-card")
        .child(
            col()
                .gap(3.0)
                .child(text("nginx-proxy.conf".to_string()).font(H2).color(t.text))
                .child(
                    text(
                        "Полный файл. Правьте вручную и сохраняйте кнопкой «Сохранить»; синтаксис проверяется при сохранении."
                            .to_string(),
                    )
                    .font(TINY)
                    .color(t.text_secondary)
                    .wrap(),
                ),
        )
        .child(editor)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Комментарии и неизвестные блоки сохраняются.".to_string())
                        .font(TINY)
                        .color(t.text_secondary),
                )
                .child(
                    button_tx(t, ButtonKind::Primary, "Сохранить файл", true, |s: &mut State, tx: &mut Tx| {
                        s.save_proxy_settings(tx)
                    })
                    .key("proxy-raw-save-button"),
                ),
        )
}

/// Confirmation dialog for deleting a server block.
pub(super) fn proxy_delete_dialog(s: &State, t: Theme) -> Option<El> {
    let index = s.proxy.pending_delete?;
    let label = s.proxy.server_label(index);
    let locations = s
        .proxy
        .servers
        .get(index)
        .map_or(0, |server| server.locations.len());
    let message = if locations == 0 {
        format!("Блок server {label} пропадёт из nginx-proxy.conf после сохранения.")
    } else {
        format!(
            "Блок server {label} и его location ({locations}) пропадут из nginx-proxy.conf после сохранения."
        )
    };
    let title = "Удалить сервер?".to_string();
    Some(
        el().key("proxy-delete-dialog")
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
                    .modal(true, |s: &mut State| s.proxy.pending_delete = None)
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
                                    s.proxy.pending_delete = None;
                                })
                                .key("proxy-delete-cancel"),
                            )
                            .child(
                                button(t, ButtonKind::Danger, "Удалить сервер", true, |s: &mut State| {
                                    s.proxy.confirm_delete();
                                })
                                .key("proxy-delete-confirm"),
                            ),
                    ),
            ),
    )
}
