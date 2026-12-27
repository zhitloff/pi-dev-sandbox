//! Messages between the UI thread and the background docker worker, plus parsing helpers.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use crate::browsers::Browser;

/// Compose services in display order.
pub const SERVICES: [&str; 3] = ["pi", "pi-web", "proxy"];
/// The Pi Web service; its container gates the HTTP probe.
pub const WEB_SERVICE: &str = SERVICES[1];

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ServiceState {
    pub name: String,
    /// Compose `State`: "", "running", "exited", "created", "restarting", ...
    pub state: String,
    /// Compose `Health`: "", "healthy", "starting", "unhealthy".
    pub health: String,
    pub image: String,
}

impl ServiceState {
    pub fn empty(name: &str) -> Self {
        ServiceState {
            name: name.to_string(),
            ..Default::default()
        }
    }

    pub fn is_running(&self) -> bool {
        self.state.eq_ignore_ascii_case("running") && !self.health.eq_ignore_ascii_case("unhealthy")
    }

    /// Human status for the service tile.
    pub fn status_label(&self) -> String {
        let state = self.state.to_ascii_lowercase();
        match state.as_str() {
            "" => "нет контейнера".into(),
            "running" => match self.health.to_ascii_lowercase().as_str() {
                "unhealthy" => "нездоров".into(),
                "starting" => "запускается".into(),
                _ => "работает".into(),
            },
            "exited" => "остановлен".into(),
            "created" => "создан".into(),
            "restarting" => "перезапускается".into(),
            "removing" => "удаляется".into(),
            "paused" => "на паузе".into(),
            "dead" => "ошибка".into(),
            other => other.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Snapshot {
    pub checked: bool,
    pub docker_found: bool,
    pub docker_daemon_down: bool,
    pub docker_app: bool,
    /// Docker / compose problem that prevents reading the container state.
    pub error: Option<String>,
    pub services: [ServiceState; 3],
    /// Pi Web answered an HTTP request on 127.0.0.1:30141.
    pub web_ready: bool,
}

impl Snapshot {
    pub fn with_names() -> Snapshot {
        Snapshot {
            services: std::array::from_fn(|i| ServiceState::empty(SERVICES[i])),
            ..Default::default()
        }
    }

    pub fn all_running(&self) -> bool {
        self.services.iter().all(|s| s.is_running())
    }

    pub fn any_running(&self) -> bool {
        self.services.iter().any(|s| s.is_running())
    }

    pub fn stopped_names(&self) -> Vec<&str> {
        self.services
            .iter()
            .filter(|s| !s.is_running())
            .map(|s| s.name.as_str())
            .collect()
    }
}

/// Parses `docker compose ps -a --format json`: newer compose prints one JSON object per line,
/// older versions print a single JSON array. Unknown services are ignored.
pub fn parse_compose_ps(output: &str) -> Result<[ServiceState; 3], String> {
    let trimmed = output.trim();
    let mut services: [ServiceState; 3] = std::array::from_fn(|i| ServiceState::empty(SERVICES[i]));
    if trimmed.is_empty() {
        return Ok(services);
    }
    let mut entries: Vec<serde_json::Value> = Vec::new();
    if trimmed.starts_with('[') {
        let parsed: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| format!("некорректный JSON: {e}"))?;
        if let Some(array) = parsed.as_array() {
            entries.extend(array.iter().cloned());
        }
    } else {
        for line in trimmed.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[')
                && let Ok(serde_json::Value::Array(array)) = serde_json::from_str(line)
            {
                entries.extend(array);
                continue;
            }
            let value: serde_json::Value =
                serde_json::from_str(line).map_err(|e| format!("некорректный JSON: {e}"))?;
            entries.push(value);
        }
    }
    for entry in entries {
        let Some(name) = entry.get("Service").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(index) = SERVICES.iter().position(|s| *s == name) else {
            continue;
        };
        let field = |key: &str| {
            entry
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        };
        services[index].state = field("State");
        services[index].health = field("Health");
        services[index].image = entry
            .get("Image")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
    }
    Ok(services)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpKind {
    Start,
    Restart,
    Stop,
}

impl OpKind {
    /// Short action name for the operation log line.
    pub fn action_label(self) -> &'static str {
        match self {
            OpKind::Start => "запуск",
            OpKind::Restart => "перезапуск контейнеров",
            OpKind::Stop => "остановка",
        }
    }

    pub fn done_message(self) -> &'static str {
        match self {
            OpKind::Start => "Песочница запущена",
            OpKind::Restart => "Контейнеры перезапущены",
            OpKind::Stop => "Песочница остановлена",
        }
    }
}

#[derive(Debug)]
pub enum Command {
    /// Materialize the core, detect browsers and read the initial container state.
    Bootstrap { workdir: PathBuf },
    /// `docker compose up -d --build --remove-orphans`.
    Start { workdir: PathBuf },
    /// `docker compose up -d --force-recreate --remove-orphans` (applies the working directory).
    Restart { workdir: PathBuf },
    /// Cancel a running operation and/or `docker compose down --remove-orphans`.
    Stop,
    /// Re-scan installed browsers.
    DetectBrowsers,
    /// GET `<url>` (provider `baseUrl + /models`) and report model ids back.
    FetchModels { request_id: u64, url: String },
    /// Launch Docker Desktop when the daemon is not running.
    OpenDocker,
    Shutdown { ack: Option<Sender<()>> },
}

#[derive(Clone, Debug)]
pub enum Event {
    Log(String),
    Status(Box<Snapshot>),
    Browsers(Vec<Browser>),
    ModelsFetched { request_id: u64, result: Result<Vec<String>, String> },
    OperationFinished { kind: OpKind, result: Result<(), String> },
}

/// Removes ANSI escape sequences and control characters from child output.
pub fn clean_line(raw: &str) -> String {
    let raw = raw.rsplit('\r').next().unwrap_or(raw);
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{07}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            }
        } else if ch == '\t' {
            out.push(' ');
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Shortens a line for one-line detail labels.
pub fn clip_line(line: &str, max_chars: usize) -> String {
    let mut out: String = line.chars().take(max_chars).collect();
    if line.chars().count() > max_chars {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_newline_delimited_compose_ps() {
        let out = r#"{"Service":"pi","State":"running","Health":"","Image":"pi-sandbox"}
{"Service":"pi-web","State":"running","Health":"","Image":"ghcr.io/agegr/pi-web:latest"}
{"Service":"proxy","State":"running","Health":"","Image":"nginx:alpine"}
"#;
        let services = parse_compose_ps(out).unwrap();
        assert_eq!(services[0].name, "pi");
        assert!(services.iter().all(|s| s.is_running()));
        assert_eq!(services[1].image, "ghcr.io/agegr/pi-web:latest");
    }

    #[test]
    fn parses_json_array_and_ignores_unknown_services() {
        let out = r#"[{"Service":"pi","State":"exited"},{"Service":"other","State":"running"},{"Service":"proxy","State":"created"}]"#;
        let services = parse_compose_ps(out).unwrap();
        assert_eq!(services[0].state, "exited");
        assert!(services[1].state.is_empty());
        assert_eq!(services[2].state, "created");
    }

    #[test]
    fn empty_output_means_no_containers() {
        let services = parse_compose_ps("  \n").unwrap();
        assert!(services.iter().all(|s| s.state.is_empty()));
        assert_eq!(services[0].status_label(), "нет контейнера");
    }

    #[test]
    fn unhealthy_and_starting_health_are_reported() {
        let out = r#"{"Service":"pi","State":"running","Health":"unhealthy"}
{"Service":"pi-web","State":"running","Health":"starting"}"#;
        let services = parse_compose_ps(out).unwrap();
        assert!(!services[0].is_running());
        assert_eq!(services[0].status_label(), "нездоров");
        assert!(services[1].is_running());
        assert_eq!(services[1].status_label(), "запускается");
    }

    #[test]
    fn rejects_broken_json() {
        assert!(parse_compose_ps("{not json").is_err());
    }

    #[test]
    fn snapshot_helpers_describe_partial_state() {
        let mut snapshot = Snapshot::with_names();
        assert!(!snapshot.any_running());
        assert_eq!(snapshot.stopped_names(), vec!["pi", "pi-web", "proxy"]);
        snapshot.services[0].state = "running".into();
        snapshot.services[2].state = "running".into();
        assert!(snapshot.any_running());
        assert!(!snapshot.all_running());
        assert_eq!(snapshot.stopped_names(), vec!["pi-web"]);
    }

    #[test]
    fn cleans_ansi_and_carriage_returns() {
        let raw = "\u{1b}[32mhello\u{1b}[0m\rworld";
        assert_eq!(clean_line(raw), "world");
        assert_eq!(clean_line("  plain text  "), "plain text");
        assert_eq!(clip_line("abcdef", 4), "abcd…");
    }
}
