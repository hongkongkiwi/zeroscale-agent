use crate::dispatch::ControlProcessor;
use crate::envelope::{parse_and_verify_with, EnvelopeVerifier};
use crate::tls_client;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub struct ControlPollConfig {
    pub enabled: bool,
    pub interval_secs: u64,
    pub endpoint_url: String,
    pub ca_path: String,
    pub client_cert_path: String,
    pub client_key_path: String,
}

pub fn start_poll(
    cfg: ControlPollConfig,
    verifier: Arc<dyn EnvelopeVerifier + Send + Sync>,
    processor: Arc<dyn ControlProcessor + Send + Sync>,
) {
    if !cfg.enabled {
        return;
    }
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("control poll runtime");
        rt.block_on(async move {
            loop {
                if let Err(err) = poll_once(&cfg, verifier.clone(), processor.clone()).await {
                    eprintln!("control poll failed: {err}");
                }
                tokio::time::sleep(Duration::from_secs(cfg.interval_secs)).await;
            }
        });
    });
}

async fn poll_once(
    cfg: &ControlPollConfig,
    verifier: Arc<dyn EnvelopeVerifier + Send + Sync>,
    processor: Arc<dyn ControlProcessor + Send + Sync>,
) -> Result<(), String> {
    if cfg.endpoint_url.is_empty() {
        return Ok(());
    }
    let client =
        tls_client::build_mtls_client(&cfg.ca_path, &cfg.client_cert_path, &cfg.client_key_path)?;
    let resp = client
        .get(&cfg.endpoint_url)
        .send()
        .await
        .map_err(|e| format!("control poll request: {e}"))?;
    if resp.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(());
    }
    if !resp.status().is_success() {
        return Err(format!("control poll status {}", resp.status()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("control poll json: {e}"))?;
    let envelopes = body
        .as_array()
        .ok_or_else(|| "control poll expects array".to_string())?;
    for env in envelopes {
        let raw = serde_json::to_string(env).map_err(|e| format!("control poll json: {e}"))?;
        let env = parse_and_verify_with(verifier.as_ref(), &raw).map_err(|e| format!("{e}"))?;
        if let Err(err) = processor.handle(env) {
            eprintln!("control poll handle failed: {err}");
        }
    }
    Ok(())
}
