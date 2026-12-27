//! LLM providers and models settings section.

use rune::{
    Align, El, HasPopup, ScrollSpec, Shadow, Side, TextEdit, Tx, col, el, row, text, text_input,
};

use crate::llm::{
    DeleteTarget, ModelForm, PROVIDER_TYPES, ProviderForm, RemoteModels, provider_type_label,
};
use crate::state::{SettingsSection, State};
use crate::theme::{H2, MONO, MONO_SMALL, SMALL, TINY, Theme};

use super::components::*;

// ---------------------------------------------------------------------------
// LLM providers and models (settings section)

pub(super) fn llm_field(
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

pub(super) fn llm_table_cell(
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

pub(super) fn llm_table_head(t: Theme, label: &str) -> El {
    text(label.to_string())
        .font(TINY)
        .color(t.text_secondary)
        .px(2.0)
}

pub(super) fn llm_providers_card(s: &State, t: Theme) -> El {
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

pub(super) fn llm_provider_row(t: Theme, index: usize, provider: &ProviderForm, selected: bool) -> El {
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

fn llm_detail_actions(t: Theme, index: usize, editing: bool) -> El {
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
    actions.child(
        button(t, ButtonKind::Danger, "Удалить", true, move |s: &mut State| {
            s.llm.pending_delete = Some(DeleteTarget::Provider { index });
        })
        .key("llm-delete-provider-button"),
    )
}

fn llm_detail_fields(
    t: Theme,
    provider: &ProviderForm,
    index: usize,
    editing: bool,
    type_menu_open: bool,
) -> Vec<El> {
    vec![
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
        llm_field(
            t,
            "Base URL",
            &provider.base_url,
            "http://proxy:8003/v1",
            editing,
            move |s: &mut State| &mut s.llm.providers[index].base_url,
        )
        .key("llm-base-url-field"),
        llm_field(
            t,
            "API-ключ",
            &provider.api_key,
            "local или $OPENAI_API_KEY",
            editing,
            move |s: &mut State| &mut s.llm.providers[index].api_key,
        )
        .key("llm-api-key-field"),
        if editing {
            llm_type_picker(t, index, &provider.api, type_menu_open)
        } else {
            llm_type_readonly(t, &provider.api)
        }
        .key("llm-type-block"),
    ]
}

fn llm_models_block(
    s: &State,
    t: Theme,
    provider: &ProviderForm,
    index: usize,
    editing: bool,
) -> Vec<El> {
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
    let mut children = vec![
        el().key("llm-models-separator").w_full().h(1.0).fill(t.separator),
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
        text(url_hint)
            .key("llm-models-url")
            .font(MONO_SMALL)
            .color(t.text_muted)
            .truncate_middle(),
    ];
    if let Some(remote) = llm_remote_card(s, t, provider, index) {
        children.push(remote);
    }
    if provider.models.is_empty() {
        children.push(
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
        children.push(llm_models_table(t, provider, index));
    }
    children
}

pub(super) fn llm_detail_card(s: &State, t: Theme) -> Option<El> {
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
    let actions = llm_detail_actions(t, index, editing);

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
    for child in llm_detail_fields(t, provider, index, editing, type_menu_open) {
        body = body.child(child);
    }
    for child in llm_models_block(s, t, provider, index, editing) {
        body = body.child(child);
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

pub(super) fn llm_type_readonly(t: Theme, api: &str) -> El {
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

pub(super) fn llm_type_picker(t: Theme, index: usize, current: &str, open: bool) -> El {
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
pub(super) fn llm_type_menu(s: &State, t: Theme) -> Option<El> {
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

pub(super) fn llm_type_option(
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

pub(super) fn llm_remote_card(s: &State, t: Theme, provider: &ProviderForm, index: usize) -> Option<El> {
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

pub(super) fn llm_models_table(t: Theme, provider: &ProviderForm, index: usize) -> El {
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

pub(super) fn llm_delete_dialog(s: &State, t: Theme) -> Option<El> {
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
