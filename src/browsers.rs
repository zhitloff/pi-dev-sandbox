//! Detection of browsers installed on the system and launching a URL in the chosen one.

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

use crate::paths;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    /// Stable identifier persisted in `config.txt` (bundle path on macOS, desktop id on Linux).
    pub id: String,
    pub name: String,
    /// Application bundle (macOS) or .desktop file (Linux).
    pub path: PathBuf,
    /// `Exec=` line of a .desktop file (Linux only).
    pub exec: Option<String>,
}

/// Lists installed browsers, most popular first. Never fails: returns an empty list when none found.
pub fn detect() -> Vec<Browser> {
    #[cfg(target_os = "macos")]
    {
        detect_macos()
    }
    #[cfg(target_os = "linux")]
    {
        detect_linux()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Vec::new()
    }
}

/// Opens `url` in `browser`, or in the system default browser when `browser` is `None`.
pub fn open(url: &str, browser: Option<&Browser>) -> Result<(), String> {
    let Some(browser) = browser else {
        return open_system(url);
    };
    #[cfg(target_os = "macos")]
    {
        let out = Process::new("/usr/bin/open")
            .arg("-a")
            .arg(&browser.path)
            .arg(url)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("не удалось запустить open: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let message = if !stderr.is_empty() { stderr } else { stdout };
            Err(if message.is_empty() {
                format!("open завершился с кодом {}", out.status)
            } else {
                message
            })
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(exec) = &browser.exec {
            return launch_desktop_exec(exec, url);
        }
        let out = Process::new("gtk-launch")
            .arg(&browser.id)
            .arg(url)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("не удалось запустить gtk-launch: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = &browser.path;
        open_system(url)
    }
}

/// Opens `url` in the browser the OS considers default.
pub fn open_system(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Process::new("/usr/bin/open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = Process::new("xdg-open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Process::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    return Err("запуск браузера не поддерживается на этой платформе".into());

    let out = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .map_err(|e| format!("не удалось запустить браузер: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let message = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if message.is_empty() {
            format!("браузер завершился с кодом {}", out.status)
        } else {
            message
        })
    }
}

// ---------------------------------------------------------------------------
// macOS: scan .app bundles that handle http/https

#[cfg(target_os = "macos")]
fn detect_macos() -> Vec<Browser> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = paths::home_dir() {
        dirs.push(home.join("Applications"));
    }
    dirs.push(PathBuf::from("/System/Applications"));
    let mut browsers = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut apps: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            })
            .collect();
        apps.sort();
        for app in apps {
            let key = std::fs::canonicalize(&app).unwrap_or_else(|_| app.clone());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            if let Some(browser) = browser_from_app(&app) {
                browsers.push(browser);
            }
        }
    }
    sort_browsers(&mut browsers);
    browsers
}

#[cfg(target_os = "macos")]
fn browser_from_app(app: &Path) -> Option<Browser> {
    let plist = app.join("Contents").join("Info.plist");
    if !plist.is_file() {
        return None;
    }
    let out = Process::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&plist)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    browser_from_info(&info, app)
}

/// Decides whether an app's Info.plist describes a web browser: it must handle http/https and
/// either declare itself a viewer for HTML documents or be a known browser (this rejects apps
/// like VLC or Electron tools that register URL schemes only for their own deep links).
#[cfg(any(target_os = "macos", test))]
fn browser_from_info(info: &serde_json::Value, app: &Path) -> Option<Browser> {
    let url_types = info.get("CFBundleURLTypes").and_then(|v| v.as_array())?;
    let handles_http = url_types.iter().any(|entry| {
        entry
            .get("CFBundleURLSchemes")
            .and_then(|v| v.as_array())
            .is_some_and(|schemes| {
                schemes.iter().filter_map(|s| s.as_str()).any(|scheme| {
                    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
                })
            })
    });
    if !handles_http {
        return None;
    }
    let bundle_id = info
        .get("CFBundleIdentifier")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let name = info
        .get("CFBundleDisplayName")
        .and_then(|v| v.as_str())
        .or_else(|| info.get("CFBundleName").and_then(|v| v.as_str()))
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| app.file_stem().map(|s| s.to_string_lossy().into_owned()))?;
    let html_viewer = info
        .get("CFBundleDocumentTypes")
        .and_then(|v| v.as_array())
        .is_some_and(|types| {
            types.iter().any(|doc| {
                let viewable = doc
                    .get("LSItemContentTypes")
                    .and_then(|v| v.as_array())
                    .is_some_and(|types| {
                        types.iter().filter_map(|t| t.as_str()).any(|t| {
                            t.eq_ignore_ascii_case("public.html")
                                || t.eq_ignore_ascii_case("org.chromium.html")
                        })
                    })
                    || doc
                        .get("CFBundleTypeExtensions")
                        .and_then(|v| v.as_array())
                        .is_some_and(|exts| {
                            exts.iter().filter_map(|e| e.as_str()).any(|e| {
                                e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")
                            })
                        });
                let viewer = doc
                    .get("CFBundleTypeRole")
                    .and_then(|v| v.as_str())
                    .is_none_or(|role| !role.eq_ignore_ascii_case("None"));
                viewable && viewer
            })
        });
    if !(html_viewer || is_known_browser(bundle_id, &name)) {
        return None;
    }
    Some(Browser {
        id: app.to_string_lossy().into_owned(),
        name,
        path: app.to_path_buf(),
        exec: None,
    })
}

// ---------------------------------------------------------------------------
// Linux: .desktop entries that handle x-scheme-handler/http

#[cfg(target_os = "linux")]
fn detect_linux() -> Vec<Browser> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Some(home) = paths::home_dir() {
        dirs.insert(0, home.join(".local").join("share").join("applications"));
        dirs.push(home.join(".local").join("share").join("flatpak").join("exports").join("share").join("applications"));
    }
    let mut browsers = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("desktop"))
            .collect();
        files.sort();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let Some(id) = file.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            if seen.contains(&id) {
                continue;
            }
            let field = |key: &str| -> Option<String> {
                text.lines().find_map(|line| {
                    let (k, v) = line.split_once('=')?;
                    (k.trim() == key).then(|| v.trim().to_string())
                })
            };
            let mime = field("MimeType").unwrap_or_default().to_ascii_lowercase();
            if field("Type").as_deref() != Some("Application")
                || field("NoDisplay").as_deref() == Some("true")
                || !mime.contains("x-scheme-handler/http")
            {
                continue;
            }
            let name = field("Name").unwrap_or_else(|| id.clone());
            if !(mime.contains("text/html") || is_known_browser(&id, &name)) {
                continue;
            }
            seen.push(id.clone());
            browsers.push(Browser {
                id,
                name,
                path: file,
                exec: field("Exec"),
            });
        }
    }
    sort_browsers(&mut browsers);
    browsers
}

#[cfg(target_os = "linux")]
fn launch_desktop_exec(exec: &str, url: &str) -> Result<(), String> {
    let mut tokens = exec.split_whitespace();
    let Some(program) = tokens.next() else {
        return Err("пустая команда Exec в .desktop".into());
    };
    let mut cmd = Process::new(program);
    for token in tokens {
        match token {
            "%u" | "%U" => {
                cmd.arg(url);
            }
            t if t.starts_with('%') => {}
            t => {
                cmd.arg(t);
            }
        }
    }
    if !exec.contains("%u") && !exec.contains("%U") {
        cmd.arg(url);
    }
    let out = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| format!("не удалось запустить браузер: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

// ---------------------------------------------------------------------------
// Shared browser heuristics

fn is_known_browser(bundle_id: &str, name: &str) -> bool {
    const KNOWN_IDS: &[&str] = &[
        "com.apple.safari",
        "com.apple.safaritechnologypreview",
        "com.google.chrome",
        "org.mozilla.firefox",
        "org.mozilla.firefoxdeveloperedition",
        "org.mozilla.nightly",
        "company.thebrowser.browser",
        "company.thebrowser.dia",
        "com.brave.browser",
        "com.microsoft.edgemac",
        "com.operasoftware.opera",
        "com.vivaldi.vivaldi",
        "ru.yandex.desktop.yandex-browser",
        "com.yandex.browser",
        "com.kagi.kagimacos",
        "app.zen-browser.zen",
        "net.imput.helium",
        "ai.perplexity.comet",
        "org.chromium.chromium",
        "org.torproject.torbrowser",
        "io.gitlab.librewolf-community",
        "org.waterfoxproject.waterfox",
    ];
    let id = bundle_id.trim().to_ascii_lowercase();
    if !id.is_empty() && KNOWN_IDS.iter().any(|known| id.starts_with(known)) {
        return true;
    }
    let name = name.trim().to_ascii_lowercase();
    const NAME_HINTS: &[&str] = &[
        "browser",
        "chrome",
        "chromium",
        "firefox",
        "safari",
        "brave",
        "edge",
        "opera",
        "vivaldi",
        "orion",
        "librewolf",
        "waterfox",
        "floorp",
        "duckduckgo",
    ];
    if NAME_HINTS.iter().any(|hint| name.contains(hint)) {
        return true;
    }
    const EXACT_NAMES: &[&str] = &["arc", "dia", "comet", "helium", "zen", "yandex", "min"];
    EXACT_NAMES.iter().any(|known| name == *known)
}

fn browser_rank(name: &str) -> u8 {
    let n = name.to_ascii_lowercase();
    if n.contains("google chrome") || n == "chrome" {
        0
    } else if n.starts_with("safari") {
        1
    } else if n.starts_with("firefox") {
        2
    } else if n == "arc" {
        3
    } else if n.contains("yandex") {
        4
    } else if n.contains("helium") {
        5
    } else if n.contains("brave") {
        6
    } else if n.contains("edge") {
        7
    } else if n.contains("opera") {
        8
    } else if n.contains("vivaldi") {
        9
    } else if n.contains("orion") {
        10
    } else if n.contains("zen") {
        11
    } else if n.contains("comet") {
        12
    } else if n == "dia" {
        13
    } else if n.contains("chromium") {
        14
    } else {
        50
    }
}

fn sort_browsers(browsers: &mut [Browser]) {
    browsers.sort_by(|a, b| {
        browser_rank(&a.name)
            .cmp(&browser_rank(&b.name))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_browsers_and_html_viewers_are_accepted_but_deep_link_apps_are_not() {
        let vlc: serde_json::Value = serde_json::from_str(
            r#"{"CFBundleIdentifier":"org.videolan.vlc","CFBundleName":"VLC","CFBundleURLTypes":[{"CFBundleURLSchemes":["http","https"]}]}"#,
        )
        .unwrap();
        assert!(browser_from_info(&vlc, Path::new("/Applications/VLC.app")).is_none());

        let chrome: serde_json::Value = serde_json::from_str(
            r#"{"CFBundleIdentifier":"com.google.Chrome","CFBundleDisplayName":"Google Chrome","CFBundleURLTypes":[{"CFBundleURLSchemes":["http","https"]}],"CFBundleDocumentTypes":[{"CFBundleTypeRole":"Viewer","LSItemContentTypes":["public.html"]}]}"#,
        )
        .unwrap();
        let browser = browser_from_info(&chrome, Path::new("/Applications/Google Chrome.app")).unwrap();
        assert_eq!(browser.name, "Google Chrome");
        assert_eq!(browser.id, "/Applications/Google Chrome.app");

        let firefox: serde_json::Value = serde_json::from_str(
            r#"{"CFBundleIdentifier":"org.mozilla.firefox","CFBundleName":"Firefox","CFBundleURLTypes":[{"CFBundleURLSchemes":["http","https"]}]}"#,
        )
        .unwrap();
        assert!(browser_from_info(&firefox, Path::new("/Applications/Firefox.app")).is_some());

        let no_http: serde_json::Value = serde_json::from_str(
            r#"{"CFBundleIdentifier":"com.example.app","CFBundleName":"App","CFBundleURLTypes":[{"CFBundleURLSchemes":["myapp"]}]}"#,
        )
        .unwrap();
        assert!(browser_from_info(&no_http, Path::new("/Applications/App.app")).is_none());
    }

    #[test]
    fn sorting_puts_popular_browsers_first() {
        let make = |name: &str| Browser {
            id: name.into(),
            name: name.into(),
            path: PathBuf::from(format!("/Applications/{name}.app")),
            exec: None,
        };
        let mut list = vec![make("Some Browser"), make("Firefox"), make("Yandex"), make("Safari"), make("Google Chrome")];
        sort_browsers(&mut list);
        let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, vec!["Google Chrome", "Safari", "Firefox", "Yandex", "Some Browser"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn detects_installed_macos_browsers() {
        let found = detect();
        // Safari ships with every macOS install; VLC must not be mistaken for a browser.
        assert!(found.iter().any(|b| b.name == "Safari"), "browsers: {found:?}");
        assert!(found.iter().all(|b| b.name != "VLC"), "browsers: {found:?}");
        assert!(found.iter().all(|b| b.path.extension().is_some_and(|e| e == "app")));
    }
}
