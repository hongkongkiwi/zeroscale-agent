use crate::audit;
use crate::desired_state;
use crate::outbox;
use crate::policy;
use crate::project_status::ProjectStatus;
use crate::reconciler;
use crate::status_store;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::time::{Duration, Instant};

pub fn start_periodic(
    state_dir: String,
    policy_path: String,
    docker_socket_path: String,
    outbox: outbox::OutboxConfig,
    interval_secs: u64,
    backoff_base_secs: u64,
    backoff_max_secs: u64,
) {
    std::thread::spawn(move || {
        let mut backoff = BackoffState::new(backoff_base_secs, backoff_max_secs);
        loop {
            let _ = run_once(
                &state_dir,
                &policy_path,
                &docker_socket_path,
                &outbox,
                &mut backoff,
            );
            std::thread::sleep(Duration::from_secs(interval_secs));
        }
    });
}

fn run_once(
    state_dir: &str,
    policy_path: &str,
    docker_socket: &str,
    outbox: &outbox::OutboxConfig,
    backoff: &mut BackoffState,
) -> Result<(), String> {
    let desired_dir = format!("{}/desired", state_dir);
    let dir = match fs::read_dir(&desired_dir) {
        Ok(d) => d,
        Err(_) => return Ok(()),
    };
    let policy = policy::load_policy(policy_path)?;

    for entry in dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let data = match fs::read_to_string(&path) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let project: Value = match serde_json::from_str(&data) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let id = project
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let kind = project
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        if !backoff.is_ready(id) {
            continue;
        }
        if let Err(err) = desired_state::validate_project(&project, &policy) {
            let status = ProjectStatus::new_error(id, kind, &err);
            let _ = status_store::write_status(state_dir, &status);
            let _ = audit::append_event(state_dir, id, kind, "error", &err);
            if let Err(err) = outbox::enqueue_project_status(outbox, &status) {
                eprintln!("outbox project status enqueue failed: {err}");
            }
            if let Err(err) = outbox::enqueue_audit(outbox, &audit_event(id, kind, "error", &err)) {
                eprintln!("outbox audit enqueue failed: {err}");
            }
            backoff.record_failure(id);
            continue;
        }
        match reconciler::reconcile_project(&project, docker_socket, state_dir) {
            Ok(status) => {
                backoff.record_success(id);
                let _ = status_store::write_status(state_dir, &status);
                let _ = audit::append_event(state_dir, id, kind, "success", "reconciled");
                if let Err(err) = outbox::enqueue_project_status(outbox, &status) {
                    eprintln!("outbox project status enqueue failed: {err}");
                }
                if let Err(err) =
                    outbox::enqueue_audit(outbox, &audit_event(id, kind, "success", "reconciled"))
                {
                    eprintln!("outbox audit enqueue failed: {err}");
                }
            }
            Err(err) => {
                backoff.record_failure(id);
                let status = ProjectStatus::new_error(id, kind, &err);
                let _ = status_store::write_status(state_dir, &status);
                let _ = audit::append_event(state_dir, id, kind, "error", &err);
                if let Err(err) = outbox::enqueue_project_status(outbox, &status) {
                    eprintln!("outbox project status enqueue failed: {err}");
                }
                if let Err(err) =
                    outbox::enqueue_audit(outbox, &audit_event(id, kind, "error", &err))
                {
                    eprintln!("outbox audit enqueue failed: {err}");
                }
            }
        }
    }
    Ok(())
}

struct BackoffState {
    base: u64,
    max: u64,
    failures: HashMap<String, u32>,
    next_allowed: HashMap<String, Instant>,
}

impl BackoffState {
    fn new(base: u64, max: u64) -> Self {
        Self {
            base: base.max(1),
            max: max.max(1),
            failures: HashMap::new(),
            next_allowed: HashMap::new(),
        }
    }

    fn is_ready(&self, id: &str) -> bool {
        match self.next_allowed.get(id) {
            Some(when) => Instant::now() >= *when,
            None => true,
        }
    }

    fn record_success(&mut self, id: &str) {
        self.failures.remove(id);
        self.next_allowed.remove(id);
    }

    fn record_failure(&mut self, id: &str) {
        let count = self.failures.entry(id.to_string()).or_insert(0);
        *count = count.saturating_add(1);
        let delay = backoff_delay(self.base, self.max, *count);
        self.next_allowed
            .insert(id.to_string(), Instant::now() + Duration::from_secs(delay));
    }
}

fn backoff_delay(base: u64, max: u64, failures: u32) -> u64 {
    let shift = failures.min(10);
    let exp = 1u64.checked_shl(shift).unwrap_or(u64::MAX);
    let delay = base.saturating_mul(exp);
    delay.min(max)
}

fn audit_event(project_id: &str, kind: &str, outcome: &str, message: &str) -> audit::AuditEvent {
    let ts = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "".to_string());
    audit::AuditEvent {
        ts,
        project_id: project_id.to_string(),
        kind: kind.to_string(),
        action: "reconcile".to_string(),
        outcome: outcome.to_string(),
        message: message.to_string(),
    }
}
