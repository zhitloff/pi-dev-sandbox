//! Persistent runner settings (`config.txt` in the application data directory).

use std::path::{Path, PathBuf};

use crate::paths::Paths;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Config {
    /// Working directory mounted into `/workspace`; `None` means the default `<data>/workspace`.
    pub workdir: Option<PathBuf>,
    /// Selected browser id (application bundle / desktop file path); `None` means the system browser.
    pub browser: Option<String>,
}

impl Config {
    pub fn parse(text: &str) -> Config {
        let mut cfg = Config::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "workdir" => {
                    cfg.workdir = (!value.is_empty()).then(|| expand_path(value));
                }
                "browser" => {
                    cfg.browser = (!value.is_empty()).then(|| value.to_string());
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn to_text(&self) -> String {
        format!(
            "workdir={}\nbrowser={}\n",
            self.workdir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            self.browser.as_deref().unwrap_or("")
        )
    }

    pub fn load(path: &Path) -> Config {
        std::fs::read_to_string(path)
            .map(|text| Config::parse(&text))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, self.to_text());
    }

    pub fn workdir_or_default(&self, paths: &Paths) -> PathBuf {
        self.workdir
            .clone()
            .unwrap_or_else(|| paths.default_workspace())
    }

    /// Pi Web address published by the `proxy` service on loopback. `?cwd=/workspace` opens
    /// Pi Web directly in the mounted working directory instead of the default `~/pi-cwd`.
    pub fn web_url() -> String {
        format!(
            "http://127.0.0.1:{}/?cwd=/workspace",
            crate::paths::WEB_PORT
        )
    }
}

/// Expands a leading `~` and resolves relative paths against the current directory, so compose
/// always receives an absolute mount path.
pub fn expand_path(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        if let Some(home) = crate::paths::home_dir() {
            return home;
        }
    } else if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = crate::paths::home_dir()
    {
        return home.join(rest);
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&path))
            .unwrap_or(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_workdir_and_browser() {
        let cfg = Config {
            workdir: Some(PathBuf::from("/Users/paul/DEV/AI/pi-dev-sandbox")),
            browser: Some("/Applications/Google Chrome.app".into()),
        };
        assert_eq!(Config::parse(&cfg.to_text()), cfg);
    }

    #[test]
    fn empty_values_mean_defaults() {
        let cfg = Config::parse("workdir=\nbrowser=\n");
        assert_eq!(cfg, Config::default());
        assert!(cfg.workdir_or_default(&Paths::at("/data")).ends_with("workspace"));
    }

    #[test]
    fn unknown_keys_and_garbage_keep_defaults() {
        let cfg = Config::parse("garbage\nworkdir=/tmp/x\n=oops\n");
        assert_eq!(cfg.workdir, Some(PathBuf::from("/tmp/x")));
        assert_eq!(cfg.browser, None);
    }

    #[test]
    fn browser_paths_with_spaces_round_trip() {
        let cfg = Config::parse("browser=/Applications/Brave Browser.app\n");
        assert_eq!(cfg.browser.as_deref(), Some("/Applications/Brave Browser.app"));
    }

    #[test]
    fn tilde_is_expanded() {
        let expanded = expand_path("~/project");
        if let Some(home) = crate::paths::home_dir() {
            assert_eq!(expanded, home.join("project"));
            assert_eq!(expand_path("~"), home);
        }
        assert_eq!(expand_path(" /tmp/a "), PathBuf::from("/tmp/a"));
        let relative = expand_path("some/project");
        assert!(relative.is_absolute());
        assert!(relative.ends_with("some/project"));
    }

    #[test]
    fn save_and_load_use_the_config_file() {
        let dir = std::env::temp_dir().join(format!(
            "pi-dev-sandbox-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.txt");
        let cfg = Config {
            workdir: Some(dir.join("work")),
            browser: Some("/Applications/Safari.app".into()),
        };
        cfg.save(&path);
        assert_eq!(Config::load(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
