//! UI state, actions and how worker events update the screen.

use std::path::PathBuf;
use std::time::Duration;

use rune::{LiveRegion, TextEdit, Tx};

use crate::backend::Backend;
use crate::browsers::{self, Browser};
use crate::config::{Config, expand_path};
use crate::llm::{DeleteTarget, LlmPage, RemoteModels};
use crate::paths::Paths;
use crate::protocol::{Command, Event, OpKind, Snapshot, clip_line};
use crate::proxy::{ProxyPage, nginx_conf_path};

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

/// Sections of the settings screen; the menu sits on the left, the selected section on the right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    Browser,
    Llm,
    Proxy,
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
    /// LLM providers and models from `<data>/pi-agent/models.json`.
    pub llm: LlmPage,
    /// `models.json` was saved after the running containers started; they need a restart.
    pub llm_config_changed: bool,
    /// nginx servers and locations from `<data>/core/nginx-proxy.conf`.
    pub proxy: ProxyPage,
    /// `nginx-proxy.conf` was saved after the running containers started; they need a restart.
    pub nginx_config_changed: bool,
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
        let llm = LlmPage::load(&paths.pi_agent_dir());
        let mut proxy = ProxyPage::default();
        proxy.load(&paths);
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
            llm,
            llm_config_changed: false,
            proxy,
            nginx_config_changed: false,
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

    /// True when the running sandbox uses an older configuration than the one saved in the
    /// app (LLM settings, nginx routes or the working directory): a restart is needed to apply it.
    pub fn restart_required(&self) -> bool {
        self.service.is_running()
            && (self.llm_config_changed
                || self.nginx_config_changed
                || self.pending_workdir_change())
    }

    fn note_llm_config_saved(&mut self) {
        if self.service.is_running() {
            self.llm_config_changed = true;
        }
    }

    fn note_nginx_config_saved(&mut self) {
        if self.service.is_running() {
            self.nginx_config_changed = true;
        }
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

    /// The `pi` container (CLI agent) is running and can be attached from a terminal.
    pub fn pi_running(&self) -> bool {
        self.service.is_running()
            && self
                .snapshot
                .services
                .iter()
                .any(|svc| svc.name == "pi" && svc.is_running())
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
        self.begin_operation(OpKind::Start, tx);
    }

    pub fn request_restart(&mut self, tx: &mut Tx) {
        if !self.service.is_running() {
            return;
        }
        self.begin_operation(OpKind::Restart, tx);
    }

    /// Marks the working directory as applied, switches to the busy state and sends the command.
    fn begin_operation(&mut self, kind: OpKind, tx: &mut Tx) {
        let workdir = self.effective_workdir();
        self.applied_workdir = Some(workdir.clone());
        self.llm_config_changed = false;
        self.nginx_config_changed = false;
        let (command, service, announce) = match kind {
            OpKind::Start => (
                Command::Start { workdir },
                Service::Starting,
                "Запуск песочницы",
            ),
            OpKind::Restart => (
                Command::Restart { workdir },
                Service::Restarting,
                "Перезапуск контейнеров",
            ),
            OpKind::Stop => return,
        };
        self.service = service;
        self.backend.send(command);
        tx.announce(announce, LiveRegion::Polite);
    }

    pub fn request_stop(&mut self, tx: &mut Tx) {
        if !(self.service.is_running() || self.service.is_busy()) {
            return;
        }
        self.llm_config_changed = false;
        self.nginx_config_changed = false;
        self.service = Service::Stopping;
        self.backend.send(Command::Stop);
        tx.announce("Остановка песочницы", LiveRegion::Polite);
    }

    pub fn open_docker_desktop(&mut self, tx: &mut Tx) {
        self.backend.send(Command::OpenDocker);
        self.toast_now("Запускаем Docker Desktop…", tx);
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
        self.toast_now(format!("Браузер: {name}"), tx);
        tx.announce(format!("Выбран браузер: {name}"), LiveRegion::Polite);
    }

    pub fn models_file(&self) -> PathBuf {
        self.paths.pi_agent_dir().join("models.json")
    }

    pub fn add_llm_provider(&mut self) {
        self.llm.add_provider();
        self.settings_section = SettingsSection::Llm;
    }

    pub fn select_llm_provider(&mut self, index: usize) {
        if index < self.llm.providers.len() {
            self.llm.selected = index;
            self.llm.type_menu_open = None;
            self.llm.error = None;
        }
    }

    pub fn save_llm_settings(&mut self, tx: &mut Tx) {
        let path = self.models_file();
        match self.llm.save_to(&path) {
            Ok(()) => {
                self.note_llm_config_saved();
                self.logs.push(format!(
                    "Настройки LLM сохранены: {} (провайдеров: {})",
                    path.display(),
                    self.llm.providers.len()
                ));
                self.toast_now("Настройки LLM сохранены", tx);
                tx.announce("Настройки LLM сохранены", LiveRegion::Polite);
            }
            Err(message) => {
                self.llm.error = Some(message.clone());
                self.report_error(
                    format!("Ошибка: не удалось сохранить LLM: {message}"),
                    format!("Не удалось сохранить: {}", clip_line(&message, 80)),
                    tx,
                );
            }
        }
    }

    /// Asks the worker to GET `baseUrl + /models` for the provider at `index`.
    pub fn fetch_llm_models(&mut self, index: usize, tx: &mut Tx) {
        let Some(provider) = self.llm.providers.get(index) else {
            return;
        };
        if matches!(provider.remote, RemoteModels::Loading) {
            return;
        }
        let url = provider.models_url();
        if url.is_empty() {
            self.toast_now("Сначала укажите Base URL провайдера", tx);
            return;
        }
        self.llm.next_request += 1;
        let request_id = self.llm.next_request;
        if let Some(provider) = self.llm.providers.get_mut(index) {
            provider.remote = RemoteModels::Loading;
            provider.fetch_request = Some(request_id);
        }
        self.llm.error = None;
        self.logs.push(format!("Запрос списка моделей: {url}"));
        self.backend.send(Command::FetchModels { request_id, url });
        tx.announce("Запрашиваем список моделей", LiveRegion::Polite);
    }

    /// Applies the deletion confirmed in the LLM dialog: providers are removed from
    /// `models.json` immediately, models are removed from the form and saved with "Сохранить".
    pub fn confirm_llm_delete(&mut self, tx: &mut Tx) {
        let Some(target) = self.llm.pending_delete.take() else {
            return;
        };
        match target {
            DeleteTarget::Provider { index } => {
                let path = self.models_file();
                let name = self.llm.provider_label(index);
                match self.llm.delete_provider(index, &path) {
                    Ok(()) => {
                        self.note_llm_config_saved();
                        self.logs.push(format!("LLM-провайдер удалён: {name}"));
                        self.toast_now(format!("Провайдер удалён: {name}"), tx);
                    }
                    Err(message) => {
                        self.report_error(
                            format!("Ошибка: не удалось удалить LLM-провайдера: {message}"),
                            format!("Не удалось удалить: {}", clip_line(&message, 80)),
                            tx,
                        );
                    }
                }
            }
            DeleteTarget::Model { provider, model } => {
                let name = self.llm.model_label(provider, model);
                self.llm.remove_model(provider, model);
                self.toast_now(
                    format!("Модель удалена: {name} — сохраните изменения"),
                    tx,
                );
            }
        }
    }

    pub fn proxy_conf_path(&self) -> PathBuf {
        nginx_conf_path(&self.paths)
    }

    /// Saves the nginx form/raw editor into `<data>/core/nginx-proxy.conf`.
    pub fn save_proxy_settings(&mut self, tx: &mut Tx) {
        let path = self.proxy_conf_path();
        match self.proxy.save() {
            Ok(()) => {
                self.note_nginx_config_saved();
                let visible = self.proxy.visible_count();
                self.logs.push(format!(
                    "Настройки nginx сохранены: {} (серверов: {})",
                    path.display(),
                    visible
                ));
                if self.proxy.warnings.is_empty() {
                    self.toast_now("Настройки nginx сохранены", tx);
                    tx.announce("Настройки nginx сохранены", LiveRegion::Polite);
                } else {
                    self.toast_now("Настройки nginx сохранены — есть замечания", tx);
                    tx.announce("Настройки nginx сохранены", LiveRegion::Polite);
                }
            }
            Err(message) => {
                self.proxy.error = Some(message.clone());
                self.report_error(
                    format!("Ошибка: не удалось сохранить nginx: {message}"),
                    format!("Не удалось сохранить: {}", clip_line(&message, 80)),
                    tx,
                );
            }
        }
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
                    self.toast_now("Выбранный браузер не найден — открыли в системном", tx);
                }
            }
            Err(message) => {
                self.report_error(
                    format!("Ошибка: не удалось открыть браузер: {}", clip_line(&message, 160)),
                    format!("Не удалось открыть браузер: {}", clip_line(&message, 90)),
                    tx,
                );
            }
        }
    }

    /// Opens a terminal attached to the `pi` container with the Pi agent started inside it.
    pub fn open_pi_terminal(&mut self, tx: &mut Tx) {
        if !self.pi_running() {
            return;
        }
        match crate::terminal::open_pi(&self.paths) {
            Ok(()) => tx.announce("Открываем терминал с Pi", LiveRegion::Polite),
            Err(message) => {
                self.report_error(
                    format!("Ошибка: не удалось открыть терминал: {}", clip_line(&message, 160)),
                    format!("Не удалось открыть терминал: {}", clip_line(&message, 90)),
                    tx,
                );
            }
        }
    }

    pub fn reveal_workdir(&mut self, tx: &mut Tx) {
        let path = self.effective_workdir();
        if !path.is_dir() {
            self.toast_now("Каталог не найден", tx);
            return;
        }
        if let Err(err) = rune::open_path(&path) {
            self.toast_now(
                format!("Не удалось открыть каталог: {}", clip_line(&err.to_string(), 80)),
                tx,
            );
        }
    }

    /// Applies a directory chosen in the native folder dialog (or typed by the user).
    pub fn set_workdir(&mut self, path: PathBuf, tx: &mut Tx) {
        if !path.is_dir() {
            self.workdir_invalid = true;
            self.toast_now("Каталог не найден", tx);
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
        if self.pending_workdir_change() {
            self.toast_now("Каталог сохранён — нажмите «Перезапустить», чтобы применить", tx);
        } else {
            self.toast_now("Рабочий каталог сохранён", tx);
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

    /// Shows a toast stamped with the current clock.
    pub fn toast_now(&mut self, text: impl Into<String>, tx: &mut Tx) {
        let now = tx.clock();
        self.show_toast(text, now, tx);
    }

    /// Appends an error line to the log and shows a short toast.
    fn report_error(&mut self, log_line: impl Into<String>, toast: impl Into<String>, tx: &mut Tx) {
        self.logs.push(log_line.into());
        self.toast_now(toast, tx);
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
            Event::ModelsFetched { request_id, result } => {
                let Some(index) = self
                    .llm
                    .providers
                    .iter()
                    .position(|provider| provider.fetch_request == Some(request_id))
                else {
                    return;
                };
                let label = self.llm.provider_label(index);
                match result {
                    Ok(ids) => {
                        let count = ids.len();
                        if let Some(provider) = self.llm.providers.get_mut(index) {
                            provider.fetch_request = None;
                            provider.remote = RemoteModels::Loaded(ids);
                        }
                        self.logs
                            .push(format!("Список моделей получен: {count} ({label})"));
                        self.show_toast(format!("Сервер вернул моделей: {count}"), now, tx);
                    }
                    Err(message) => {
                        if let Some(provider) = self.llm.providers.get_mut(index) {
                            provider.fetch_request = None;
                            provider.remote = RemoteModels::Failed(message.clone());
                        }
                        self.logs.push(format!(
                            "Ошибка: список моделей ({label}): {message}"
                        ));
                        self.show_toast(
                            format!("Список моделей: {}", clip_line(&message, 90)),
                            now,
                            tx,
                        );
                    }
                }
            }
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
        if !self.service.is_running() {
            self.llm_config_changed = false;
            self.nginx_config_changed = false;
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
    use crate::test_support::snapshot_running;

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
