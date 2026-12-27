//! Background worker: prepares the core, drives `docker compose`, polls container state and
//! probes Pi Web. Communicates with the UI through channels and a Rune waker.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rune::Waker;

use crate::browsers::{self, Browser};
use crate::core;
use crate::http;
use crate::paths::{self, Paths};
use crate::protocol::{
    Command, Event, OpKind, SERVICES, Snapshot, clean_line, clip_line, parse_compose_ps,
};

type Events = Arc<Mutex<Vec<Event>>>;
type Wake = Arc<Mutex<Option<Waker>>>;

fn emit_to(events: &Events, wake: &Wake, event: Event) {
    events.lock().unwrap().push(event);
    let waker = wake.lock().unwrap().clone();
    if let Some(wake) = waker {
        wake();
    }
}

/// UI-thread handle to the background worker.
pub struct Backend {
    cmd_tx: Sender<Command>,
    events: Events,
    wake: Wake,
}

impl Backend {
    pub fn new(paths: Paths) -> Backend {
        Backend::spawn(paths, None)
    }

    fn spawn(paths: Paths, docker: Option<std::path::PathBuf>) -> Backend {
        let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let wake: Wake = Arc::new(Mutex::new(None));
        let worker = Worker {
            paths,
            docker,
            events: events.clone(),
            wake: wake.clone(),
            job: None,
            prepared: false,
            last_status: Instant::now() - Duration::from_secs(3600),
            last_snapshot: None,
            last_ps_error: None,
        };
        let _ = thread::Builder::new()
            .name("pi-dev-sandbox-worker".into())
            .spawn(move || worker.run(cmd_rx));
        Backend {
            cmd_tx,
            events,
            wake,
        }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn set_waker(&self, waker: Waker) {
        *self.wake.lock().unwrap() = Some(waker);
    }

    pub fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    /// Stops the worker thread. Containers keep running in the background, as with `compose up -d`.
    pub fn shutdown(&self) {
        let (ack_tx, ack_rx) = mpsc::channel();
        self.send(Command::Shutdown { ack: Some(ack_tx) });
        let _ = ack_rx.recv_timeout(Duration::from_millis(1500));
    }
}

struct Job {
    kind: OpKind,
    child: Child,
    lines: Receiver<String>,
    tail: VecDeque<String>,
}

const STATUS_INTERVAL: Duration = Duration::from_millis(1500);
const UP_ARGS: &[&str] = &["up", "-d", "--build", "--remove-orphans"];
const RESTART_ARGS: &[&str] = &["up", "-d", "--force-recreate", "--remove-orphans"];
const DOWN_ARGS: &[&str] = &["down", "--remove-orphans"];

struct Worker {
    paths: Paths,
    /// Explicit docker executable for tests; otherwise discovered from PATH / standard locations.
    docker: Option<std::path::PathBuf>,
    events: Events,
    wake: Wake,
    job: Option<Job>,
    prepared: bool,
    last_status: Instant,
    last_snapshot: Option<Snapshot>,
    last_ps_error: Option<String>,
}

impl Worker {
    fn emit(&self, event: Event) {
        emit_to(&self.events, &self.wake, event);
    }

    fn log(&self, message: impl Into<String>) {
        self.emit(Event::Log(message.into()));
    }

    fn find_docker(&self) -> Option<std::path::PathBuf> {
        self.docker.clone().or_else(paths::find_docker)
    }

    fn run(mut self, cmd_rx: Receiver<Command>) {
        loop {
            match cmd_rx.recv_timeout(Duration::from_millis(80)) {
                Ok(Command::Shutdown { ack }) => {
                    if let Some(ack) = ack {
                        let _ = ack.send(());
                    }
                    return;
                }
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.poll_job();
            if self.prepared
                && self.job.is_none()
                && self.last_status.elapsed() >= STATUS_INTERVAL
            {
                self.refresh_status(false);
            }
        }
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Bootstrap { workdir } => {
                self.log(format!("Ядро песочницы: {}", self.paths.core_dir().display()));
                match core::prepare(&self.paths, &workdir) {
                    Ok(prepared) => {
                        self.prepared = true;
                        self.log_prepared(&prepared);
                    }
                    Err(message) => self.log(format!("Ошибка подготовки ядра: {message}")),
                }
                self.spawn_detect_browsers();
                self.refresh_status(true);
            }
            Command::Start { workdir } => self.start_operation(OpKind::Start, &workdir),
            Command::Restart { workdir } => self.start_operation(OpKind::Restart, &workdir),
            Command::Stop => self.stop(),
            Command::DetectBrowsers => self.spawn_detect_browsers(),
            Command::FetchModels { request_id, url } => self.spawn_fetch_models(request_id, url),
            Command::OpenDocker => self.open_docker(),
            Command::Shutdown { .. } => {}
        }
    }

    fn log_prepared(&self, prepared: &core::Prepared) {
        if !prepared.refreshed.is_empty() {
            self.log(format!(
                "Файлы ядра обновлены из встроенной копии: {}",
                prepared.refreshed.join(", ")
            ));
        }
        if !prepared.seeded.is_empty() {
            self.log(format!(
                "Созданы начальные настройки Pi: {}",
                prepared.seeded.join(", ")
            ));
        }
    }

    // ---- compose operations ---------------------------------------------

    fn start_operation(&mut self, kind: OpKind, workdir: &Path) {
        if self.job.is_some() {
            self.log("Другая операция ещё выполняется — подождите.");
            return;
        }
        match core::prepare(&self.paths, workdir) {
            Ok(prepared) => {
                self.prepared = true;
                self.log_prepared(&prepared);
            }
            Err(message) => {
                self.log(format!("Ошибка подготовки: {message}"));
                self.refresh_status(true);
                self.emit(Event::OperationFinished {
                    kind,
                    result: Err(message),
                });
                return;
            }
        }
        let args = match kind {
            OpKind::Start => UP_ARGS,
            OpKind::Restart => RESTART_ARGS,
            OpKind::Stop => DOWN_ARGS,
        };
        self.spawn_compose_job(kind, args);
    }

    fn spawn_compose_job(&mut self, kind: OpKind, args: &[&str]) {
        let Some(docker) = self.find_docker() else {
            let message = "Docker не найден. Установите Docker Desktop и повторите попытку.".to_string();
            self.log(format!("Ошибка: {message}"));
            self.refresh_status(true);
            self.emit(Event::OperationFinished {
                kind,
                result: Err(message),
            });
            return;
        };
        let mut cmd = Process::new(&docker);
        cmd.arg("compose")
            .arg("-f")
            .arg(self.paths.compose_file())
            .arg("--project-directory")
            .arg(&self.paths.root)
            .arg("-p")
            .arg(paths::PROJECT_NAME)
            .arg("--ansi")
            .arg("never")
            .args(args)
            .current_dir(&self.paths.root)
            .env("PATH", paths::augmented_path())
            .env("DOCKER_CLI_HINTS", "false")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let action = match kind {
            OpKind::Start => "запуск",
            OpKind::Restart => "перезапуск контейнеров",
            OpKind::Stop => "остановка",
        };
        self.log(format!("docker compose {} — {action}…", args.join(" ")));
        match cmd.spawn() {
            Ok(mut child) => {
                let (lines_tx, lines_rx) = mpsc::channel::<String>();
                if let Some(stdout) = child.stdout.take() {
                    spawn_line_reader(stdout, lines_tx.clone());
                }
                if let Some(stderr) = child.stderr.take() {
                    spawn_line_reader(stderr, lines_tx.clone());
                }
                drop(lines_tx);
                self.job = Some(Job {
                    kind,
                    child,
                    lines: lines_rx,
                    tail: VecDeque::new(),
                });
            }
            Err(err) => {
                let message = format!("Не удалось запустить docker: {err}");
                self.log(format!("Ошибка: {message}"));
                self.refresh_status(true);
                self.emit(Event::OperationFinished {
                    kind,
                    result: Err(message),
                });
            }
        }
    }

    fn poll_job(&mut self) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        drain_job_lines(&self.events, &self.wake, job);
        let status = match job.child.try_wait() {
            Ok(Some(status)) => Some(status),
            Ok(None) | Err(_) => None,
        };
        let Some(status) = status else {
            return;
        };
        // Let the pipe readers deliver the last lines of the child.
        thread::sleep(Duration::from_millis(25));
        let Some(job) = self.job.as_mut() else {
            return;
        };
        drain_job_lines(&self.events, &self.wake, job);
        let job = self.job.take().expect("job present");
        self.finish_job(job, status);
    }

    fn finish_job(&mut self, job: Job, status: ExitStatus) {
        let kind = job.kind;
        let tail: Vec<String> = job.tail.into_iter().collect();
        if status.success() {
            let done = match kind {
                OpKind::Start => "Песочница запущена.",
                OpKind::Restart => "Контейнеры перезапущены.",
                OpKind::Stop => "Песочница остановлена.",
            };
            self.log(done);
            self.refresh_status(true);
            self.emit(Event::OperationFinished {
                kind,
                result: Ok(()),
            });
        } else {
            let message = operation_error(kind, &status, &tail);
            self.log(format!("Ошибка: {message}"));
            self.refresh_status(true);
            self.emit(Event::OperationFinished {
                kind,
                result: Err(message),
            });
        }
    }

    fn stop(&mut self) {
        if let Some(mut job) = self.job.take() {
            if job.kind == OpKind::Stop {
                self.job = Some(job);
                return;
            }
            self.log("Отменяем текущую операцию…");
            terminate_child(&mut job.child);
            drain_job_lines(&self.events, &self.wake, &mut job);
            thread::sleep(Duration::from_millis(30));
            drain_job_lines(&self.events, &self.wake, &mut job);
        }
        self.spawn_compose_job(OpKind::Stop, DOWN_ARGS);
    }

    // ---- status polling --------------------------------------------------

    fn refresh_status(&mut self, force: bool) {
        self.last_status = Instant::now();
        let mut snapshot = Snapshot::with_names();
        snapshot.checked = true;
        snapshot.docker_app = paths::docker_app_path().is_some();
        let Some(docker) = self.find_docker() else {
            snapshot.error = Some("Docker не найден. Установите Docker Desktop и повторите попытку.".into());
            self.publish_status(snapshot, force);
            return;
        };
        snapshot.docker_found = true;
        let output = Process::new(&docker)
            .arg("compose")
            .arg("-f")
            .arg(self.paths.compose_file())
            .arg("--project-directory")
            .arg(&self.paths.root)
            .arg("-p")
            .arg(paths::PROJECT_NAME)
            .arg("--ansi")
            .arg("never")
            .args(["ps", "-a", "--format", "json"])
            .current_dir(&self.paths.root)
            .env("PATH", paths::augmented_path())
            .env("DOCKER_CLI_HINTS", "false")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        match output {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                match parse_compose_ps(&text) {
                    Ok(services) => snapshot.services = services,
                    Err(err) => {
                        snapshot.error = Some(format!("Не удалось разобрать ответ docker compose: {err}"));
                    }
                }
                self.last_ps_error = None;
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .map(clean_line)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                if stderr.is_empty() {
                    snapshot.error = Some(format!(
                        "docker compose ps завершился с кодом {}",
                        out.status.code().unwrap_or(-1)
                    ));
                } else if docker_daemon_down(&stderr) {
                    snapshot.docker_daemon_down = true;
                    snapshot.error = Some("Docker не запущен. Запустите Docker Desktop и повторите попытку.".into());
                } else {
                    snapshot.error = Some(format!("docker compose недоступен: {}", clip_line(&stderr, 160)));
                }
                self.log_ps_error_once(&stderr);
            }
            Err(err) => {
                snapshot.error = Some(format!("Не удалось запустить docker: {err}"));
                self.log_ps_error_once(&err.to_string());
            }
        }
        if snapshot.error.is_none()
            && let Some(pi_web) = snapshot.services.iter().find(|s| s.name == SERVICES[1])
            && pi_web.is_running()
        {
            snapshot.web_ready = http::probe(paths::WEB_PORT);
        }
        self.publish_status(snapshot, force);
    }

    fn log_ps_error_once(&mut self, stderr: &str) {
        let line = clip_line(stderr.trim(), 300);
        if line.is_empty() || self.last_ps_error.as_deref() == Some(line.as_str()) {
            return;
        }
        self.log(format!("docker: {line}"));
        self.last_ps_error = Some(line);
    }

    fn publish_status(&mut self, snapshot: Snapshot, force: bool) {
        let changed = force || self.last_snapshot.as_ref() != Some(&snapshot);
        if changed {
            self.last_snapshot = Some(snapshot.clone());
            self.emit(Event::Status(Box::new(snapshot)));
        }
    }

    // ---- misc commands ---------------------------------------------------

    fn spawn_detect_browsers(&self) {
        let events = self.events.clone();
        let wake = self.wake.clone();
        let _ = thread::Builder::new()
            .name("pi-dev-sandbox-browsers".into())
            .spawn(move || {
                let list: Vec<Browser> = browsers::detect();
                emit_to(&events, &wake, Event::Browsers(list));
            });
    }

    fn spawn_fetch_models(&self, request_id: u64, url: String) {
        let events = self.events.clone();
        let wake = self.wake.clone();
        let docker = self.find_docker();
        let paths = self.paths.clone();
        let _ = thread::Builder::new()
            .name("pi-dev-sandbox-models".into())
            .spawn(move || {
                let compose = paths.compose_file();
                let result = crate::models::fetch_models(
                    docker.as_deref(),
                    &compose,
                    &paths.root,
                    &url,
                );
                emit_to(&events, &wake, Event::ModelsFetched { request_id, result });
            });
    }

    fn open_docker(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let mut cmd = Process::new("/usr/bin/open");
            match paths::docker_app_path() {
                Some(app) => {
                    cmd.arg("-a").arg(app);
                }
                None => {
                    cmd.arg("-a").arg("Docker");
                }
            }
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            self.log("Запускаем Docker Desktop…");
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.log("Запустите Docker вручную и повторите попытку.");
        }
    }
}

fn drain_job_lines(events: &Events, wake: &Wake, job: &mut Job) {
    while let Ok(raw) = job.lines.try_recv() {
        let line = clean_line(&raw);
        if line.is_empty() {
            continue;
        }
        if job.tail.len() >= 60 {
            job.tail.pop_front();
        }
        job.tail.push_back(line.clone());
        emit_to(events, wake, Event::Log(line));
    }
}

fn docker_daemon_down(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("cannot connect to the docker daemon")
        || lower.contains("is the docker daemon running")
        || lower.contains("error during connect")
        || lower.contains("failed to connect to the docker api")
        || lower.contains("docker daemon is not running")
        || lower.contains("dial unix")
}

fn operation_error(kind: OpKind, status: &ExitStatus, tail: &[String]) -> String {
    if let Some(line) = tail.iter().find(|line| docker_daemon_down(line)) {
        let _ = line;
        return "Docker не запущен. Запустите Docker Desktop и повторите попытку.".into();
    }
    let code = match status.code() {
        Some(code) => format!("код {code}"),
        None => "сигнал".into(),
    };
    let verb = match kind {
        OpKind::Start => "Не удалось запустить песочницу",
        OpKind::Restart => "Не удалось перезапустить контейнеры",
        OpKind::Stop => "Не удалось остановить песочницу",
    };
    let detail = tail
        .iter()
        .rev()
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("error")
                || lower.contains("failed")
                || lower.contains("cannot")
                || lower.contains("unable")
                || lower.contains("denied")
                || lower.contains("не удалось")
        })
        .or_else(|| tail.iter().rev().find(|line| !line.is_empty()));
    match detail {
        Some(line) => format!("{verb} ({code}): {}", clip_line(line, 180)),
        None => format!("{verb} ({code})."),
    }
}

fn terminate_child(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    signal_pid(child.id(), "TERM");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {}
            Err(_) => break,
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn signal_pid(pid: u32, signal: &str) {
    let _ = Process::new("kill")
        .arg(format!("-{signal}"))
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
fn signal_pid(pid: u32, _signal: &str) {
    let _ = Process::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn spawn_line_reader<R: Read + Send + 'static>(mut reader: R, tx: Sender<String>) {
    let _ = thread::Builder::new()
        .name("pi-dev-sandbox-pipe".into())
        .spawn(move || {
            let mut buf = [0u8; 8192];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        for &byte in &buf[..n] {
                            if byte == b'\n' {
                                let line = String::from_utf8_lossy(&pending).to_string();
                                pending.clear();
                                if tx.send(line).is_err() {
                                    return;
                                }
                            } else if byte != b'\r' {
                                pending.push(byte);
                                if pending.len() > 64 * 1024 {
                                    let keep = pending.len() - 8192;
                                    pending.drain(..keep);
                                }
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            if !pending.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&pending).to_string());
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pi-dev-sandbox-backend-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Fake docker CLI: `up`/`down` flip a marker file, `ps` reports the three services
    /// running while the marker exists. All calls are appended to a log file.
    #[cfg(unix)]
    fn fake_docker(root: &Path, log: &Path, state: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = root.join("fake-docker.sh");
        let body = format!(
            r#"#!/bin/sh
echo "$@" >> "{log}"
if [ "$1" = "compose" ]; then
  shift
  while [ $# -gt 0 ]; do
    case "$1" in
      -f|-p|--ansi|--project-directory) shift 2 ;;
      *) break ;;
    esac
  done
  case "$1" in
    up)
      sleep 0.15
      touch "{state}"
      echo "Container pi-dev-sandbox-pi-1 Started"
      echo "Container pi-dev-sandbox-pi-web-1 Started"
      echo "Container pi-dev-sandbox-proxy-1 Started"
      exit 0
      ;;
    down)
      rm -f "{state}"
      echo "Container pi-dev-sandbox-pi-1 Removed"
      exit 0
      ;;
    ps)
      if [ -f "{state}" ]; then
        echo '{{"Service":"pi","State":"running","Health":"","Image":"pi-sandbox"}}'
        echo '{{"Service":"pi-web","State":"running","Health":"","Image":"ghcr.io/agegr/pi-web:latest"}}'
        echo '{{"Service":"proxy","State":"running","Health":"","Image":"nginx:alpine"}}'
      fi
      exit 0
      ;;
  esac
fi
echo "unexpected fake docker call: $*" >&2
exit 1
"#,
            log = log.display(),
            state = state.display(),
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    /// Serializes tests that use fake docker binaries (they spawn many worker threads).
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[cfg(unix)]
    fn wait_events(
        backend: &Backend,
        timeout: Duration,
        mut done: impl FnMut(&[Event]) -> bool,
    ) -> Vec<Event> {
        let deadline = Instant::now() + timeout;
        let mut collected = Vec::new();
        loop {
            collected.extend(backend.drain());
            if done(&collected) || Instant::now() >= deadline {
                return collected;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    fn last_status(events: &[Event]) -> Option<Snapshot> {
        events.iter().rev().find_map(|event| match event {
            Event::Status(snapshot) => Some((**snapshot).clone()),
            _ => None,
        })
    }

    #[cfg(unix)]
    #[test]
    fn worker_drives_start_restart_stop_against_fake_docker() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = temp_root("flow");
        let log = root.join("docker.log");
        let state = root.join("running");
        let fake = fake_docker(&root, &log, &state);
        let paths = Paths::at(root.join("data"));
        let backend = Backend::spawn(paths.clone(), Some(fake));
        let workdir = root.join("work one");
        let workdir2 = root.join("work two");

        backend.send(Command::Bootstrap {
            workdir: workdir.clone(),
        });
        let events = wait_events(&backend, Duration::from_secs(5), |events| {
            last_status(events).is_some_and(|s| s.checked && s.docker_found)
        });
        let snapshot = last_status(&events).expect("bootstrap status");
        assert!(snapshot.checked && snapshot.docker_found);
        assert!(snapshot.error.is_none());
        assert!(!snapshot.any_running());
        assert!(paths.core_dir().join("Dockerfile.pi").is_file());
        let env = std::fs::read_to_string(paths.env_file()).unwrap();
        assert!(env.contains(&format!("WORKSPACE=\"{}\"\n", workdir.display())));

        // Start
        backend.send(Command::Start {
            workdir: workdir.clone(),
        });
        let events = wait_events(&backend, Duration::from_secs(5), |events| {
            events.iter().any(|event| {
                matches!(event, Event::OperationFinished { kind: OpKind::Start, result: Ok(()) })
            })
        });
        assert!(events.iter().any(|event| matches!(event, Event::OperationFinished { kind: OpKind::Start, result: Ok(()) })), "{events:?}");
        let snapshot = last_status(&events).expect("status after start");
        assert!(snapshot.all_running());
        assert!(!snapshot.web_ready, "no HTTP server listens on the web port in tests");
        assert!(events.iter().any(|event| matches!(event, Event::Log(line) if line.contains("Container pi-dev-sandbox-pi-1 Started"))));
        let docker_log = std::fs::read_to_string(&log).unwrap();
        assert!(docker_log.contains("up -d --build --remove-orphans"), "{docker_log}");

        // Restart applies a new working directory and force-recreates containers
        backend.send(Command::Restart {
            workdir: workdir2.clone(),
        });
        let events = wait_events(&backend, Duration::from_secs(5), |events| {
            events.iter().any(|event| {
                matches!(event, Event::OperationFinished { kind: OpKind::Restart, result: Ok(()) })
            })
        });
        assert!(events.iter().any(|event| matches!(event, Event::OperationFinished { kind: OpKind::Restart, result: Ok(()) })), "{events:?}");
        let env = std::fs::read_to_string(paths.env_file()).unwrap();
        assert!(env.contains(&format!("WORKSPACE=\"{}\"\n", workdir2.display())));
        let docker_log = std::fs::read_to_string(&log).unwrap();
        assert!(docker_log.contains("--project-directory"));
        assert!(docker_log.contains("up -d --force-recreate --remove-orphans"), "{docker_log}");

        // Stop
        backend.send(Command::Stop);
        let events = wait_events(&backend, Duration::from_secs(5), |events| {
            events.iter().any(|event| {
                matches!(event, Event::OperationFinished { kind: OpKind::Stop, result: Ok(()) })
            })
        });
        assert!(events.iter().any(|event| matches!(event, Event::OperationFinished { kind: OpKind::Stop, result: Ok(()) })), "{events:?}");
        let snapshot = last_status(&events).expect("status after stop");
        assert!(!snapshot.any_running());
        backend.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn failed_start_reports_the_docker_error_in_russian() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use std::os::unix::fs::PermissionsExt;
        let root = temp_root("fail");
        let script = root.join("docker-fail.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let paths = Paths::at(root.join("data"));
        let backend = Backend::spawn(paths, Some(script));
        let workdir = root.join("work");
        backend.send(Command::Bootstrap {
            workdir: workdir.clone(),
        });
        let events = wait_events(&backend, Duration::from_secs(5), |events| last_status(events).is_some());
        let snapshot = last_status(&events).unwrap();
        assert!(snapshot.docker_daemon_down);
        assert_eq!(
            snapshot.error.as_deref(),
            Some("Docker не запущен. Запустите Docker Desktop и повторите попытку.")
        );
        backend.send(Command::Start { workdir });
        let events = wait_events(&backend, Duration::from_secs(5), |events| {
            events.iter().any(|event| matches!(event, Event::OperationFinished { .. }))
        });
        let finished = events.iter().find_map(|event| match event {
            Event::OperationFinished { kind: OpKind::Start, result } => Some(result.clone()),
            _ => None,
        });
        assert_eq!(
            finished,
            Some(Err("Docker не запущен. Запустите Docker Desktop и повторите попытку.".into()))
        );
        backend.shutdown();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn daemon_down_texts_are_recognised() {
        assert!(docker_daemon_down(
            "Cannot connect to the Docker daemon at unix:///Users/paul/.docker/run/docker.sock. Is the docker daemon running?"
        ));
        assert!(docker_daemon_down("error during connect: Get http://docker: dial unix: no such file"));
        assert!(!docker_daemon_down("no such service: pi"));
    }
}
