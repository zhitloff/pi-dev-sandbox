//! Editable provider and model forms backed by the JSON in `models.json`.

use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::transport::models_url;

pub struct ProviderType {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

pub const PROVIDER_TYPES: [ProviderType; 4] = [
    ProviderType {
        id: "openai-completions",
        label: "OpenAI Chat Completions",
        hint: "OpenAI-совместимые серверы: LM Studio, llama.cpp, vLLM, Ollama",
    },
    ProviderType {
        id: "openai-responses",
        label: "OpenAI Responses",
        hint: "OpenAI Responses API и совместимые шлюзы",
    },
    ProviderType {
        id: "anthropic-messages",
        label: "Anthropic Messages",
        hint: "Claude и Anthropic-совместимые API",
    },
    ProviderType {
        id: "google-generative-ai",
        label: "Google Generative AI",
        hint: "Gemini API и совместимые прокси",
    },
];

pub const DEFAULT_PROVIDER_TYPE: &str = "openai-completions";
pub const DEFAULT_CONTEXT_WINDOW: u64 = 128_000;
pub const DEFAULT_MAX_TOKENS: u64 = 16_384;
pub fn provider_type_label(api: &str) -> String {
    let api = api.trim();
    if api.is_empty() {
        return "тип не задан".into();
    }
    PROVIDER_TYPES
        .iter()
        .find(|kind| kind.id == api)
        .map(|kind| kind.label.to_string())
        .unwrap_or_else(|| api.to_string())
}

// ---------------------------------------------------------------------------
// Editable document model

#[derive(Clone, Debug, Default)]
pub enum RemoteModels {
    #[default]
    Idle,
    Loading,
    Loaded(Vec<String>),
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteTarget {
    Provider { index: usize },
    Model { provider: usize, model: usize },
}

pub struct ModelForm {
    pub id: TextEdit,
    pub name: TextEdit,
    pub context_window: TextEdit,
    pub max_tokens: TextEdit,
    /// Original model object from models.json; keeps unknown keys (reasoning, input, cost...).
    extra: Option<Map<String, Value>>,
}

impl ModelForm {
    pub fn from_remote(id: &str) -> Self {
        Self {
            id: TextEdit::new(id.trim()),
            name: TextEdit::new(id.trim()),
            context_window: TextEdit::new(DEFAULT_CONTEXT_WINDOW.to_string()),
            max_tokens: TextEdit::new(DEFAULT_MAX_TOKENS.to_string()),
            extra: None,
        }
    }

    pub fn blank() -> Self {
        Self::from_remote("")
    }

    fn from_value(value: &Value) -> Self {
        let map = value.as_object();
        let text = |key: &str| {
            map.and_then(|m| m.get(key))
                .map(json_text)
                .unwrap_or_default()
        };
        Self {
            id: TextEdit::new(map.and_then(|m| m.get("id")).and_then(Value::as_str).unwrap_or("")),
            name: TextEdit::new(map.and_then(|m| m.get("name")).and_then(Value::as_str).unwrap_or("")),
            context_window: TextEdit::new(text("contextWindow")),
            max_tokens: TextEdit::new(text("maxTokens")),
            extra: map.cloned(),
        }
    }

    pub(super) fn to_value(&self, provider_name: &str) -> Result<Value, String> {
        let id = self.id.text.trim();
        if id.is_empty() {
            return Err(format!("У провайдера «{provider_name}» есть модель без ID."));
        }
        let context = parse_positive(&self.context_window.text, DEFAULT_CONTEXT_WINDOW)
            .ok_or_else(|| format!("Контекст модели «{id}» должен быть положительным числом."))?;
        let max_tokens = parse_positive(&self.max_tokens.text, DEFAULT_MAX_TOKENS)
            .ok_or_else(|| format!("Максимум токенов модели «{id}» должен быть положительным числом."))?;
        let mut object = self.extra.clone().unwrap_or_default();
        object.insert("id".into(), json!(id));
        let name = self.name.text.trim();
        if name.is_empty() {
            object.remove("name");
        } else {
            object.insert("name".into(), json!(name));
        }
        object.insert("contextWindow".into(), json!(context));
        object.insert("maxTokens".into(), json!(max_tokens));
        Ok(Value::Object(object))
    }

    pub(super) fn label(&self) -> String {
        let name = self.name.text.trim();
        if !name.is_empty() {
            name.to_string()
        } else {
            let id = self.id.text.trim();
            if id.is_empty() { "Без имени".into() } else { id.to_string() }
        }
    }
}

fn json_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn parse_positive(text: &str, default: u64) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(default);
    }
    text.parse::<u64>().ok().filter(|value| *value > 0)
}

pub struct ProviderForm {
    pub editing: bool,
    /// Key in the loaded models.json; `None` for a provider that has not been saved yet.
    pub original_key: Option<String>,
    pub id: TextEdit,
    pub name: TextEdit,
    pub base_url: TextEdit,
    pub api_key: TextEdit,
    pub api: String,
    pub models: Vec<ModelForm>,
    pub remote: RemoteModels,
    pub fetch_request: Option<u64>,
}

impl ProviderForm {
    pub fn blank() -> Self {
        Self {
            // A new provider is open for filling right away.
            editing: true,
            original_key: None,
            id: TextEdit::new(""),
            name: TextEdit::new(""),
            base_url: TextEdit::new("http://proxy:8003/v1"),
            api_key: TextEdit::new("local"),
            api: DEFAULT_PROVIDER_TYPE.to_string(),
            models: Vec::new(),
            remote: RemoteModels::Idle,
            fetch_request: None,
        }
    }

    pub(super) fn from_entry(key: &str, value: &Value) -> Self {
        let map = value.as_object();
        let text = |name: &str| {
            map.and_then(|m| m.get(name))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let models = map
            .and_then(|m| m.get("models"))
            .and_then(Value::as_array)
            .map(|items| items.iter().map(ModelForm::from_value).collect())
            .unwrap_or_default();
        Self {
            editing: false,
            original_key: Some(key.to_string()),
            id: TextEdit::new(key),
            name: TextEdit::new(text("name")),
            base_url: TextEdit::new(text("baseUrl")),
            api_key: TextEdit::new(text("apiKey")),
            api: text("api"),
            models,
            remote: RemoteModels::Idle,
            fetch_request: None,
        }
    }

    pub fn label(&self) -> String {
        let name = self.name.text.trim();
        if !name.is_empty() {
            name.to_string()
        } else {
            let id = self.id.text.trim();
            if id.is_empty() { "Новый провайдер".into() } else { id.to_string() }
        }
    }

    pub fn models_url(&self) -> String {
        models_url(&self.base_url.text)
    }

    pub fn has_model(&self, id: &str) -> bool {
        let id = id.trim();
        !id.is_empty() && self.models.iter().any(|model| model.id.text.trim() == id)
    }

    pub fn add_model(&mut self, id: &str) -> bool {
        let id = id.trim();
        if id.is_empty() || self.has_model(id) {
            return false;
        }
        self.models.push(ModelForm::from_remote(id));
        true
    }

    pub fn add_remote_models(&mut self) -> usize {
        let RemoteModels::Loaded(ids) = &self.remote else {
            return 0;
        };
        let ids = ids.clone();
        ids.iter().filter(|id| self.add_model(id)).count()
    }
}
