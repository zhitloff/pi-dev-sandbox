//! Shared test fixtures.

use crate::protocol::Snapshot;

/// Snapshot of a checked sandbox with all three services running.
pub fn snapshot_running(web_ready: bool) -> Snapshot {
    let mut snapshot = Snapshot::with_names();
    snapshot.checked = true;
    snapshot.docker_found = true;
    snapshot.docker_app = true;
    for service in &mut snapshot.services {
        service.state = "running".into();
    }
    snapshot.web_ready = web_ready;
    snapshot
}
