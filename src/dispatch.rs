use crate::audit;
use crate::desired_state;
use crate::envelope::Envelope;
use crate::outbox;
use crate::policy;
use crate::project_status::ProjectStatus;
use crate::reconciler;
use crate::status_store;

pub trait ControlProcessor {
    fn handle(&self, env: Envelope) -> Result<(), String>;
}

#[derive(Clone)]
pub struct DefaultProcessor {
    policy_path: String,
    state_dir: String,
    docker_socket_path: String,
    outbox: outbox::OutboxConfig,
    update_signing_key_path: String,
    update_signing_keys_dir: String,
    max_clock_skew_ms: u64,
}

impl DefaultProcessor {
    pub fn new(
        policy_path: String,
        state_dir: String,
        docker_socket_path: String,
        outbox: outbox::OutboxConfig,
        update_signing_key_path: String,
        update_signing_keys_dir: String,
        max_clock_skew_ms: u64,
    ) -> Self {
        Self {
            policy_path,
            state_dir,
            docker_socket_path,
            outbox,
            update_signing_key_path,
            update_signing_keys_dir,
            max_clock_skew_ms,
        }
    }
}

impl ControlProcessor for DefaultProcessor {
    fn handle(&self, env: Envelope) -> Result<(), String> {
        match env.r#type.as_str() {
            "desired_state_update" => {
                let policy = policy::load_policy(&self.policy_path)?;
                let projects =
                    desired_state::apply_desired_state(&env.payload, &policy, &self.state_dir)?;
                for project in projects {
                    let id = project
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown");
                    let kind = project
                        .get("kind")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown");
                    match reconciler::reconcile_project(
                        &project,
                        &self.docker_socket_path,
                        &self.state_dir,
                    ) {
                        Ok(status) => {
                            let _ = status_store::write_status(&self.state_dir, &status);
                            let _ = audit::append_event(
                                &self.state_dir,
                                id,
                                kind,
                                "success",
                                "applied",
                            );
                            if let Err(err) = outbox::enqueue_project_status(&self.outbox, &status)
                            {
                                eprintln!("outbox project status enqueue failed: {err}");
                            }
                            if let Err(err) = outbox::enqueue_audit(
                                &self.outbox,
                                &audit_event(id, kind, "success", "applied"),
                            ) {
                                eprintln!("outbox audit enqueue failed: {err}");
                            }
                        }
                        Err(err) => {
                            let status = ProjectStatus::new_error(id, kind, &err);
                            let _ = status_store::write_status(&self.state_dir, &status);
                            let _ = audit::append_event(&self.state_dir, id, kind, "error", &err);
                            if let Err(err) = outbox::enqueue_project_status(&self.outbox, &status)
                            {
                                eprintln!("outbox project status enqueue failed: {err}");
                            }
                            if let Err(err) = outbox::enqueue_audit(
                                &self.outbox,
                                &audit_event(id, kind, "error", &err),
                            ) {
                                eprintln!("outbox audit enqueue failed: {err}");
                            }
                            return Err(err);
                        }
                    }
                }
                Ok(())
            }
            "update_available" => {
                let manifest: crate::update_manifest::UpdateManifest =
                    serde_json::from_value(env.payload)
                        .map_err(|_| "invalid update manifest payload".to_string())?;
                let keys = crate::keystore::KeyStore::load_from_file(&self.update_signing_key_path)
                    .or_else(|_| {
                        crate::keystore::KeyStore::load_from_dir(&self.update_signing_keys_dir)
                    })
                    .unwrap_or_default();
                if keys.keys.is_empty() {
                    return Err("no update signing keys loaded".to_string());
                }
                crate::update_manifest::verify_manifest(
                    &manifest,
                    &keys,
                    self.max_clock_skew_ms,
                    env!("CARGO_PKG_VERSION"),
                )?;
                let path = crate::update_manifest::store_pending(&self.state_dir, &manifest)?;
                let ts = time::OffsetDateTime::now_utc()
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_else(|_| "".to_string());
                let payload = crate::update_status::UpdateStatus {
                    agent_id: env.agent_id.clone(),
                    agent_version: env!("CARGO_PKG_VERSION").to_string(),
                    ts,
                    status: "verified".to_string(),
                    message: format!("update manifest verified: {}", path),
                };
                let _ = outbox::enqueue_update_status(&self.outbox, &payload);
                Ok(())
            }
            "tunnel_request" => {
                let path = crate::tunnel::store_request(&self.state_dir, &env.payload)?;
                let event = audit_event(
                    &env.agent_id,
                    "tunnel",
                    "received",
                    &format!("stored: {path}"),
                );
                let _ = outbox::enqueue_audit(&self.outbox, &event);
                Ok(())
            }
            _ => Err("unsupported envelope type".to_string()),
        }
    }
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
