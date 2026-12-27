//! The LLM settings page: loads `models.json` into forms, validates and saves them back.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::form::{DeleteTarget, ModelForm, ProviderForm, RemoteModels};

pub struct LlmPage {
    pub providers: Vec<ProviderForm>,
    pub selected: usize,
    /// Parsed models.json without the managed provider updates; preserves top-level extra keys.
    document: Option<Value>,
    pub load_error: Option<String>,
    pub error: Option<String>,
    pub pending_delete: Option<DeleteTarget>,
    /// Provider index whose API-type dropdown is open (rendered at the window root).
    pub type_menu_open: Option<usize>,
    pub next_request: u64,
}

impl LlmPage {
    pub fn load(agent_dir: &Path) -> Self {
        let path = agent_dir.join("models.json");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                crate::core::MODELS_JSON.to_string()
            }
            Err(err) => {
                return Self {
                    providers: Vec::new(),
                    selected: 0,
                    document: None,
                    load_error: Some(format!("не удалось прочитать {}: {err}", path.display())),
                    error: None,
                    pending_delete: None,
                    type_menu_open: None,
                    next_request: 0,
                };
            }
        };
        match Self::parse(&text) {
            Ok(page) => page,
            Err(err) => Self {
                providers: Vec::new(),
                selected: 0,
                document: None,
                load_error: Some(err),
                error: None,
                pending_delete: None,
                type_menu_open: None,
                next_request: 0,
            },
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(text).map_err(|err| format!("models.json — некорректный JSON: {err}"))?;
        let Some(root) = value.as_object() else {
            return Err("models.json должен содержать JSON-объект.".into());
        };
        let providers = match root.get("providers") {
            Some(Value::Object(map)) => map
                .iter()
                .map(|(key, value)| ProviderForm::from_entry(key, value))
                .collect(),
            Some(_) => return Err("Поле providers в models.json должно быть объектом.".into()),
            None => Vec::new(),
        };
        Ok(Self {
            providers,
            selected: 0,
            document: Some(value),
            load_error: None,
            error: None,
            pending_delete: None,
            type_menu_open: None,
            next_request: 0,
        })
    }

    pub fn add_provider(&mut self) {
        self.providers.push(ProviderForm::blank());
        self.selected = self.providers.len() - 1;
        self.pending_delete = None;
        self.type_menu_open = None;
        self.error = None;
    }

    /// Cancels editing: removes an unsaved provider or restores the saved one from the document.
    pub fn cancel_edit(&mut self, index: usize) {
        self.type_menu_open = None;
        let Some(provider) = self.providers.get(index) else {
            return;
        };
        if provider.original_key.is_none() {
            self.providers.remove(index);
            self.selected = self.selected.min(self.providers.len().saturating_sub(1));
            return;
        }
        let key = provider.original_key.clone().unwrap_or_default();
        let original = self
            .document
            .as_ref()
            .and_then(|doc| doc.get("providers"))
            .and_then(|providers| providers.get(&key))
            .cloned();
        if let Some(original) = original {
            self.providers[index] = ProviderForm::from_entry(&key, &original);
        } else if let Some(provider) = self.providers.get_mut(index) {
            provider.editing = false;
        }
        self.error = None;
    }

    fn build_document(&self) -> Result<Value, String> {
        let mut root = match &self.document {
            Some(Value::Object(map)) => map.clone(),
            _ => {
                let mut map = Map::new();
                map.insert(
                    "$schema".into(),
                    json!("https://pi.dev/schemas/models.schema.json"),
                );
                map
            }
        };
        let mut providers = Map::new();
        for provider in &self.providers {
            let id = provider.id.text.trim();
            if id.is_empty() {
                return Err("Укажите ID (ключ) провайдера.".into());
            }
            if providers.contains_key(id) {
                return Err(format!("Провайдер с ID «{id}» уже есть."));
            }
            let base_url = provider.base_url.text.trim();
            if base_url.is_empty() {
                return Err(format!("Укажите Base URL провайдера «{id}»."));
            }
            let api = provider.api.trim();
            if api.is_empty() {
                return Err(format!("Выберите тип провайдера «{id}»."));
            }
            let mut object = provider
                .original_key
                .as_deref()
                .and_then(|key| {
                    self.document
                        .as_ref()
                        .and_then(|doc| doc.get("providers"))
                        .and_then(|map| map.get(key))
                })
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let name = provider.name.text.trim();
            object.insert(
                "name".into(),
                json!(if name.is_empty() { id } else { name }),
            );
            object.insert("baseUrl".into(), json!(base_url));
            object.insert("api".into(), json!(api));
            let api_key = provider.api_key.text.trim();
            if api_key.is_empty() {
                object.remove("apiKey");
            } else {
                object.insert("apiKey".into(), json!(api_key));
            }
            let mut models = Vec::new();
            for (model_index, model) in provider.models.iter().enumerate() {
                let value = model.to_value(id)?;
                let model_id = value
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                for earlier in &provider.models[..model_index] {
                    if earlier.id.text.trim() == model_id {
                        return Err(format!(
                            "У провайдера «{id}» модель «{model_id}» указана дважды."
                        ));
                    }
                }
                models.push(value);
            }
            object.insert("models".into(), Value::Array(models));
            providers.insert(id.to_string(), Value::Object(object));
        }
        root.insert("providers".into(), Value::Object(providers));
        Ok(Value::Object(root))
    }

    /// Saves the forms to `path` (usually `<data>/pi-agent/models.json`).
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        let document = self.build_document()?;
        let mut text = serde_json::to_string_pretty(&document)
            .map_err(|err| format!("не удалось сериализовать models.json: {err}"))?;
        text.push('\n');
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("не удалось создать {}: {err}", parent.display()))?;
        }
        std::fs::write(path, text)
            .map_err(|err| format!("не удалось записать {}: {err}", path.display()))?;
        reconcile_settings(path, &document);
        for provider in &mut self.providers {
            let key = provider.id.text.trim().to_string();
            provider.original_key = Some(key);
            provider.editing = false;
            provider.remote = RemoteModels::Idle;
            provider.fetch_request = None;
        }
        self.document = Some(document);
        self.error = None;
        self.type_menu_open = None;
        Ok(())
    }

    /// Deletes a provider (after confirmation) and saves the document immediately.
    pub fn delete_provider(&mut self, index: usize, path: &Path) -> Result<(), String> {
        if index >= self.providers.len() {
            return Ok(());
        }
        let previous_selected = self.selected;
        let removed = self.providers.remove(index);
        let next_selected = if previous_selected > index {
            previous_selected - 1
        } else {
            previous_selected
        };
        self.selected = next_selected.min(self.providers.len().saturating_sub(1));
        if removed.original_key.is_none() {
            // An unsaved provider never reached the file.
            self.error = None;
            return Ok(());
        }
        if let Err(err) = self.save_to(path) {
            self.providers.insert(index, removed);
            self.selected = previous_selected;
            self.error = Some(err.clone());
            return Err(err);
        }
        self.error = None;
        Ok(())
    }

    /// Removes a model after the deletion dialog was confirmed (saved with the next "Сохранить").
    pub fn remove_model(&mut self, provider: usize, model: usize) {
        if let Some(form) = self.providers.get_mut(provider)
            && model < form.models.len()
        {
            form.models.remove(model);
        }
    }

    pub fn provider_label(&self, index: usize) -> String {
        self.providers
            .get(index)
            .map(ProviderForm::label)
            .unwrap_or_else(|| "Без имени".into())
    }

    pub fn model_label(&self, provider: usize, model: usize) -> String {
        self.providers
            .get(provider)
            .and_then(|form| form.models.get(model))
            .map(ModelForm::label)
            .unwrap_or_else(|| "Без имени".into())
    }
}

fn provider_model_ids(provider: &Value) -> Vec<&str> {
    provider
        .get("models")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|model| model.get("id").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

/// Keeps `settings.json` in sync with the saved providers: Pi resolves the model through
/// `defaultProvider`, so renaming or deleting the provider key would otherwise make the
/// selected model unavailable. Best effort: missing or invalid settings are left untouched.
fn reconcile_settings(models_path: &Path, document: &Value) {
    let Some(settings_path) = models_path.parent().map(|dir| dir.join("settings.json")) else {
        return;
    };
    let Ok(existing) = std::fs::read_to_string(&settings_path) else {
        return;
    };
    let Ok(mut settings) = serde_json::from_str::<Value>(&existing) else {
        return;
    };
    let Some(settings_map) = settings.as_object_mut() else {
        return;
    };
    let Some(providers) = document.get("providers").and_then(Value::as_object) else {
        return;
    };
    let Some(first_key) = providers.keys().next() else {
        return;
    };
    let current_provider = settings_map
        .get("defaultProvider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let current_model = settings_map
        .get("defaultModel")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let provider_has_model = |key: &str, model: &str| {
        providers
            .get(key)
            .is_some_and(|provider| provider_model_ids(provider).contains(&model))
    };
    let provider = if providers.contains_key(&current_provider)
        && (current_model.is_empty() || provider_has_model(&current_provider, &current_model))
    {
        current_provider.clone()
    } else if let Some((key, _)) = providers
        .iter()
        .find(|(_, provider)| !current_model.is_empty() && provider_model_ids(provider).contains(&current_model.as_str()))
    {
        key.clone()
    } else if providers.contains_key(&current_provider) {
        current_provider.clone()
    } else {
        first_key.clone()
    };
    let provider_models = providers
        .get(&provider)
        .map(provider_model_ids)
        .unwrap_or_default();
    let model = if provider_models.contains(&current_model.as_str()) {
        current_model.clone()
    } else {
        provider_models.first().copied().unwrap_or("").to_string()
    };
    if provider != current_provider {
        settings_map.insert("defaultProvider".into(), json!(provider));
    }
    if !model.is_empty() && model != current_model {
        settings_map.insert("defaultModel".into(), json!(model));
    }
    let Ok(mut text) = serde_json::to_string_pretty(&settings) else {
        return;
    };
    text.push('\n');
    if text != existing {
        let _ = std::fs::write(&settings_path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;
    use crate::llm::DEFAULT_CONTEXT_WINDOW;
    use crate::llm::{ModelForm, ProviderForm};

    #[test]
    fn loads_embedded_default_and_round_trips_with_extra_fields() {
        let dir = std::env::temp_dir().join(format!(
            "pi-sandbox-models-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut page = LlmPage::load(&dir);
        assert!(page.load_error.is_none());
        assert_eq!(page.providers.len(), 1);
        let local = &page.providers[0];
        assert_eq!(local.id.text, "local-llm");
        assert_eq!(local.base_url.text, "http://proxy:8008/v1");
        assert_eq!(local.api, "openai-completions");
        assert_eq!(local.models.len(), 1);
        assert_eq!(local.models[0].id.text, "neutrino-2");

        // Add a provider with an unknown field and a fetched model.
        let mut added = ProviderForm::blank();
        added.id = TextEdit::new("lmstudio");
        added.name = TextEdit::new("LM Studio");
        added.base_url = TextEdit::new("http://proxy:1234/v1");
        added.api = "anthropic-messages".into();
        added.api_key = TextEdit::new("");
        assert!(added.add_model("qwen3"));
        page.providers.push(added);
        page.providers[0].name = TextEdit::new("Neutrino Local");
        let path = dir.join("pi-agent").join("models.json");
        page.save_to(&path).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["providers"]["local-llm"]["name"], "Neutrino Local");
        assert_eq!(value["providers"]["local-llm"]["apiKey"], "local");
        assert_eq!(
            value["providers"]["local-llm"]["models"][0]["contextWindow"],
            131072
        );
        assert_eq!(value["providers"]["lmstudio"]["api"], "anthropic-messages");
        assert!(value["providers"]["lmstudio"].get("apiKey").is_none());
        assert_eq!(
            value["providers"]["lmstudio"]["models"][0]["id"],
            "qwen3"
        );
        assert_eq!(
            value["providers"]["lmstudio"]["models"][0]["contextWindow"],
            DEFAULT_CONTEXT_WINDOW
        );

        // Reload sees both providers in view mode.
        let mut reloaded = LlmPage::parse(&text).unwrap();
        assert_eq!(reloaded.providers.len(), 2);
        assert!(reloaded.providers.iter().all(|provider| !provider.editing));

        // Providers are listed alphabetically: [lmstudio, local-llm].
        assert_eq!(reloaded.providers[0].id.text, "lmstudio");
        // Delete a provider persists immediately.
        reloaded.delete_provider(0, &path).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(after["providers"].get("lmstudio").is_none());
        assert!(after["providers"].get("local-llm").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn saving_models_keeps_settings_default_provider_valid() {
        let dir = std::env::temp_dir().join(format!(
            "pi-sandbox-settings-sync-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let agent = dir.join("pi-agent");
        std::fs::create_dir_all(&agent).unwrap();
        let models_path = agent.join("models.json");
        let settings_path = agent.join("settings.json");
        std::fs::write(
            &models_path,
            r#"{"providers":{"local-llm":{"name":"Neutrino","baseUrl":"http://proxy:8008/v1","api":"openai-completions","models":[{"id":"neutrino-2"}]}}}"#,
        )
        .unwrap();
        std::fs::write(
            &settings_path,
            r#"{"defaultProvider":"local-llm","defaultModel":"neutrino-2","theme":"dark"}"#,
        )
        .unwrap();

        // Renaming the provider key updates defaultProvider but keeps other settings.
        let mut page = LlmPage::load(&agent);
        page.providers[0].id = TextEdit::new("Neutrino");
        page.save_to(&models_path).unwrap();
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
        assert_eq!(settings["defaultProvider"], "Neutrino");
        assert_eq!(settings["defaultModel"], "neutrino-2");
        assert_eq!(settings["theme"], "dark");

        // A model removed from the default provider falls back to a remaining model.
        page.providers[0].models[0].id = TextEdit::new("neutrino-3");
        page.save_to(&models_path).unwrap();
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
        assert_eq!(settings["defaultProvider"], "Neutrino");
        assert_eq!(settings["defaultModel"], "neutrino-3");

        // Deleting the default provider switches to the first remaining provider.
        page.add_provider();
        let extra = page.providers.last_mut().unwrap();
        extra.id = TextEdit::new("other");
        extra.base_url = TextEdit::new("http://proxy:8003/v1");
        extra.add_model("model-x");
        page.save_to(&models_path).unwrap();
        let index = page
            .providers
            .iter()
            .position(|provider| provider.id.text.trim() == "Neutrino")
            .unwrap();
        page.delete_provider(index, &models_path).unwrap();
        let settings: Value = serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
        assert_eq!(settings["defaultProvider"], "other");
        assert_eq!(settings["defaultModel"], "model-x");
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn validation_catches_duplicates_and_bad_numbers() {
        let mut page = LlmPage::parse(
            r#"{"providers":{"a":{"baseUrl":"http://proxy:1/v1","api":"openai-completions","models":[]}}}"#,
        )
        .unwrap();
        page.add_provider();
        page.providers[1].id = TextEdit::new("a");
        page.providers[1].base_url = TextEdit::new("http://proxy:2/v1");
        let err = page.build_document().unwrap_err();
        assert!(err.contains("уже есть"), "err: {err}");

        page.providers[1].id = TextEdit::new("b");
        page.providers[1].models.push(ModelForm::blank());
        let err = page.build_document().unwrap_err();
        assert!(err.contains("без ID"), "err: {err}");

        page.providers[1].models[0].id = TextEdit::new("m");
        page.providers[1].models[0].context_window = TextEdit::new("abc");
        let err = page.build_document().unwrap_err();
        assert!(err.contains("Контекст"), "err: {err}");

        page.providers[1].models[0].context_window = TextEdit::new("64000");
        let doc = page.build_document().unwrap();
        assert_eq!(doc["providers"]["b"]["models"][0]["contextWindow"], 64000);
        assert_eq!(doc["providers"]["a"]["api"], "openai-completions");
    }


    #[test]
    fn cancel_edit_removes_new_and_restores_saved_provider() {
        let mut page = LlmPage::parse(
            r#"{"providers":{"a":{"name":"A","baseUrl":"http://proxy:1/v1","api":"openai-completions","models":[]}}}"#,
        )
        .unwrap();
        page.providers[0].editing = true;
        page.providers[0].name = TextEdit::new("Changed");
        page.cancel_edit(0);
        assert_eq!(page.providers[0].name.text, "A");
        assert!(!page.providers[0].editing);

        page.add_provider();
        assert_eq!(page.providers.len(), 2);
        page.cancel_edit(1);
        assert_eq!(page.providers.len(), 1);
        assert_eq!(page.selected, 0);
    }

}
