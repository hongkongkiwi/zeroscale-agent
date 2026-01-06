use crate::outbox::OutboxConfig;
use crate::reporter;
use crate::state;
use serde_json::json;
use std::time::Duration;

use crate::tls_client;
pub fn start_transport(cfg: TransportClientConfig, outbox_cfg: OutboxConfig) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("transport runtime");
        rt.block_on(async move {
            loop {
                if let Err(err) = send_once(&cfg, &outbox_cfg).await {
                    eprintln!("transport send failed: {err}");
                }
                tokio::time::sleep(Duration::from_secs(cfg.batch_interval_secs)).await;
            }
        });
    });
}

#[derive(Clone)]
pub struct TransportClientConfig {
    pub batch_interval_secs: u64,
    pub endpoint_url: String,
    pub ca_path: String,
    pub client_cert_path: String,
    pub client_key_path: String,
    pub state_path: String,
    pub agent_id: String,
}

async fn send_once(cfg: &TransportClientConfig, outbox_cfg: &OutboxConfig) -> Result<(), String> {
    if cfg.endpoint_url.is_empty() {
        return Ok(());
    }
    let batch = reporter::build_batch(outbox_cfg)?;
    if batch.payloads.is_empty() {
        return Ok(());
    }
    let client =
        tls_client::build_mtls_client(&cfg.ca_path, &cfg.client_cert_path, &cfg.client_key_path)?;
    let mut envelope = Vec::new();
    for (file, payload) in batch.files.iter().zip(batch.payloads.iter()) {
        let kind = type_from_filename(file)?;
        envelope.push(json!({ "type": kind, "payload": payload }));
    }
    let resp = client
        .post(&cfg.endpoint_url)
        .header("X-Zeroscale-Agent-ID", &cfg.agent_id)
        .json(&envelope)
        .send()
        .await
        .map_err(|e| format!("transport send: {e}"))?;
    if resp.status().is_success() {
        reporter::mark_delivered(&batch)?;
        let ts = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_else(|_| "".to_string());
        let _ = state::update_transport_success(&cfg.state_path, &ts);
        return Ok(());
    }
    let msg = format!("transport status {}", resp.status());
    let _ = state::update_transport_error(&cfg.state_path, &msg);
    Err(msg)
}

fn type_from_filename(path: &str) -> Result<&'static str, String> {
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if name.starts_with("status-") {
        return Ok("status_update");
    }
    if name.starts_with("audit-") {
        return Ok("audit_event");
    }
    if name.starts_with("heartbeat-") {
        return Ok("heartbeat");
    }
    if name.starts_with("project_status-") {
        return Ok("project_status_update");
    }
    if name.starts_with("update_status-") {
        return Ok("update_status");
    }
    Err("unknown outbox type".to_string())
}
