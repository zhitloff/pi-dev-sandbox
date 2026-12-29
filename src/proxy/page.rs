//! Editable view of `core/nginx-proxy.conf`: servers, locations and the raw file.

use std::path::PathBuf;

use rune::TextEdit;

use crate::nginx::{Directive, LocationVm, NginxDocument, ServerVm};
use crate::paths::Paths;

fn form_text(value: &str) -> TextEdit {
    TextEdit::new(value)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorMode {
    #[default]
    Form,
    Raw,
}

#[derive(Default)]
pub struct ProxyPage {
    conf_path: Option<PathBuf>,
    pub mode: EditorMode,
    pub doc: Option<NginxDocument>,
    pub servers: Vec<ServerForm>,
    pub selected: usize,
    pub raw: TextEdit,
    /// Text of the raw editor when the mode was entered; distinguishes mode switching from edits.
    raw_baseline: String,
    pub dirty: bool,
    pub error: Option<String>,
    pub load_error: Option<String>,
    pub warnings: Vec<String>,
    /// Server deletion waits for confirmation in a modal dialog.
    pub pending_delete: Option<usize>,
}

pub struct ServerForm {
    /// Fields are editable only after pressing "Редактировать".
    pub editing: bool,
    pub origin: Option<Directive>,
    pub listen: TextEdit,
    pub server_name: TextEdit,
    pub extra: TextEdit,
    pub locations: Vec<LocationForm>,
}

impl ServerForm {
    pub fn blank() -> Self {
        Self {
            // A new server is ready to be filled in right away.
            editing: true,
            origin: None,
            listen: form_text("8080"),
            server_name: form_text("localhost"),
            extra: form_text(""),
            locations: vec![LocationForm::blank()],
        }
    }

    /// The built-in Pi Web proxy (`proxy_pass http://pi-web:30141`) is always present:
    /// it is hidden from the form so the UI route cannot be accidentally broken.
    pub fn is_fixed(&self) -> bool {
        self.locations.iter().any(|location| {
            let target = location.proxy_pass.text.trim().to_ascii_lowercase();
            target.starts_with("http://pi-web:") || target.starts_with("https://pi-web:")
        })
    }
}

pub struct LocationForm {
    pub origin: Option<Directive>,
    pub path: TextEdit,
    pub proxy_pass: TextEdit,
    pub host_header: TextEdit,
    pub http_version_11: bool,
    pub buffering_off: bool,
    pub extra: TextEdit,
}

impl LocationForm {
    pub fn blank() -> Self {
        Self {
            origin: None,
            path: form_text("/"),
            proxy_pass: form_text("http://host.docker.internal:8080"),
            host_header: form_text("$host"),
            http_version_11: false,
            buffering_off: false,
            extra: form_text(""),
        }
    }
}

impl ProxyPage {
    /// Loads `<data>/core/nginx-proxy.conf`; falls back to the embedded default when missing.
    pub fn load(&mut self, paths: &Paths) {
        let path = paths.core_dir().join("nginx-proxy.conf");
        self.conf_path = Some(path.clone());
        self.pending_delete = None;
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                crate::core::NGINX_CONF.to_string()
            }
            Err(err) => {
                self.doc = None;
                self.load_error = Some(format!("не удалось прочитать {}: {err}", path.display()));
                self.raw = form_text("");
                self.raw_baseline.clear();
                self.servers.clear();
                self.dirty = false;
                return;
            }
        };
        match NginxDocument::parse(&text) {
            Ok(document) => {
                self.adopt(document, &text);
                self.load_error = None;
            }
            Err(error) => {
                self.doc = None;
                self.servers.clear();
                self.raw = form_text(&text);
                self.raw_baseline = text;
                self.load_error = Some(error.to_string());
                self.dirty = false;
            }
        }
    }

    fn adopt(&mut self, document: NginxDocument, raw_text: &str) {
        self.servers = document
            .servers()
            .into_iter()
            .map(ServerForm::from)
            .collect();
        self.select_visible_or_first();
        self.raw = form_text(raw_text);
        self.raw_baseline = raw_text.to_string();
        self.doc = Some(document);
        self.dirty = false;
        self.error = None;
        self.warnings.clear();
    }

    /// Servers the user sees: the built-in Pi Web block is fixed and hidden.
    pub fn visible_servers(&self) -> impl Iterator<Item = (usize, &ServerForm)> {
        self.servers
            .iter()
            .enumerate()
            .filter(|(_, server)| !server.is_fixed())
    }

    pub fn visible_count(&self) -> usize {
        self.visible_servers().count()
    }

    /// Current card: the selected visible server or the first visible one.
    pub fn selection(&self) -> Option<(usize, &ServerForm)> {
        self.visible_servers()
            .find(|(index, _)| *index == self.selected)
            .or_else(|| self.visible_servers().next())
    }

    /// Adds a blank server and opens it for editing.
    pub fn add_blank(&mut self) {
        let index = self.servers.len();
        self.servers.push(ServerForm::blank());
        self.selected = index;
        self.dirty = true;
    }

    fn select_visible_or_first(&mut self) {
        let visible = self
            .servers
            .get(self.selected)
            .is_some_and(|server| !server.is_fixed());
        if visible {
            return;
        }
        let first = self
            .visible_servers()
            .next()
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.selected = first;
    }

    pub fn enter_raw_mode(&mut self) {
        if let Some(mut document) = self.doc.clone() {
            let servers = match self.server_vms() {
                Ok(servers) => servers,
                Err(error) => {
                    self.error = Some(error);
                    return;
                }
            };
            if let Err(error) = document.apply(&servers) {
                self.error = Some(error.to_string());
                return;
            }
            let rendered = document.render();
            self.raw = form_text(&rendered);
            self.raw_baseline = rendered;
            self.doc = Some(document);
            self.error = None;
        }
        self.mode = EditorMode::Raw;
    }

    pub fn enter_form_mode(&mut self) {
        let was_dirty = self.dirty;
        let raw_changed = self.raw.text != self.raw_baseline;
        if !self.raw.text.trim().is_empty() {
            match NginxDocument::parse(&self.raw.text) {
                Ok(document) => {
                    let text = self.raw.text.clone();
                    self.adopt(document, &text);
                }
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            }
        }
        self.dirty = was_dirty || raw_changed;
        self.mode = EditorMode::Form;
    }

    pub fn server_vms(&self) -> Result<Vec<ServerVm>, String> {
        let mut servers = Vec::with_capacity(self.servers.len());
        for form in &self.servers {
            let mut server = ServerVm::default();
            server.set_origin(form.origin.clone());
            server.listen = form.listen.text.trim().to_string();
            server.server_name = form.server_name.text.trim().to_string();
            server.extra_directives = form.extra.text.clone();
            for location in &form.locations {
                let mut vm = LocationVm::default();
                vm.set_origin(location.origin.clone());
                vm.path = location.path.text.trim().to_string();
                vm.proxy_pass = location.proxy_pass.text.trim().to_string();
                vm.host_header = location.host_header.text.trim().to_string();
                vm.http_version_11 = location.http_version_11;
                vm.buffering_off = location.buffering_off;
                vm.extra_directives = location.extra.text.clone();
                server.locations.push(vm);
            }
            servers.push(server);
        }
        Ok(servers)
    }

    /// Server label for the confirmation dialog: its listening port.
    pub fn server_label(&self, index: usize) -> String {
        let Some(server) = self.servers.get(index) else {
            return "Без имени".into();
        };
        let listen = server.listen.text.trim();
        if listen.is_empty() {
            "Без порта".into()
        } else {
            format!(":{listen}")
        }
    }

    /// Applies the server deletion confirmed in the modal dialog.
    pub fn confirm_delete(&mut self) {
        let Some(index) = self.pending_delete.take() else {
            return;
        };
        if index < self.servers.len() {
            self.servers.remove(index);
            self.selected = self.selected.min(self.servers.len().saturating_sub(1));
            self.select_visible_or_first();
            self.dirty = true;
        }
    }

    pub fn validate(&mut self) {
        if self.mode == EditorMode::Raw {
            match NginxDocument::parse(&self.raw.text) {
                Ok(document) => {
                    self.warnings = document.validate(&document.servers());
                    self.error = None;
                }
                Err(error) => {
                    self.warnings.clear();
                    self.error = Some(error.to_string());
                }
            }
            return;
        }
        let Ok(servers) = self.server_vms() else {
            self.warnings = vec!["Не удалось собрать серверы из формы.".into()];
            return;
        };
        self.warnings = self
            .doc
            .as_ref()
            .map(|document| document.validate(&servers))
            .unwrap_or_default();
    }

    pub fn save(&mut self) -> Result<(), String> {
        let path = self
            .conf_path
            .clone()
            .ok_or_else(|| "Файл nginx-proxy.conf не загружен".to_string())?;
        let (rendered, warnings) = if self.mode == EditorMode::Raw {
            let document = NginxDocument::parse(&self.raw.text)
                .map_err(|error| format!("nginx-proxy.conf: {error}"))?;
            let warnings = document.validate(&document.servers());
            (self.raw.text.clone(), warnings)
        } else {
            let servers = self.server_vms()?;
            let mut document = self
                .doc
                .clone()
                .ok_or_else(|| "nginx-proxy.conf не загружен".to_string())?;
            document
                .apply(&servers)
                .map_err(|error| error.to_string())?;
            let warnings = document.validate(&servers);
            (document.render(), warnings)
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("не удалось создать {}: {err}", parent.display()))?;
        }
        std::fs::write(&path, &rendered)
            .map_err(|err| format!("не удалось записать {}: {err}", path.display()))?;
        self.adopt(
            NginxDocument::parse(&rendered).map_err(|error| error.to_string())?,
            &rendered,
        );
        self.warnings = warnings;
        Ok(())
    }
}

impl From<ServerVm> for ServerForm {
    fn from(server: ServerVm) -> Self {
        let origin = server.origin().cloned();
        Self {
            editing: false,
            origin,
            listen: form_text(&server.listen),
            server_name: form_text(&server.server_name),
            extra: form_text(&server.extra_directives),
            locations: server
                .locations
                .into_iter()
                .map(|location| LocationForm {
                    origin: location.origin().cloned(),
                    path: form_text(&location.path),
                    proxy_pass: form_text(&location.proxy_pass),
                    host_header: form_text(&location.host_header),
                    http_version_11: location.http_version_11,
                    buffering_off: location.buffering_off,
                    extra: form_text(&location.extra_directives),
                })
                .collect(),
        }
    }
}

/// Path of the live nginx config inside the application data directory.
pub fn nginx_conf_path(paths: &Paths) -> PathBuf {
    paths.core_dir().join("nginx-proxy.conf")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::NGINX_CONF;
    use crate::paths::Paths;

    fn temp_paths(tag: &str) -> Paths {
        let dir = std::env::temp_dir().join(format!(
            "pi-dev-sandbox-proxy-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Paths::at(dir)
    }

    #[test]
    fn load_falls_back_to_embedded_config_and_hides_pi_web() {
        let paths = temp_paths("load");
        let mut page = ProxyPage::default();
        page.load(&paths);
        assert!(page.load_error.is_none());
        assert_eq!(page.servers.len(), 3);
        assert_eq!(page.visible_count(), 2);
        assert_eq!(page.selection().map(|(i, _)| i), Some(0));
        assert!(page.servers[2].is_fixed());
        assert_eq!(page.raw.text, NGINX_CONF);
    }

    #[test]
    fn saving_form_keeps_comments_and_fixed_server() {
        let paths = temp_paths("save");
        let mut page = ProxyPage::default();
        page.load(&paths);
        page.add_blank();
        let added = page.servers.last_mut().unwrap();
        added.listen = TextEdit::new("1234");
        added.server_name = TextEdit::new("proxy");
        added.locations[0].proxy_pass = TextEdit::new("http://host.docker.internal:1234");
        added.locations[0].host_header = TextEdit::new("127.0.0.1");
        added.locations[0].http_version_11 = true;
        added.locations[0].buffering_off = true;
        page.save().unwrap();

        let path = paths.core_dir().join("nginx-proxy.conf");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("listen 1234;"));
        assert!(text.contains("proxy_pass http://host.docker.internal:1234;"));
        assert!(text.contains("listen 30141;"));
        assert!(text.contains("proxy_pass http://pi-web:30141;"));
        assert!(text.contains("# Проксирование локальной LLM"));
        assert!(text.contains("Сервер может принимать только loopback Host"));
        assert!(text.contains("# Публикация Pi Web"));
        assert!(text.contains("# SSE и стриминг ответов Pi Web не буферизуем"));
        assert!(text.contains("if ($request_uri = /)"));
        assert!(text.contains("\"\" close;"));
        assert!(!page.dirty);
        let document = NginxDocument::parse(&text).unwrap();
        assert_eq!(document.servers().len(), 4);
        let _ = std::fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn raw_mode_round_trips_and_reports_syntax_errors() {
        let paths = temp_paths("raw");
        let mut page = ProxyPage::default();
        page.load(&paths);
        page.enter_raw_mode();
        assert_eq!(page.mode, EditorMode::Raw);
        page.raw = TextEdit::new("events {\n}\n\nhttp {\n    server {\n        listen 9999;\n");
        assert!(page.save().is_err());
        assert!(page.error.is_none());
        page.raw = TextEdit::new(
            "events {\n}\n\nhttp {\n    server {\n        listen 9999;\n        server_name _;\n        location / {\n            proxy_pass http://host.docker.internal:9999;\n        }\n    }\n}\n",
        );
        page.save().unwrap();
        page.enter_form_mode();
        assert_eq!(page.mode, EditorMode::Form);
        assert_eq!(page.servers.len(), 1);
        assert_eq!(page.servers[0].listen.text, "9999");
        let _ = std::fs::remove_dir_all(&paths.root);
    }
}
