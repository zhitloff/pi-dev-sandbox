//! Demo scenes for `--snap` / `--scene`: fill the state without touching the worker.

use std::path::PathBuf;

use rune::TextEdit;

use crate::browsers::Browser;
use crate::config::Config;
use crate::llm::RemoteModels;
use crate::protocol::Snapshot;
use crate::state::{Service, SettingsSection, State};

// ---------------------------------------------------------------------------
// Demo scenes for `--snap` / `--scene`: fill the state without touching the worker.

pub(crate) fn demo_browsers() -> Vec<Browser> {
    [
        ("Google Chrome", "/Applications/Google Chrome.app"),
        ("Safari", "/Applications/Safari.app"),
        ("Firefox", "/Applications/Firefox.app"),
        ("Yandex", "/Applications/Yandex.app"),
        ("Helium", "/Applications/Helium.app"),
    ]
    .into_iter()
    .map(|(name, path)| Browser {
        id: path.to_string(),
        name: name.to_string(),
        path: PathBuf::from(path),
        exec: None,
    })
    .collect()
}

pub(crate) fn snapshot_with(states: [(&str, &str); 3], web_ready: bool) -> Snapshot {
    let mut snapshot = Snapshot::with_names();
    snapshot.checked = true;
    snapshot.docker_found = true;
    snapshot.docker_app = true;
    for (index, (_, state)) in states.into_iter().enumerate() {
        snapshot.services[index].state = state.to_string();
    }
    snapshot.web_ready = web_ready;
    snapshot
}

pub(crate) fn snapshot_running(web_ready: bool) -> Snapshot {
    snapshot_with([("pi", "running"), ("pi-web", "running"), ("proxy", "running")], web_ready)
}

pub(crate) fn mark_base(s: &mut State) {
    let workdir = PathBuf::from("/Users/paul/DEV/AI/my-project");
    s.browsers = demo_browsers();
    s.browsers_loaded = true;
    s.browsers_scanning = false;
    s.config = Config {
        workdir: Some(workdir.clone()),
        browser: None,
    };
    s.workdir_edit = TextEdit::new(workdir.display().to_string());
    s.workdir_invalid = false;
    s.snapshot = snapshot_running(true);
    s.applied_workdir = Some(workdir);
}

pub(crate) fn scene_stopped(s: &mut State) {
    mark_base(s);
    s.snapshot = Snapshot {
        checked: true,
        docker_found: true,
        docker_app: true,
        ..Snapshot::with_names()
    };
    s.applied_workdir = None;
    s.service = Service::Stopped;
    s.logs.clear();
}

pub(crate) fn scene_stopped_light(s: &mut State) {
    scene_stopped(s);
    s.theme_override = Some(false);
}

pub(crate) fn scene_running(s: &mut State) {
    mark_base(s);
    s.service = Service::Running { web_ready: true };
    s.config.browser = Some("/Applications/Google Chrome.app".into());
    s.logs = vec![
        "Ядро песочницы: /Users/paul/Library/Application Support/pi-dev-sandbox/core".into(),
        "docker compose up -d --build --remove-orphans — запуск…".into(),
        "Container pi-dev-sandbox-pi-1 Started".into(),
        "Container pi-dev-sandbox-pi-web-1 Started".into(),
        "Container pi-dev-sandbox-proxy-1 Started".into(),
        "Песочница запущена.".into(),
    ];
}

pub(crate) fn scene_running_light(s: &mut State) {
    scene_running(s);
    s.theme_override = Some(false);
}

pub(crate) fn scene_starting(s: &mut State) {
    mark_base(s);
    s.snapshot = snapshot_with([("pi", ""), ("pi-web", ""), ("proxy", "")], false);
    s.service = Service::Starting;
    s.logs = vec![
        "Ядро песочницы: /Users/paul/Library/Application Support/pi-dev-sandbox/core".into(),
        "docker compose up -d --build --remove-orphans — запуск…".into(),
        "#1 [pi 2/4] RUN npm install -g --ignore-scripts @earendil-works/pi-coding-agent".into(),
        "Container pi-dev-sandbox-pi-1 Starting".into(),
    ];
}

pub(crate) fn scene_restarting(s: &mut State) {
    mark_base(s);
    s.service = Service::Restarting;
    s.logs = vec![
        "docker compose up -d --force-recreate --remove-orphans — перезапуск контейнеров…".into(),
        "Container pi-dev-sandbox-pi-1 Recreate".into(),
        "Container pi-dev-sandbox-pi-web-1 Recreate".into(),
    ];
}

pub(crate) fn scene_stopping(s: &mut State) {
    mark_base(s);
    s.service = Service::Stopping;
    s.logs = vec![
        "docker compose down --remove-orphans — остановка…".into(),
        "Container pi-dev-sandbox-proxy-1 Stopping".into(),
        "Container pi-dev-sandbox-pi-web-1 Stopping".into(),
    ];
}

pub(crate) fn scene_failed(s: &mut State) {
    mark_base(s);
    s.snapshot = snapshot_with([("pi", ""), ("pi-web", ""), ("proxy", "")], false);
    let message = "Не удалось запустить песочницу (код 1): failed to solve: process \"/bin/sh -c npm install -g --ignore-scripts @earendil-works/pi-coding-agent\" did not complete successfully: exit code: 1";
    s.service = Service::Failed(message.into());
    s.logs = vec![
        "docker compose up -d --build --remove-orphans — запуск…".into(),
        "ERROR: failed to solve: process \"/bin/sh -c npm install\" did not complete successfully".into(),
        format!("Ошибка: {message}"),
    ];
    s.logs_open = true;
}

pub(crate) fn scene_docker_down(s: &mut State) {
    mark_base(s);
    let message = "Docker не запущен. Запустите Docker Desktop и повторите попытку.";
    let mut snapshot = Snapshot::with_names();
    snapshot.checked = true;
    snapshot.docker_found = true;
    snapshot.docker_daemon_down = true;
    snapshot.docker_app = true;
    snapshot.error = Some(message.into());
    s.snapshot = snapshot;
    s.applied_workdir = None;
    s.service = Service::Unavailable(message.into());
    s.logs = vec![
        "Ядро песочницы: /Users/paul/Library/Application Support/pi-dev-sandbox/core".into(),
        "docker: Cannot connect to the Docker daemon at unix:///Users/paul/.docker/run/docker.sock. Is the docker daemon running?".into(),
    ];
}

pub(crate) fn scene_web_starting(s: &mut State) {
    mark_base(s);
    s.snapshot = snapshot_running(false);
    s.service = Service::Running { web_ready: false };
    s.config.browser = Some("/Applications/Google Chrome.app".into());
    s.logs = vec!["Песочница запущена.".into()];
}

pub(crate) fn scene_partial(s: &mut State) {
    mark_base(s);
    s.snapshot = snapshot_with([("pi", "running"), ("pi-web", "exited"), ("proxy", "running")], false);
    s.snapshot.services[1].image = "ghcr.io/agegr/pi-web:latest".into();
    s.service = Service::Running { web_ready: false };
    s.config.browser = Some("/Applications/Safari.app".into());
    s.logs = vec![
        "Песочница запущена.".into(),
        "Container pi-dev-sandbox-pi-web-1 Exited (1)".into(),
    ];
}

pub(crate) fn scene_pending_workdir(s: &mut State) {
    scene_running(s);
    s.config.workdir = Some(PathBuf::from("/Users/paul/DEV/AI/another-project"));
    s.workdir_edit = TextEdit::new("/Users/paul/DEV/AI/another-project");
}

pub(crate) fn scene_restart_required(s: &mut State) {
    scene_running(s);
    s.llm_config_changed = true;
}

pub(crate) fn scene_settings(s: &mut State) {
    scene_running(s);
    s.show_settings = true;
}

pub(crate) fn scene_settings_light(s: &mut State) {
    scene_settings(s);
    s.theme_override = Some(false);
}

pub(crate) fn scene_settings_llm(s: &mut State) {
    scene_settings(s);
    s.settings_section = SettingsSection::Llm;
    if let Some(provider) = s.llm.providers.get_mut(0) {
        provider.editing = true;
        provider.remote = RemoteModels::Loaded(vec![
            "neutrino-2".into(),
            "qwen3.6-35b".into(),
            "gemma-3-27b".into(),
        ]);
    }
}

pub(crate) fn scene_settings_llm_menu(s: &mut State) {
    scene_settings_llm(s);
    s.llm.type_menu_open = Some(0);
}

pub(crate) fn scene_settings_proxy(s: &mut State) {
    scene_settings(s);
    s.settings_section = SettingsSection::Proxy;
    if let Some(server) = s.proxy.servers.get_mut(0) {
        server.editing = true;
    }
}

pub(crate) fn scene_settings_proxy_raw(s: &mut State) {
    scene_settings(s);
    s.settings_section = SettingsSection::Proxy;
    s.proxy.enter_raw_mode();
}

pub(crate) fn scene_settings_data(s: &mut State) {
    scene_settings(s);
    s.settings_section = SettingsSection::Data;
}

pub(crate) fn scene_browser_missing(s: &mut State) {
    scene_running(s);
    s.config.browser = Some("/Applications/Old Browser.app".into());
}

/// A named scene handler for `AppSpec::scenes`.
pub type Scene = (&'static str, fn(&mut State));

/// Demo scenes for `--snap` / `--scene`, in `--list-scenes` order.
pub fn scenes() -> &'static [Scene] {
    &[
        ("stopped", scene_stopped),
        ("stopped-light", scene_stopped_light),
        ("running", scene_running),
        ("running-light", scene_running_light),
        ("starting", scene_starting),
        ("restarting", scene_restarting),
        ("stopping", scene_stopping),
        ("failed", scene_failed),
        ("docker-down", scene_docker_down),
        ("web-starting", scene_web_starting),
        ("partial", scene_partial),
        ("pending-workdir", scene_pending_workdir),
        ("restart-required", scene_restart_required),
        ("browser-missing", scene_browser_missing),
        ("settings", scene_settings),
        ("settings-light", scene_settings_light),
        ("settings-llm", scene_settings_llm),
        ("settings-llm-menu", scene_settings_llm_menu),
        ("settings-proxy", scene_settings_proxy),
        ("settings-proxy-raw", scene_settings_proxy_raw),
        ("settings-data", scene_settings_data),
    ]
}
