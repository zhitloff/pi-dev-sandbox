//! Where the runner keeps its data and how it finds the `docker` CLI.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Overrides the application data directory (tests, portable installs).
pub const DATA_ENV: &str = "PI_DEV_SANDBOX_DATA_DIR";
/// Overrides the `docker` executable (used by tests with a fake compose CLI).
pub const DOCKER_ENV: &str = "PI_DEV_SANDBOX_DOCKER";
/// Compose project name; containers are named `pi-dev-sandbox-<service>-1`.
pub const PROJECT_NAME: &str = "pi-dev-sandbox";
/// Host port published by the `proxy` service for Pi Web.
pub const WEB_PORT: u16 = 30141;

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// `PI_DEV_SANDBOX_DATA_DIR` overrides the location; otherwise a per-user data directory.
    pub fn detect() -> Paths {
        if let Ok(dir) = std::env::var(DATA_ENV) {
            let dir = dir.trim();
            if !dir.is_empty() {
                return Paths {
                    root: PathBuf::from(dir),
                };
            }
        }
        Paths {
            root: platform_data_dir().join("pi-dev-sandbox"),
        }
    }

    #[cfg(test)]
    pub fn at(root: impl Into<PathBuf>) -> Paths {
        Paths { root: root.into() }
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.txt")
    }

    /// Materialized copy of the pi.dev core (Dockerfile.pi, compose template, nginx, pi-agent defaults).
    pub fn core_dir(&self) -> PathBuf {
        self.root.join("core")
    }

    /// Persistent Pi / Pi Web state mounted into `/root/.pi/agent`.
    pub fn pi_agent_dir(&self) -> PathBuf {
        self.root.join("pi-agent")
    }

    /// Working directory used until the user picks their own.
    pub fn default_workspace(&self) -> PathBuf {
        self.root.join("workspace")
    }

    /// Runtime compose file generated from the core template with absolute paths.
    pub fn compose_file(&self) -> PathBuf {
        self.root.join("docker-compose.yaml")
    }

    /// `.env` next to the runtime compose file; holds `WORKSPACE` mounted into `/workspace`.
    pub fn env_file(&self) -> PathBuf {
        self.root.join(".env")
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

#[cfg(target_os = "macos")]
fn platform_data_dir() -> PathBuf {
    home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library")
        .join("Application Support")
}

#[cfg(target_os = "windows")]
fn platform_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().unwrap_or_else(|| PathBuf::from(".")).join("AppData").join("Roaming"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_data_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let xdg = PathBuf::from(xdg);
        if xdg.is_absolute() {
            return xdg;
        }
    }
    home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local")
        .join("share")
}

/// Extra directories a GUI-launched app should search for `docker` in addition to `PATH`.
fn extra_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ];
    if let Some(home) = home_dir() {
        dirs.push(home.join(".docker").join("bin"));
    }
    if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/Applications/Docker.app/Contents/Resources/bin"));
    }
    dirs
}

/// `PATH` for docker child processes: the app's own `PATH` plus common install locations.
pub fn augmented_path() -> OsString {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.extend(extra_bin_dirs());
    let mut unique: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        if !dir.as_os_str().is_empty() && !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    std::env::join_paths(unique).unwrap_or_default()
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Locates the docker CLI even when the app was started from Finder with a minimal `PATH`.
pub fn find_docker() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var(DOCKER_ENV) {
        let explicit = explicit.trim();
        if !explicit.is_empty() {
            let candidate = PathBuf::from(explicit);
            return is_executable_file(&candidate).then_some(candidate);
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.extend(extra_bin_dirs());
    let names: &[&str] = if cfg!(windows) { &["docker.exe", "docker"] } else { &["docker"] };
    for dir in dirs {
        for name in names {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Docker Desktop bundle on macOS, when installed.
pub fn docker_app_path() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from("/Applications/Docker.app")];
    if let Some(home) = home_dir() {
        candidates.push(home.join("Applications").join("Docker.app"));
    }
    candidates.into_iter().find(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_paths_live_under_the_root() {
        let paths = Paths::at("/tmp/pi-dev-sandbox-test");
        assert_eq!(paths.config_file(), PathBuf::from("/tmp/pi-dev-sandbox-test/config.txt"));
        assert_eq!(paths.core_dir(), PathBuf::from("/tmp/pi-dev-sandbox-test/core"));
        assert_eq!(paths.pi_agent_dir(), PathBuf::from("/tmp/pi-dev-sandbox-test/pi-agent"));
        assert_eq!(paths.default_workspace(), PathBuf::from("/tmp/pi-dev-sandbox-test/workspace"));
        assert_eq!(paths.compose_file(), PathBuf::from("/tmp/pi-dev-sandbox-test/docker-compose.yaml"));
        assert_eq!(paths.env_file(), PathBuf::from("/tmp/pi-dev-sandbox-test/.env"));
    }

    #[test]
    fn augmented_path_contains_common_docker_locations() {
        let joined = augmented_path().to_string_lossy().into_owned();
        assert!(joined.split(':').any(|d| d == "/usr/local/bin"));
        #[cfg(target_os = "macos")]
        assert!(joined.contains("/Applications/Docker.app/Contents/Resources/bin"));
    }
}
