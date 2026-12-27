//! LLM providers and models stored in `<data>/pi-agent/models.json`.
//!
//! The file is mounted into `/root/.pi/agent` of the `pi` and `pi-web` containers, and saving it
//! keeps `defaultProvider`/`defaultModel` in the sibling `settings.json` valid. The form model
//! keeps the original JSON objects so unknown provider/model keys (compat, cost, headers, ...)
//! survive edits. Fetching models uses `baseUrl + /models`: first from inside the `proxy`
//! container (where compose names like `proxy` resolve), then from the host (where `proxy`
//! maps to `127.0.0.1`).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use rune::TextEdit;
use serde_json::{Map, Value, json};

use crate::paths::{PROJECT_NAME, augmented_path};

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
const DEFAULT_MODELS_ENDPOINT: &str = "/models";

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
// Models endpoint helpers

/// Joins the provider base URL with the models endpoint (`/models` by default).
pub fn models_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return String::new();
    }
    format!("{base}{DEFAULT_MODELS_ENDPOINT}")
}

/// Rewrites loopback hosts to `host.docker.internal` for requests sent from inside a container.
pub fn container_url(url: &str) -> String {
    rewrite_host(url, |host| {
        matches!(
            host,
            "localhost" | "127.0.0.1" | "0.0.0.0" | "::1" | "[::1]"
        )
        .then_some("host.docker.internal")
    })
}

/// Rewrites compose-only names to host loopback for requests sent from the host process.
pub fn host_url(url: &str) -> String {
    rewrite_host(url, |host| {
        matches!(host, "proxy" | "host.docker.internal" | "0.0.0.0" | "::1" | "[::1]")
            .then_some("127.0.0.1")
    })
}

fn rewrite_host(url: &str, map: impl Fn(&str) -> Option<&'static str>) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    let (host, port) = split_authority(authority);
    let Some(replacement) = map(host) else {
        return url.to_string();
    };
    format!("{scheme}://{replacement}{port}{path}")
}

fn split_authority(authority: &str) -> (&str, &str) {
    // Strip userinfo (`user:pass@host:port`) before splitting host and port.
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, rest)| rest);
    if host_port.starts_with('[') {
        return match host_port.find(']') {
            Some(end) => (&host_port[..=end], &host_port[end + 1..]),
            None => (host_port, ""),
        };
    }
    match host_port.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            (host, &host_port[host.len()..])
        }
        _ => (host_port, ""),
    }
}

/// Parses an OpenAI-style `GET /models` answer (also `{"models": [...]}` and plain arrays).
pub fn parse_models(text: &str) -> Result<Vec<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Сервер вернул пустой ответ.".into());
    }
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("Ответ сервера — не JSON: {error}"))?;
    let mut ids = Vec::new();
    match &value {
        Value::Array(items) => collect_ids(items, &mut ids),
        Value::Object(map) => {
            let items = ["data", "models"]
                .iter()
                .find_map(|key| map.get(*key).and_then(Value::as_array));
            match items {
                Some(items) => collect_ids(items, &mut ids),
                None => collect_ids(std::slice::from_ref(&value), &mut ids),
            }
        }
        _ => return Err("Неожиданный ответ сервера: ожидался список моделей.".into()),
    }
    if ids.is_empty() {
        return Err("Сервер вернул пустой список моделей.".into());
    }
    Ok(ids)
}

fn collect_ids(items: &[Value], ids: &mut Vec<String>) {
    for item in items {
        let id = match item {
            Value::String(id) => Some(id.as_str()),
            Value::Object(node) => node
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| node.get("name").and_then(Value::as_str)),
            _ => None,
        };
        let Some(id) = id.map(str::trim).filter(|id| !id.is_empty()) else {
            continue;
        };
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_string());
        }
    }
}

/// Minimal HTTP GET for `http://` URLs, used when neither docker nor curl is available.
pub fn http_get(url: &str, timeout: Duration) -> Result<String, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "Адрес должен начинаться с http:// или https://".to_string())?;
    if !scheme.eq_ignore_ascii_case("http") {
        return Err("HTTPS-запрос требует curl или Docker".into());
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let (host, port) = split_authority(authority);
    let port = if port.is_empty() {
        80
    } else {
        port.trim_start_matches(':')
            .parse::<u16>()
            .map_err(|_| format!("Некорректный порт в адресе: {authority}"))?
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let target = format!("{host}:{port}");
    let addr = target
        .to_socket_addrs()
        .map_err(|e| format!("Не удалось найти сервер {target}: {e}"))?
        .next()
        .ok_or_else(|| format!("Не удалось найти сервер {target}"))?;
    let mut stream =
        TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("Нет соединения с {target}: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("Не удалось отправить запрос: {e}"))?;
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|e| format!("Не удалось прочитать ответ: {e}"))?;
    let text = String::from_utf8_lossy(&response);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "Сервер вернул некорректный HTTP-ответ.".to_string())?;
    let status = head.lines().next().unwrap_or("").trim();
    let code = status
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    if !(200..300).contains(&code) {
        return Err(format!("Сервер ответил: {status}"));
    }
    let chunked = head.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    if chunked {
        decode_chunked(body)
    } else {
        Ok(body.to_string())
    }
}

fn decode_chunked(mut body: &str) -> Result<String, String> {
    let mut out = String::new();
    loop {
        let Some((size_line, rest)) = body.split_once("\r\n") else {
            return Err("Некорректный chunked-ответ сервера.".into());
        };
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "Некорректный chunked-ответ сервера.".to_string())?;
        if size == 0 {
            return Ok(out);
        }
        if rest.len() < size {
            return Err("Обрезанный chunked-ответ сервера.".into());
        }
        out.push_str(&rest[..size]);
        body = rest[size..].strip_prefix("\r\n").unwrap_or(&rest[size..]);
    }
}

/// Fetches model ids for a provider URL: inside the `proxy` container first, then from the host.
pub fn fetch_models(
    docker: Option<&Path>,
    compose_file: &Path,
    root: &Path,
    url: &str,
) -> Result<Vec<String>, String> {
    let mut errors: Vec<String> = Vec::new();
    if let Some(docker) = docker {
        match fetch_in_container(docker, compose_file, root, &container_url(url)) {
            Ok(ids) => return Ok(ids),
            Err(error) => errors.push(format!("через proxy-контейнер: {error}")),
        }
    }
    let host = host_url(url);
    match fetch_with_curl(&host) {
        Some(Ok(ids)) => return Ok(ids),
        Some(Err(error)) => errors.push(format!("через curl: {error}")),
        None => {}
    }
    match http_get(&host, Duration::from_secs(12)).and_then(|text| parse_models(&text)) {
        Ok(ids) => return Ok(ids),
        Err(error) => errors.push(error),
    }
    Err(errors
        .pop()
        .unwrap_or_else(|| "Не удалось получить список моделей".into()))
}

fn fetch_in_container(
    docker: &Path,
    compose_file: &Path,
    root: &Path,
    url: &str,
) -> Result<Vec<String>, String> {
    let output = Process::new(docker)
        .arg("compose")
        .arg("-f")
        .arg(compose_file)
        .arg("--project-directory")
        .arg(root)
        .arg("-p")
        .arg(PROJECT_NAME)
        .arg("--ansi")
        .arg("never")
        .args(["exec", "-T", "proxy", "wget", "-q", "-T", "25", "-O", "-", url])
        .current_dir(root)
        .env("PATH", augmented_path())
        .env("DOCKER_CLI_HINTS", "false")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("не удалось запустить docker: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("docker compose exec завершился с кодом {}", output.status.code().unwrap_or(-1)));
        return Err(clip_error(&message));
    }
    parse_models(&String::from_utf8_lossy(&output.stdout))
}

fn fetch_with_curl(url: &str) -> Option<Result<Vec<String>, String>> {
    let output = Process::new("curl")
        .args(["-fsS", "--max-time", "25", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let output = match output {
        Ok(output) => output,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => return Some(Err(format!("не удалось запустить curl: {err}"))),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("curl завершился с кодом {}", output.status.code().unwrap_or(-1)));
        return Some(Err(clip_error(&message)));
    }
    Some(parse_models(&String::from_utf8_lossy(&output.stdout)))
}

fn clip_error(message: &str) -> String {
    let message = message.trim();
    if message.starts_with('<') {
        return "сервер вернул HTML-ошибку вместо списка моделей".into();
    }
    const LIMIT: usize = 220;
    if message.chars().count() > LIMIT {
        format!("{}…", message.chars().take(LIMIT).collect::<String>())
    } else {
        message.to_string()
    }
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

    fn to_value(&self, provider_name: &str) -> Result<Value, String> {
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

    fn label(&self) -> String {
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

    fn from_entry(key: &str, value: &Value) -> Self {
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

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_base_url_and_models_endpoint() {
        assert_eq!(models_url("http://proxy:8003/v1"), "http://proxy:8003/v1/models");
        assert_eq!(models_url("http://proxy:8003/v1/"), "http://proxy:8003/v1/models");
        assert_eq!(models_url("  "), "");
    }

    #[test]
    fn rewrites_container_and_host_addresses() {
        assert_eq!(
            container_url("http://localhost:1234/v1/models"),
            "http://host.docker.internal:1234/v1/models"
        );
        assert_eq!(
            container_url("http://127.0.0.1:8000/v1/models"),
            "http://host.docker.internal:8000/v1/models"
        );
        assert_eq!(
            container_url("http://proxy:8003/v1/models"),
            "http://proxy:8003/v1/models"
        );
        assert_eq!(
            host_url("http://proxy:8003/v1/models"),
            "http://127.0.0.1:8003/v1/models"
        );
        assert_eq!(
            host_url("http://host.docker.internal:1234/v1/models"),
            "http://127.0.0.1:1234/v1/models"
        );
        assert_eq!(
            host_url("https://openrouter.ai/api/v1/models"),
            "https://openrouter.ai/api/v1/models"
        );
    }

    #[test]
    fn parses_openai_style_and_plain_model_lists() {
        let openai = r#"{"object":"list","data":[
            {"id":"qwen3.6-35b","object":"model"},
            {"id":"neutrino-2","object":"model"}
        ]}"#;
        assert_eq!(parse_models(openai).unwrap(), ["qwen3.6-35b", "neutrino-2"]);
        assert_eq!(parse_models(r#"["a","b","a"]"#).unwrap(), ["a", "b"]);
        assert_eq!(
            parse_models(r#"{"models":[{"name":"llama3"},{"id":"qwen"}]}"#).unwrap(),
            ["llama3", "qwen"]
        );
        assert!(parse_models("").is_err());
        assert!(parse_models("<html>502</html>").is_err());
        assert!(parse_models(r#"{"data":[]}"#).is_err());
        assert!(parse_models("42").is_err());
    }

    #[test]
    fn http_get_reads_json_and_reports_errors() {
        use std::net::TcpListener;
        use std::thread;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for (index, _) in [0, 1].into_iter().enumerate() {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf);
                    let response = if index == 0 {
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 25\r\n\r\n{\"data\":[{\"id\":\"m1\"}]}"
                    } else {
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"
                    };
                    let _ = stream.write_all(response.as_bytes());
                }
            }
        });
        let ok = http_get(&format!("http://127.0.0.1:{port}/v1/models"), Duration::from_secs(2)).unwrap();
        assert_eq!(parse_models(&ok).unwrap(), ["m1"]);
        let err = http_get(&format!("http://127.0.0.1:{port}/v1/models"), Duration::from_secs(2)).unwrap_err();
        assert!(err.contains("500"), "err: {err}");
    }

    #[test]
    fn fetch_models_from_host_rewrites_proxy_to_loopback() {
        use std::net::TcpListener;
        use std::thread;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let body = r#"{"data":[{"id":"qwen3"},{"id":"llama3"}]}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let url = format!("http://proxy:{port}/v1/models");
        let ids = fetch_models(None, Path::new("/none"), Path::new("/"), &url).unwrap();
        assert_eq!(ids, ["qwen3", "llama3"]);
    }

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
