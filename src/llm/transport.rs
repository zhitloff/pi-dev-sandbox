//! Models endpoint helpers: URL rewriting, `/models` parsing and the HTTP/docker/curl fetchers.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use serde_json::Value;

use crate::paths::{PROJECT_NAME, augmented_path};

const DEFAULT_MODELS_ENDPOINT: &str = "/models";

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


}
