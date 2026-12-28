//! Opens a terminal window attached to the `pi` container with the Pi agent running.

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};

use crate::paths::{self, Paths};

/// Script in the data directory that the terminal executes.
pub fn script_path(paths: &Paths) -> PathBuf {
    paths.root.join("open-pi-terminal.command")
}

/// Quotes a value for a POSIX shell.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Shell script that enters the `pi` service and starts `pi` in the mounted workspace.
pub fn script_body(paths: &Paths, docker: &Path) -> String {
    let docker = shell_quote(&docker.display().to_string());
    let compose = shell_quote(&paths.compose_file().display().to_string());
    let project_dir = shell_quote(&paths.root.display().to_string());
    let path = shell_quote(&paths::augmented_path().to_string_lossy());
    format!(
        "#!/bin/sh\n\
export PATH={path}:\"$PATH\"\n\
exec {docker} compose -f {compose} --project-directory {project_dir} -p {project} exec pi pi\n",
        project = shell_quote(paths::PROJECT_NAME),
    )
}

/// Writes the script and opens it in a terminal emulator; on macOS that is Terminal.app.
pub fn open_pi(paths: &Paths) -> Result<(), String> {
    let docker = paths::find_docker().ok_or_else(|| {
        "Docker не найден. Установите Docker Desktop и повторите попытку.".to_string()
    })?;
    let script = script_path(paths);
    if let Some(parent) = script.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("не удалось создать каталог {}: {e}", parent.display()))?;
    }
    std::fs::write(&script, script_body(paths, &docker))
        .map_err(|e| format!("не удалось записать {}: {e}", script.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("не удалось сделать скрипт исполняемым: {e}"))?;
    }
    launch_terminal(&script)
}

#[cfg(target_os = "macos")]
fn launch_terminal(script: &Path) -> Result<(), String> {
    let out = Process::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(script)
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
fn launch_terminal(script: &Path) -> Result<(), String> {
    const TERMINALS: &[(&str, &[&str])] = &[
        ("x-terminal-emulator", &["-e"]),
        ("gnome-terminal", &["--"]),
        ("konsole", &["-e"]),
        ("xfce4-terminal", &["-e"]),
        ("xterm", &["-e"]),
    ];
    for (program, args) in TERMINALS {
        let spawned = Process::new(program)
            .args(*args)
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if spawned.is_ok() {
            return Ok(());
        }
    }
    Err("не найден эмулятор терминала (x-terminal-emulator, gnome-terminal, konsole, xterm)".into())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn launch_terminal(_script: &Path) -> Result<(), String> {
    Err("открытие терминала не поддерживается на этой платформе".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_enters_compose_pi_service_and_starts_pi() {
        let paths = Paths::at("/tmp/pi data/root");
        let body = script_body(&paths, Path::new("/opt/homebrew/bin/docker"));
        assert!(body.starts_with("#!/bin/sh\n"));
        assert!(body.contains("export PATH='"));
        assert!(body.contains(
            "exec '/opt/homebrew/bin/docker' compose -f '/tmp/pi data/root/docker-compose.yaml' --project-directory '/tmp/pi data/root' -p 'pi-dev-sandbox' exec pi pi"
        ), "{body}");
    }

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("a'b c"), "'a'\\''b c'");
    }
}
