//! UI state, actions and how worker events update the screen.

use std::path::PathBuf;
use std::time::Duration;

use rune::{LiveRegion, TextEdit, Tx};

use crate::backend::Backend;
use crate::browsers::{self, Browser};
use crate::config::{Config, expand_path};
use crate::paths::Paths;
use crate::protocol::{Command, Event, Snapshot, clip_line};

#[derive(Clone, Debug, PartialEq)]
pub enum Service {
    /// First status check has not arrived yet.
    Unknown,
    Stopped,
    Starting,
    Restarting,
    Running { web_ready: bool },
    Stopping,
    /// The last start/restart/stop operation failed; kept until the next action or a full recovery.
    Failed(String),
    /// Docker or compose cannot report a state (docker missing, daemon not running, ...).
    Unavailable(String),
}

impl Service {
    pub fn is_running(&self) -> bool {
        matches!(self, Service::Running { .. })
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Service::Starting | Service::Restarting | Service::Stopping)
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            Service::Failed(message) | Service::Unavailable(message) => Some(message),
            _ => None,
        }
    }
}

/// Turns a worker snapshot into the screen state.
pub fn service_from_snapshot(snapshot: &Snapshot) -> Service {
    if !snapshot.checked {
        return Service::Unknown;
    }
    if let Some(error) = &snapshot.error {
        return Service::Unavailable(error.clone());
    }
    if snapshot.any_running() {
        return Service::Running {
            web_ready: snapshot.web_ready,
        };
    }
    Service::Stopped
}

/// Sections of the settings screen; the menu sits on the right, the selected section on the left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    Browser,
    Data,
}

pub struct State {
    pub paths: Paths,
    pub config: Config,
    pub workdir_edit: TextEdit,
    pub workdir_invalid: bool,
    /// Working directory the running containers were started with, when known.
    pub applied_workdir: Option<PathBuf>,
    pub service: Service,
    pub snapshot: Snapshot,
    pub browsers: Vec<Browser>,
    pub browsers_loaded: bool,
    pub browsers_scanning: bool,
    pub show_settings: bool,
    pub settings_section: SettingsSection,
    pub logs: Vec<String>,
    pub logs_open: bool,
    pub toast: Option<String>,
    pub toast_until: Option<f64>,
    pub spinner: f32,
    pub backend: Backend,
    pub started: bool,
    /// `None` follows the system appearance; scenes set this for light/dark snapshots.
    pub theme_override: Option<bool>,
}

impl Default for State {
    fn default() -> Self {
        State::with_paths(Paths::detect())
    }
}

impl State {
    pub fn with_paths(paths: Paths) -> State {
        let config = Config::load(&paths.config_file());
        let workdir = config.workdir_or_default(&paths);
        let workdir_edit = TextEdit::new(workdir.display().to_string());
        let backend = Backend::new(paths.clone());
        State {
            paths,
            config,
            workdir_edit,
            workdir_invalid: false,
            applied_workdir: None,
            service: Service::Unknown,
            snapshot: Snapshot::with_names(),
            browsers: Vec::new(),
            browsers_loaded: false,
            browsers_scanning: false,
            show_settings: false,
            settings_section: SettingsSection::default(),
            logs: Vec::new(),
            logs_open: false,
            toast: None,
            toast_until: None,
            spinner: 0.0,
            backend,
            started: false,
            theme_override: None,
        }
    }

    /// Saved, validated working directory (falls back to `<data>/workspace`).
    pub fn effective_workdir(&self) -> PathBuf {
        self.config.workdir_or_default(&self.paths)
    }

    /// True when the user saved a different working directory while containers are running or
    /// starting: it will be mounted only after a restart.
    pub fn pending_workdir_change(&self) -> bool {
        let active = matches!(
            self.service,
            Service::Running { .. } | Service::Starting | Service::Restarting
        );
        active
            && self
                .applied_workdir
                .as_ref()
                .is_some_and(|applied| *applied != self.effective_workdir())
    }

    pub fn is_animating(&self) -> bool {
        self.service.is_busy()
            || self.browsers_scanning
            || matches!(self.service, Service::Running { web_ready: false })
    }

    pub fn selected_browser(&self) -> Option<&Browser> {
        let id = self.config.browser.as_deref()?;
        self.browsers.iter().find(|b| b.id == id)
    }

    /// The browser the "Открыть Pi Web" button will launch (for labels and hints).
    pub fn selected_browser_name(&self) -> String {
        if let Some(browser) = self.selected_browser() {
            return browser.name.clone();
        }
        if self.config.browser.is_some() && self.browsers_loaded {
            "Системный браузер (выбранный не найден)".to_string()
        } else {
            "Системный браузер".to_string()
        }
    }

    /// Saved browser is no longer installed.
    pub fn browser_missing(&self) -> bool {
        self.browsers_loaded && self.config.browser.is_some() && self.selected_browser().is_none()
    }

    // ---- actions -------------------------------------------------------

    pub fn request_bootstrap(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.backend.send(Command::Bootstrap {
            workdir: self.effective_workdir(),
        });
    }

    pub fn request_start(&mut self, tx: &mut Tx) {
        if self.service.is_busy() || self.service.is_running() {
            return;
        }
        let workdir = self.effective_workdir();
        self.applied_workdir = Some(workdir.clone());
        self.service = Service::Starting;
        self.backend.send(Command::Start { workdir });
        tx.announce("Запуск песочницы", LiveRegion::Polite);
    }

    pub fn request_restart(&mut self, tx: &mut Tx) {
        if !self.service.is_running() {
            return;
        }
        let workdir = self.effective_workdir();
        self.applied_workdir = Some(workdir.clone());
        self.service = Service::Restarting;
        self.backend.send(Command::Restart { workdir });
        tx.announce("Перезапуск контейнеров", LiveRegion::Polite);
    }

    pub fn request_stop(&mut self, tx: &mut Tx) {
        if !(self.service.is_running() || self.service.is_busy()) {
            return;
        }
        self.service = Service::Stopping;
        self.backend.send(Command::Stop);
        tx.announce("Остановка песочницы", LiveRegion::Polite);
    }

    pub fn open_docker_desktop(&mut self, tx: &mut Tx) {
        self.backend.send(Command::OpenDocker);
        let now = tx.clock();
        self.show_toast("Запускаем Docker Desktop…", now, tx);
    }

    pub fn refresh_browsers(&mut self, tx: &mut Tx) {
        if self.browsers_scanning {
            return;
        }
        self.browsers_scanning = true;
        self.backend.send(Command::DetectBrowsers);
        tx.announce("Поиск установленных браузеров", LiveRegion::Polite);
    }

    pub fn select_browser(&mut self, id: Option<String>, tx: &mut Tx) {
        if self.config.browser == id {
            return;
        }
        self.config.browser = id;
        self.save_config();
        let name = self.selected_browser_name();
        let now = tx.clock();
        self.show_toast(format!("Браузер: {name}"), now, tx);
        tx.announce(format!("Выбран браузер: {name}"), LiveRegion::Polite);
    }

    /// Opens Pi Web in the selected browser (system default when none is chosen). Falls back to
    /// the system browser when the saved one is no longer installed.
    pub fn open_pi_web(&mut self, tx: &mut Tx) {
        if !matches!(self.service, Service::Running { web_ready: true }) {
            return;
        }
        let url = Config::web_url();
        let selected = self.selected_browser().cloned();
        let fallback_note = self.browser_missing();
        let result = browsers::open(&url, selected.as_ref());
        match result {
            Ok(()) => {
                let name = selected
                    .as_ref()
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| "системном браузере".to_string());
                tx.announce(format!("Открываем Pi Web в {name}"), LiveRegion::Polite);
                if fallback_note {
                    let now = tx.clock();
                    self.show_toast("Выбранный браузер не найден — открыли в системном", now, tx);
                }
            }
            Err(message) => {
                let now = tx.clock();
                self.logs
                    .push(format!("Ошибка: не удалось открыть браузер: {}", clip_line(&message, 160)));
                self.show_toast(
                    format!("Не удалось открыть браузер: {}", clip_line(&message, 90)),
                    now,
                    tx,
                );
            }
        }
    }

    pub fn reveal_workdir(&mut self, tx: &mut Tx) {
        let path = self.effective_workdir();
        if !path.is_dir() {
            let now = tx.clock();
            self.show_toast("Каталог не найден", now, tx);
            return;
        }
        if let Err(err) = rune::open_path(&path) {
            let now = tx.clock();
            self.show_toast(
                format!("Не удалось открыть каталог: {}", clip_line(&err.to_string(), 80)),
                now,
                tx,
            );
        }
    }

    /// Applies a directory chosen in the native folder dialog (or typed by the user).
    pub fn set_workdir(&mut self, path: PathBuf, tx: &mut Tx) {
        if !path.is_dir() {
            self.workdir_invalid = true;
            let now = tx.clock();
            self.show_toast("Каталог не найден", now, tx);
            return;
        }
        self.workdir_invalid = false;
        self.workdir_edit = TextEdit::new(path.display().to_string());
        let stored = (path != self.paths.default_workspace()).then_some(path);
        let changed = self.config.workdir != stored;
        self.config.workdir = stored;
        if changed {
            self.save_config();
        }
        let now = tx.clock();
        if self.pending_workdir_change() {
            self.show_toast("Каталог сохранён — нажмите «Перезапустить», чтобы применить", now, tx);
        } else {
            self.show_toast("Рабочий каталог сохранён", now, tx);
        }
    }

    /// Validates the edited path. A valid directory is saved immediately; an empty field resets
    /// to the default workspace.
    pub fn commit_workdir(&mut self) {
        let text = self.workdir_edit.text.trim().to_string();
        if text.is_empty() {
            self.workdir_invalid = false;
            self.config.workdir = None;
            self.save_config();
            let default = self.paths.default_workspace();
            self.workdir_edit = TextEdit::new(default.display().to_string());
            return;
        }
        let expanded = expand_path(&text);
        if !expanded.is_dir() {
            self.workdir_invalid = true;
            return;
        }
        self.workdir_invalid = false;
        let stored = (expanded != self.paths.default_workspace()).then_some(expanded);
        if self.config.workdir != stored {
            self.config.workdir = stored;
            self.save_config();
        }
    }

    pub fn save_config(&self) {
        self.config.save(&self.paths.config_file());
    }

    pub fn show_toast(&mut self, text: impl Into<String>, now: f64, tx: &mut Tx) {
        let text = text.into();
        self.toast = Some(text);
        self.toast_until = Some(now + 2.4);
        tx.wake_after(Duration::from_millis(2500));
    }

    pub fn shutdown(&self) {
        self.backend.shutdown();
    }

    // ---- worker events -------------------------------------------------

    pub fn apply_event(&mut self, event: Event, now: f64, tx: &mut Tx) {
        match event {
            Event::Log(line) => {
                self.logs.push(line);
                if self.logs.len() > 400 {
                    self.logs.drain(..100);
                }
            }
            Event::Browsers(list) => {
                self.browsers = list;
                self.browsers_loaded = true;
                self.browsers_scanning = false;
            }
            Event::Status(snapshot) => self.apply_status(*snapshot),
            Event::OperationFinished { kind, result } => match result {
                Ok(()) => {
                    self.service = service_from_snapshot(&self.snapshot);
                    if self.service.is_running() && self.applied_workdir.is_none() {
                        self.applied_workdir = Some(self.effective_workdir());
                    }
                    self.show_toast(kind.done_message(), now, tx);
                    tx.announce(kind.done_message(), LiveRegion::Polite);
                }
                Err(message) => {
                    self.service = Service::Failed(message);
                }
            },
        }
    }

    fn apply_status(&mut self, snapshot: Snapshot) {
        self.snapshot = snapshot;
        if self.service.is_busy() {
            return;
        }
        let derived = service_from_snapshot(&self.snapshot);
        match &self.service {
            // A failed operation keeps its message until the sandbox is fully running again or
            // docker itself reports a (new) problem.
            Service::Failed(_) if self.snapshot.error.is_none() => {
                if self.snapshot.all_running() {
                    self.service = derived;
                }
            }
            _ => self.service = derived,
        }
        if self.service.is_running() && self.applied_workdir.is_none() {
            self.applied_workdir = Some(self.effective_workdir());
        }
    }
}

/// Called at the start of every frame; returns false when the window is at rest.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let events = s.backend.drain();
    if !events.is_empty() {
        for event in events {
            s.apply_event(event, now, tx);
        }
        changed = true;
    }
    if let Some(until) = s.toast_until
        && now >= until
    {
        s.toast = None;
        s.toast_until = None;
        changed = true;
    }
    if s.is_animating() {
        s.spinner = ((now * 5.2) as f32) % std::f32::consts::TAU;
        changed = true;
    }
    if changed {
        tx.instant();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot_running(web_ready: bool) -> Snapshot {
        let mut snapshot = Snapshot::with_names();
        snapshot.checked = true;
        snapshot.docker_found = true;
        for service in &mut snapshot.services {
            service.state = "running".into();
        }
        snapshot.web_ready = web_ready;
        snapshot
    }

    #[test]
    fn snapshot_derivation_covers_all_states() {
        assert_eq!(service_from_snapshot(&Snapshot::with_names()), Service::Unknown);

        let mut stopped = Snapshot::with_names();
        stopped.checked = true;
        stopped.docker_found = true;
        assert_eq!(service_from_snapshot(&stopped), Service::Stopped);

        assert_eq!(
            service_from_snapshot(&snapshot_running(false)),
            Service::Running { web_ready: false }
        );

        let mut broken = stopped.clone();
        broken.error = Some("Docker не запущен".into());
        assert_eq!(
            service_from_snapshot(&broken),
            Service::Unavailable("Docker не запущен".into())
        );

        let mut partial = snapshot_running(true);
        partial.services[1].state = "exited".into();
        partial.web_ready = false;
        assert_eq!(
            service_from_snapshot(&partial),
            Service::Running { web_ready: false }
        );
    }
}
