#![forbid(unsafe_code)]

mod backend;
mod browsers;
mod config;
mod core;
mod http;
mod models;
mod paths;
mod protocol;
mod state;
mod theme;
mod ui;

use std::path::PathBuf;

use rune::{App, AppSpec, Cx, El, QuitResponse, TextEdit};

use crate::browsers::Browser;
use crate::config::Config;
use crate::models::RemoteModels;
use crate::protocol::Snapshot;
use crate::state::{Service, SettingsSection, State, poll};

fn view(s: &State, cx: &mut Cx<State>) -> El {
    ui::view(s, cx)
}

// ---------------------------------------------------------------------------
// Demo scenes for `--snap` / `--scene`: fill the state without touching the worker.

fn demo_browsers() -> Vec<Browser> {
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

fn snapshot_with(states: [(&str, &str); 3], web_ready: bool) -> Snapshot {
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

fn snapshot_running(web_ready: bool) -> Snapshot {
    snapshot_with([("pi", "running"), ("pi-web", "running"), ("proxy", "running")], web_ready)
}

fn mark_base(s: &mut State) {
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

fn scene_stopped(s: &mut State) {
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

fn scene_stopped_light(s: &mut State) {
    scene_stopped(s);
    s.theme_override = Some(false);
}

fn scene_running(s: &mut State) {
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

fn scene_running_light(s: &mut State) {
    scene_running(s);
    s.theme_override = Some(false);
}

fn scene_starting(s: &mut State) {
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

fn scene_restarting(s: &mut State) {
    mark_base(s);
    s.service = Service::Restarting;
    s.logs = vec![
        "docker compose up -d --force-recreate --remove-orphans — перезапуск контейнеров…".into(),
        "Container pi-dev-sandbox-pi-1 Recreate".into(),
        "Container pi-dev-sandbox-pi-web-1 Recreate".into(),
    ];
}

fn scene_stopping(s: &mut State) {
    mark_base(s);
    s.service = Service::Stopping;
    s.logs = vec![
        "docker compose down --remove-orphans — остановка…".into(),
        "Container pi-dev-sandbox-proxy-1 Stopping".into(),
        "Container pi-dev-sandbox-pi-web-1 Stopping".into(),
    ];
}

fn scene_failed(s: &mut State) {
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

fn scene_docker_down(s: &mut State) {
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

fn scene_web_starting(s: &mut State) {
    mark_base(s);
    s.snapshot = snapshot_running(false);
    s.service = Service::Running { web_ready: false };
    s.config.browser = Some("/Applications/Google Chrome.app".into());
    s.logs = vec!["Песочница запущена.".into()];
}

fn scene_partial(s: &mut State) {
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

fn scene_pending_workdir(s: &mut State) {
    scene_running(s);
    s.config.workdir = Some(PathBuf::from("/Users/paul/DEV/AI/another-project"));
    s.workdir_edit = TextEdit::new("/Users/paul/DEV/AI/another-project");
}

fn scene_restart_required(s: &mut State) {
    scene_running(s);
    s.llm_config_changed = true;
}

fn scene_settings(s: &mut State) {
    scene_running(s);
    s.show_settings = true;
}

fn scene_settings_light(s: &mut State) {
    scene_settings(s);
    s.theme_override = Some(false);
}

fn scene_settings_llm(s: &mut State) {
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

fn scene_settings_llm_menu(s: &mut State) {
    scene_settings_llm(s);
    s.llm.type_menu_open = Some(0);
}

fn scene_settings_data(s: &mut State) {
    scene_settings(s);
    s.settings_section = SettingsSection::Data;
}

fn scene_browser_missing(s: &mut State) {
    scene_running(s);
    s.config.browser = Some("/Applications/Old Browser.app".into());
}

fn main() {
    rune::prewarm_gpu();
    rune::set_app_id("dev.pi.dev-sandbox");
    let _ = rune::set_app_icon(include_bytes!("../assets/icon.png").to_vec());
    let spec = AppSpec::<State> {
        min_size: Some((680.0, 640.0)),
        scenes: &[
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
            ("settings-data", scene_settings_data),
        ],
        setup: Some(|s: &mut State, waker| s.backend.set_waker(waker)),
        poll: Some(poll),
        ..AppSpec::new("pi-dev-sandbox", (840.0, 900.0), State::default, view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    let ready = handle.clone();
    app.on_ready(move |_| {
        ready.update(|s, tx| {
            s.request_bootstrap();
            tx.instant();
        });
    })
    .on_quit_request(|s, _tx| {
        s.shutdown();
        QuitResponse::Quit
    })
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use crate::protocol::{Event, OpKind, SERVICES};
    use rune::{Env, Runtime};

    fn temp_paths(tag: &str) -> Paths {
        let dir: PathBuf = std::env::temp_dir().join(format!(
            "pi-dev-sandbox-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Paths::at(dir)
    }

    fn runtime_with(state: State) -> Runtime<State> {
        let mut rt = Runtime::new(state, view, (840.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn ready_state(tag: &str) -> State {
        let mut s = State::with_paths(temp_paths(tag));
        mark_base(&mut s);
        s
    }

    #[test]
    fn stopped_scene_shows_launch_workdir_and_browser() {
        let mut s = ready_state("stopped");
        scene_stopped(&mut s);
        let rt = runtime_with(s);
        rt.find_by_role("button", "Запустить").expect("start button");
        rt.find("workdir-input").expect("working directory input");
        rt.find_by_role("button", "Выбрать папку…").expect("folder picker button");
        rt.find("browser-card").expect("browser card");
        rt.find("service-tile-pi").expect("pi service tile");
        rt.find("service-tile-pi-web").expect("pi-web service tile");
        rt.find("service-tile-proxy").expect("proxy service tile");
        assert_eq!(rt.state.service, Service::Stopped);
    }

    #[test]
    fn running_scene_shows_controls_web_button_and_selected_browser() {
        let mut s = ready_state("running");
        scene_running(&mut s);
        let rt = runtime_with(s);
        rt.find_by_role("button", "Перезапустить").expect("restart button");
        rt.find_by_role("button", "Остановить").expect("stop button");
        rt.find_by_role("button", "Открыть Pi Web").expect("browser button");
        rt.find("web-url").expect("web url");
        assert_eq!(Config::web_url(), "http://127.0.0.1:30141/?cwd=/workspace");
        assert_eq!(rt.state.selected_browser_name(), "Google Chrome");
    }

    #[test]
    fn busy_scenes_offer_cancel_and_disable_conflicting_actions() {
        let mut s = ready_state("starting");
        scene_starting(&mut s);
        let rt = runtime_with(s);
        rt.find_by_role("button", "Отменить").expect("cancel button");
        assert!(rt.find_by_role("button", "Остановить").is_err());
        assert!(rt.find_by_role("button", "Перезапустить").is_err());

        let mut s = ready_state("restarting");
        scene_restarting(&mut s);
        let rt = runtime_with(s);
        rt.find_by_role("button", "Отменить").expect("cancel button");

        let mut s = ready_state("stopping");
        scene_stopping(&mut s);
        let rt = runtime_with(s);
        assert!(rt.find_by_role("button", "Отменить").is_err());
        assert!(rt.find_by_role("button", "Запустить").is_err());
    }

    #[test]
    fn failed_scene_shows_error_and_retry() {
        let mut s = ready_state("failed");
        scene_failed(&mut s);
        let rt = runtime_with(s);
        rt.find("hero-error").expect("error callout");
        rt.find_by_role("button", "Запустить снова").expect("retry button");
    }

    #[test]
    fn docker_daemon_down_offers_to_launch_docker_desktop() {
        let mut s = ready_state("docker-down");
        scene_docker_down(&mut s);
        let rt = runtime_with(s);
        rt.find("hero-error").expect("error callout");
        rt.find_by_role("button", "Запустить Docker").expect("docker desktop button");
        rt.find_by_role("button", "Запустить снова").expect("retry button");
    }

    #[test]
    fn partial_scene_warns_about_stopped_services() {
        let mut s = ready_state("partial");
        scene_partial(&mut s);
        let rt = runtime_with(s);
        rt.find("hero-error").expect("partial callout");
        assert_eq!(rt.state.snapshot.stopped_names(), vec!["pi-web"]);
        rt.find_by_role("button", "Перезапустить").expect("restart button");
    }

    #[test]
    fn browser_choice_is_saved_and_used_by_the_interface() {
        let mut s = ready_state("browser");
        scene_settings(&mut s);
        let config_file = s.paths.config_file();
        let mut rt = runtime_with(s);
        rt.find_by_role("radio", "Google Chrome").expect("detected browser option");
        rt.click_by_role("radio", "Safari");
        rt.frame(0.0);
        assert_eq!(rt.state.config.browser.as_deref(), Some("/Applications/Safari.app"));
        assert_eq!(Config::load(&config_file).browser.as_deref(), Some("/Applications/Safari.app"));
        rt.click_by_role("button", "← Назад");
        rt.frame(0.0);
        rt.find_by_role("button", "Перезапустить").expect("back on dashboard");
        assert_eq!(rt.state.selected_browser_name(), "Safari");

        rt.click_by_role("button", "Изменить");
        rt.frame(0.0);
        assert!(rt.state.show_settings);
        rt.click_by_role("radio", "Системный браузер");
        rt.frame(0.0);
        assert_eq!(rt.state.config.browser, None);
        assert_eq!(Config::load(&config_file).browser, None);
        assert_eq!(rt.state.selected_browser_name(), "Системный браузер");
    }

    #[test]
    fn missing_browser_is_reported_and_falls_back_to_the_system_one() {
        let mut s = ready_state("missing-browser");
        scene_browser_missing(&mut s);
        let rt = runtime_with(s);
        assert!(rt.state.browser_missing());
        assert!(rt.state.selected_browser().is_none());
        assert_eq!(rt.state.selected_browser_name(), "Системный браузер (выбранный не найден)");
    }

    #[test]
    fn browser_scan_results_replace_the_list() {
        let mut s = ready_state("scan");
        scene_stopped(&mut s);
        s.browsers.clear();
        s.browsers_loaded = false;
        s.browsers_scanning = true;
        let mut rt = runtime_with(s);
        rt.find_by_role("button", "Настройки").expect("settings button");
        rt.update(|s, tx| {
            s.apply_event(Event::Browsers(demo_browsers()), 0.0, tx);
        });
        assert!(rt.state.browsers_loaded);
        assert!(!rt.state.browsers_scanning);
        assert_eq!(rt.state.browsers.len(), 5);
    }

    #[test]
    fn workdir_edits_validate_before_saving() {
        let mut s = ready_state("workdir");
        scene_stopped(&mut s);
        let good = s.paths.root.join("project");
        std::fs::create_dir_all(&good).unwrap();
        let config_file = s.paths.config_file();
        s.workdir_edit = TextEdit::new(good.display().to_string());
        s.commit_workdir();
        assert!(!s.workdir_invalid);
        assert_eq!(Config::load(&config_file).workdir.as_deref(), Some(good.as_path()));

        s.workdir_edit = TextEdit::new(good.join("does-not-exist").display().to_string());
        s.commit_workdir();
        assert!(s.workdir_invalid);
        assert_eq!(Config::load(&config_file).workdir.as_deref(), Some(good.as_path()), "invalid path must not be saved");

        s.workdir_edit = TextEdit::new("   ");
        s.commit_workdir();
        assert!(!s.workdir_invalid);
        assert_eq!(Config::load(&config_file).workdir, None);
        assert_eq!(s.workdir_edit.text, s.paths.default_workspace().display().to_string());
        assert_eq!(s.effective_workdir(), s.paths.default_workspace());
    }

    #[test]
    fn dashboard_shows_red_notice_until_restart_after_llm_save() {
        let mut s = ready_state("restart-notice");
        scene_running(&mut s);
        s.show_settings = true;
        s.settings_section = SettingsSection::Llm;
        let mut rt = runtime_with(s);
        rt.click_by_role("button", "Редактировать");
        rt.frame(0.0);
        rt.click_by_role("button", "Сохранить");
        rt.frame(0.0);
        assert!(rt.state.llm_config_changed);
        rt.click_by_role("button", "← Назад");
        rt.frame(0.0);
        rt.find("restart-required").expect("red restart notice");
        assert!(rt.state.restart_required());
        rt.update(|s, tx| s.request_restart(tx));
        assert!(!rt.state.llm_config_changed);
        assert!(!rt.state.restart_required());
    }

    #[test]
    fn choosing_a_folder_while_running_defers_it_until_restart() {
        let mut s = ready_state("pending");
        scene_running(&mut s);
        let mut rt = runtime_with(s);
        let new_dir = rt.state.paths.root.join("other-project");
        std::fs::create_dir_all(&new_dir).unwrap();
        rt.update(|s, tx| s.set_workdir(new_dir.clone(), tx));
        assert_eq!(rt.state.effective_workdir(), new_dir);
        assert!(rt.state.pending_workdir_change());
        assert_eq!(
            Config::load(&rt.state.paths.config_file()).workdir,
            Some(new_dir.clone())
        );
        rt.find("workdir-hint").expect("workdir hint");
        let toast = rt.state.toast.clone().unwrap_or_default();
        assert!(toast.contains("Перезапустить"), "toast: {toast}");

        // Restart picks the saved directory as the applied one.
        rt.update(|s, tx| s.request_restart(tx));
        assert_eq!(rt.state.applied_workdir, Some(new_dir));
        assert!(!rt.state.pending_workdir_change());
        assert_eq!(rt.state.service, Service::Restarting);
    }

    #[test]
    fn choosing_a_folder_while_stopped_saves_it_immediately() {
        let mut s = ready_state("set-workdir");
        scene_stopped(&mut s);
        let mut rt = runtime_with(s);
        let new_dir = rt.state.paths.root.join("fresh-project");
        std::fs::create_dir_all(&new_dir).unwrap();
        rt.update(|s, tx| s.set_workdir(new_dir.clone(), tx));
        assert!(!rt.state.pending_workdir_change());
        rt.update(|s, tx| s.request_start(tx));
        assert_eq!(rt.state.service, Service::Starting);
        assert_eq!(rt.state.applied_workdir, Some(new_dir.clone()));
        assert_eq!(rt.state.workdir_edit.text, new_dir.display().to_string());
    }

    #[test]
    fn start_is_refused_while_the_workdir_edit_is_invalid_but_button_click_is_safe() {
        let mut s = ready_state("invalid-start");
        scene_stopped(&mut s);
        let mut rt = runtime_with(s);
        rt.state.workdir_invalid = true;
        rt.frame(0.0);
        // The start button is rendered disabled, so clicking it does not change the state.
        rt.click_by_role("button", "Запустить");
        rt.frame(0.0);
        assert_eq!(rt.state.service, Service::Stopped);
    }

    #[test]
    fn copy_button_shows_a_toast() {
        let mut s = ready_state("copy");
        scene_running(&mut s);
        let mut rt = runtime_with(s);
        rt.click_by_role("button", "Копировать");
        rt.frame(0.1);
        assert_eq!(rt.state.toast.as_deref(), Some("Адрес скопирован"));
        assert!(rt.find("toast").is_some());
    }

    #[test]
    fn status_events_drive_service_state_and_recover_after_errors() {
        let mut rt = runtime_with(State::with_paths(temp_paths("status")));
        rt.update(|s, tx| {
            let mut stopped = Snapshot::with_names();
            stopped.checked = true;
            stopped.docker_found = true;
            s.apply_event(Event::Status(Box::new(stopped.clone())), 0.0, tx);
            s.apply_event(Event::Status(Box::new(snapshot_running(true))), 0.1, tx);
            assert_eq!(s.service, Service::Running { web_ready: true });

            let mut broken = stopped.clone();
            broken.error = Some("Docker не запущен".into());
            s.apply_event(Event::Status(Box::new(broken)), 0.2, tx);
            assert_eq!(s.service, Service::Unavailable("Docker не запущен".into()));

            s.apply_event(Event::Status(Box::new(stopped.clone())), 0.3, tx);
            assert_eq!(s.service, Service::Stopped);

            // A failed operation stays visible until the sandbox is fully running again.
            s.apply_event(
                Event::OperationFinished {
                    kind: OpKind::Start,
                    result: Err("boom".into()),
                },
                0.4,
                tx,
            );
            assert_eq!(s.service, Service::Failed("boom".into()));
            s.apply_event(Event::Status(Box::new(stopped.clone())), 0.5, tx);
            assert_eq!(s.service, Service::Failed("boom".into()));
            s.apply_event(Event::Status(Box::new(snapshot_running(true))), 0.6, tx);
            assert_eq!(s.service, Service::Running { web_ready: true });
        });
    }

    #[test]
    fn operation_finished_ok_uses_the_latest_snapshot_and_toasts() {
        let mut s = ready_state("op");
        scene_stopped(&mut s);
        let mut rt = runtime_with(s);
        rt.update(|s, tx| {
            s.request_start(tx);
            assert_eq!(s.service, Service::Starting);
            // Status arriving while busy only updates the snapshot.
            s.apply_event(Event::Status(Box::new(snapshot_running(false))), 0.2, tx);
            assert_eq!(s.service, Service::Starting);
            s.apply_event(
                Event::OperationFinished {
                    kind: OpKind::Start,
                    result: Ok(()),
                },
                0.3,
                tx,
            );
        });
        assert_eq!(rt.state.service, Service::Running { web_ready: false });
        assert_eq!(rt.state.toast.as_deref(), Some("Песочница запущена"));
        rt.frame(0.0);
        rt.find("hero-loading").expect("waiting for Pi Web row");
    }

    #[test]
    fn header_settings_button_opens_and_closes_settings() {
        let mut s = ready_state("settings-toggle");
        scene_running(&mut s);
        let mut rt = runtime_with(s);
        rt.click_by_role("button", "Настройки");
        rt.frame(0.0);
        assert!(rt.state.show_settings);
        rt.find("settings-nav").expect("settings menu");
        rt.find("browsers-card").expect("browser settings card");
        assert!(rt.find("data-card").is_none(), "only the selected section is shown");
        rt.click_by_role("button", "Данные и ядро");
        rt.frame(0.0);
        assert_eq!(rt.state.settings_section, SettingsSection::Data);
        rt.find("data-card").expect("data card");
        assert!(rt.find("browsers-card").is_none());
        rt.click_by_role("button", "Браузер");
        rt.frame(0.0);
        assert_eq!(rt.state.settings_section, SettingsSection::Browser);
        rt.find("browsers-card").expect("browser settings card");
        rt.click_by_role("button", "← Назад");
        rt.frame(0.0);
        assert!(!rt.state.show_settings);
        rt.find("workdir-card").expect("dashboard again");
    }

    #[test]
    fn llm_settings_add_type_fetch_save_and_delete_with_confirmation() {
        let mut s = ready_state("llm");
        scene_settings(&mut s);
        s.settings_section = SettingsSection::Llm;
        let mut rt = runtime_with(s);
        rt.find("llm-providers-card").expect("providers card");
        rt.find("llm-detail-card").expect("provider detail");
        assert_eq!(rt.state.llm.providers.len(), 1);
        assert_eq!(rt.state.llm.providers[0].api, "openai-completions");

        rt.click_by_role("button", "Редактировать");
        rt.frame(0.0);
        assert!(rt.state.llm.providers[0].editing);
        rt.find_by_role("combobox", "Тип провайдера (API)")
            .expect("provider type dropdown");
        rt.click_by_role("combobox", "Тип провайдера (API)");
        rt.frame(0.0);
        rt.find("llm-type-menu").expect("open provider type menu");
        assert_eq!(rt.state.llm.type_menu_open, Some(0));
        rt.click_by_role("option", "Anthropic Messages");
        rt.frame(0.0);
        assert_eq!(rt.state.llm.providers[0].api, "anthropic-messages");
        assert!(rt.find("llm-type-menu").is_none(), "menu closes after choosing");
        rt.click_by_role("combobox", "Тип провайдера (API)");
        rt.frame(0.0);
        rt.click_by_role("option", "OpenAI Chat Completions");
        rt.frame(0.0);
        assert_eq!(rt.state.llm.providers[0].api, "openai-completions");
        assert!(rt.find("llm-type-menu").is_none());

        rt.click_by_role("button", "Добавить провайдера");
        rt.frame(0.0);
        assert_eq!(rt.state.llm.providers.len(), 2);
        assert_eq!(rt.state.llm.selected, 1);
        assert!(rt.state.llm.providers[1].editing);
        rt.update(|s, _| {
            let provider = &mut s.llm.providers[1];
            provider.id = TextEdit::new("lmstudio");
            provider.name = TextEdit::new("LM Studio");
            provider.base_url = TextEdit::new("http://proxy:1234/v1");
            provider.api_key = TextEdit::new("");
        });
        rt.frame(0.0);
        assert_eq!(
            rt.state.llm.providers[1].models_url(),
            "http://proxy:1234/v1/models"
        );

        rt.update(|_, tx| tx.scroll_to_instant("settings-pane", 0.0, 520.0));
        rt.frame(0.0);
        rt.click_by_role("button", "Получить модели по /models");
        rt.frame(0.0);
        let request_id = rt
            .state
            .llm
            .providers[1]
            .fetch_request
            .expect("fetch request id");
        assert!(matches!(
            rt.state.llm.providers[1].remote,
            RemoteModels::Loading
        ));
        rt.update(|s, tx| {
            s.apply_event(
                Event::ModelsFetched {
                    request_id,
                    result: Ok(vec!["qwen3".into(), "llama3".into()]),
                },
                1.0,
                tx,
            );
        });
        rt.frame(0.0);
        assert!(matches!(
            &rt.state.llm.providers[1].remote,
            RemoteModels::Loaded(ids) if ids.len() == 2
        ));
        rt.click_by_role_in("llm-remote-model-0", "button", "Добавить");
        rt.frame(0.0);
        assert!(rt.state.llm.providers[1].has_model("qwen3"));

        rt.update(|_, tx| tx.scroll_to_instant("settings-pane", 0.0, 0.0));
        rt.frame(0.0);
        rt.click_by_role("button", "Сохранить");
        rt.frame(0.0);
        assert!(rt.state.llm.error.is_none(), "{:?}", rt.state.llm.error);
        let file = rt.state.models_file();
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved["providers"]["lmstudio"]["name"], "LM Studio");
        assert_eq!(
            saved["providers"]["lmstudio"]["baseUrl"],
            "http://proxy:1234/v1"
        );
        assert_eq!(saved["providers"]["lmstudio"]["models"][0]["id"], "qwen3");
        assert!(saved["providers"]["lmstudio"].get("apiKey").is_none());
        assert!(saved["providers"]["local-llm"].is_object());
        assert!(!rt.state.llm.providers[1].editing);

        // Deletion asks for confirmation; cancel keeps the provider.
        rt.click_by_role("button", "Удалить");
        rt.frame(0.0);
        rt.find("llm-delete-dialog").expect("confirmation dialog");
        rt.click_by_role_in("llm-delete-dialog", "button", "Отмена");
        rt.frame(0.0);
        assert!(rt.find("llm-delete-dialog").is_none());
        assert_eq!(rt.state.llm.providers.len(), 2);
        // Confirm removes it from the form and from models.json right away.
        rt.click_by_role("button", "Удалить");
        rt.frame(0.0);
        rt.click_by_role_in("llm-delete-dialog", "button", "Удалить провайдера");
        rt.frame(0.0);
        assert_eq!(rt.state.llm.providers.len(), 1);
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(saved["providers"].get("lmstudio").is_none());
        assert!(saved["providers"]["local-llm"].is_object());
    }

    #[test]
    fn llm_settings_nav_and_cancel_unsaved_provider() {
        let mut s = ready_state("llm-nav");
        scene_settings(&mut s);
        let mut rt = runtime_with(s);
        rt.click_by_role("button", "LLM");
        rt.frame(0.0);
        assert_eq!(rt.state.settings_section, SettingsSection::Llm);
        rt.find("llm-providers-card").expect("llm section");
        rt.click_by_role("button", "Добавить провайдера");
        rt.frame(0.0);
        assert_eq!(rt.state.llm.providers.len(), 2);
        rt.click_by_role("button", "Отмена");
        rt.frame(0.0);
        assert_eq!(rt.state.llm.providers.len(), 1);
        assert!(rt.find("llm-detail-card").is_some());
    }

    #[test]
    fn poll_is_at_rest_when_nothing_happens() {
        let mut s = ready_state("idle");
        scene_stopped(&mut s);
        let mut rt = runtime_with(s);
        rt.update(|s, tx| {
            assert!(!poll(s, 0.0, tx));
        });
    }

    #[test]
    fn service_tiles_cover_every_compose_service() {
        assert_eq!(SERVICES, ["pi", "pi-web", "proxy"]);
    }
}
