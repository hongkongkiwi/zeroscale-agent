use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    pub agent_id: String,
    pub server_url: String,
    pub state_dir: String,
    pub policy_path: String,
    pub docker_socket_path: String,
    pub server_signing_key_path: String,
    pub server_signing_keys_dir: String,
    pub update_signing_key_path: String,
    pub update_signing_keys_dir: String,
    pub max_clock_skew_ms: u64,
    pub nonce_ttl_ms: u64,
    pub allow_unsigned: bool,
    pub status_interval_secs: u64,
    pub reconcile_interval_secs: u64,
    pub reconcile_backoff_base_secs: u64,
    pub reconcile_backoff_max_secs: u64,
    pub control: ControlConfig,
    pub report: ReportConfig,
    pub transport: TransportConfig,
    pub control_poll: ControlPollConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlConfig {
    pub unix_socket_path: String,
    pub unix_socket_gid: Option<u32>,
    pub unix_allowed_uids: Vec<u32>,
    pub unix_allowed_gids: Vec<u32>,
    pub https_enabled: bool,
    pub https_listen: String,
    pub https_cert_path: String,
    pub https_key_path: String,
    pub https_ca_path: String,
    pub https_client_allowlist: Vec<String>,
    pub max_body_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportConfig {
    pub outbox_dir: String,
    pub max_batch_size: u32,
    pub max_queue_bytes: u64,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            agent_id: "".to_string(),
            server_url: "".to_string(),
            state_dir: "/var/lib/zeroscale-agent/state".to_string(),
            policy_path: "/etc/zeroscale/policy.json".to_string(),
            docker_socket_path: "/var/run/docker.sock".to_string(),
            server_signing_key_path: "/etc/zeroscale/server_signing_key.b64".to_string(),
            server_signing_keys_dir: "/etc/zeroscale/signing_keys".to_string(),
            update_signing_key_path: "/etc/zeroscale/update_signing_key.b64".to_string(),
            update_signing_keys_dir: "/etc/zeroscale/update_signing_keys".to_string(),
            max_clock_skew_ms: 30_000,
            nonce_ttl_ms: 60_000,
            allow_unsigned: false,
            status_interval_secs: 30,
            reconcile_interval_secs: 60,
            reconcile_backoff_base_secs: 5,
            reconcile_backoff_max_secs: 300,
            control: ControlConfig::default(),
            report: ReportConfig::default(),
            transport: TransportConfig::default(),
            control_poll: ControlPollConfig::default(),
        }
    }
}

impl Default for ControlConfig {
    fn default() -> Self {
        Self {
            unix_socket_path: "/var/run/zeroscale-agent/control.sock".to_string(),
            unix_socket_gid: None,
            unix_allowed_uids: Vec::new(),
            unix_allowed_gids: Vec::new(),
            https_enabled: false,
            https_listen: "127.0.0.1:9443".to_string(),
            https_cert_path: "/etc/zeroscale/https.crt".to_string(),
            https_key_path: "/etc/zeroscale/https.key".to_string(),
            https_ca_path: "/etc/zeroscale/https-ca.crt".to_string(),
            https_client_allowlist: Vec::new(),
            max_body_bytes: 1_048_576,
        }
    }
}

impl Default for ReportConfig {
    fn default() -> Self {
        Self {
            outbox_dir: "/var/lib/zeroscale-agent/state/outbox".to_string(),
            max_batch_size: 50,
            max_queue_bytes: 10 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlPollConfig {
    pub enabled: bool,
    pub interval_secs: u64,
    pub endpoint_url: String,
    pub ca_path: String,
    pub client_cert_path: String,
    pub client_key_path: String,
}

impl Default for ControlPollConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_secs: 5,
            endpoint_url: "".to_string(),
            ca_path: "/etc/zeroscale/transport-ca.crt".to_string(),
            client_cert_path: "/etc/zeroscale/transport.crt".to_string(),
            client_key_path: "/etc/zeroscale/transport.key".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransportConfig {
    pub enabled: bool,
    pub batch_interval_secs: u64,
    pub endpoint_url: String,
    pub ca_path: String,
    pub client_cert_path: String,
    pub client_key_path: String,
}

impl Default for TransportConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            batch_interval_secs: 5,
            endpoint_url: "".to_string(),
            ca_path: "/etc/zeroscale/transport-ca.crt".to_string(),
            client_cert_path: "/etc/zeroscale/transport.crt".to_string(),
            client_key_path: "/etc/zeroscale/transport.key".to_string(),
        }
    }
}

impl AgentConfig {
    pub fn load(path: Option<String>) -> Result<Self, String> {
        let mut cfg = if let Some(p) = path {
            load_from_file(&p)?
        } else if let Ok(p) = env::var("ZEROSCALE_CONFIG") {
            load_from_file(&p)?
        } else {
            AgentConfig::default()
        };

        if let Ok(v) = env::var("ZEROSCALE_AGENT_ID") {
            cfg.agent_id = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_SERVER_URL") {
            cfg.server_url = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_STATE_DIR") {
            cfg.state_dir = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_POLICY_PATH") {
            cfg.policy_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_DOCKER_SOCKET") {
            cfg.docker_socket_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_SIGNING_KEY_PATH") {
            cfg.server_signing_key_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_SIGNING_KEYS_DIR") {
            cfg.server_signing_keys_dir = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_UPDATE_SIGNING_KEY_PATH") {
            cfg.update_signing_key_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_UPDATE_SIGNING_KEYS_DIR") {
            cfg.update_signing_keys_dir = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_MAX_CLOCK_SKEW_MS") {
            cfg.max_clock_skew_ms = v.parse().unwrap_or(cfg.max_clock_skew_ms);
        }
        if let Ok(v) = env::var("ZEROSCALE_NONCE_TTL_MS") {
            cfg.nonce_ttl_ms = v.parse().unwrap_or(cfg.nonce_ttl_ms);
        }
        if let Ok(v) = env::var("ZEROSCALE_ALLOW_UNSIGNED") {
            cfg.allow_unsigned = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Ok(v) = env::var("ZEROSCALE_STATUS_INTERVAL_SECS") {
            cfg.status_interval_secs = v.parse().unwrap_or(cfg.status_interval_secs);
        }
        if let Ok(v) = env::var("ZEROSCALE_RECONCILE_INTERVAL_SECS") {
            cfg.reconcile_interval_secs = v.parse().unwrap_or(cfg.reconcile_interval_secs);
        }
        if let Ok(v) = env::var("ZEROSCALE_RECONCILE_BACKOFF_BASE_SECS") {
            cfg.reconcile_backoff_base_secs = v.parse().unwrap_or(cfg.reconcile_backoff_base_secs);
        }
        if let Ok(v) = env::var("ZEROSCALE_RECONCILE_BACKOFF_MAX_SECS") {
            cfg.reconcile_backoff_max_secs = v.parse().unwrap_or(cfg.reconcile_backoff_max_secs);
        }
        if let Ok(v) = env::var("ZEROSCALE_UNIX_SOCKET_PATH") {
            cfg.control.unix_socket_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_UNIX_SOCKET_GID") {
            cfg.control.unix_socket_gid = v.parse().ok();
        }
        if let Ok(v) = env::var("ZEROSCALE_UNIX_ALLOWED_UIDS") {
            cfg.control.unix_allowed_uids = parse_list_u32(&v);
        }
        if let Ok(v) = env::var("ZEROSCALE_UNIX_ALLOWED_GIDS") {
            cfg.control.unix_allowed_gids = parse_list_u32(&v);
        }
        if let Ok(v) = env::var("ZEROSCALE_HTTPS_ENABLED") {
            cfg.control.https_enabled = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Ok(v) = env::var("ZEROSCALE_HTTPS_LISTEN") {
            cfg.control.https_listen = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_HTTPS_CERT") {
            cfg.control.https_cert_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_HTTPS_KEY") {
            cfg.control.https_key_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_HTTPS_CA") {
            cfg.control.https_ca_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_HTTPS_CLIENT_ALLOWLIST") {
            cfg.control.https_client_allowlist = v
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Ok(v) = env::var("ZEROSCALE_MAX_BODY_BYTES") {
            cfg.control.max_body_bytes = v.parse().unwrap_or(cfg.control.max_body_bytes);
        }
        if let Ok(v) = env::var("ZEROSCALE_OUTBOX_DIR") {
            cfg.report.outbox_dir = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_OUTBOX_MAX_BATCH") {
            cfg.report.max_batch_size = v.parse().unwrap_or(cfg.report.max_batch_size);
        }
        if let Ok(v) = env::var("ZEROSCALE_OUTBOX_MAX_BYTES") {
            cfg.report.max_queue_bytes = v.parse().unwrap_or(cfg.report.max_queue_bytes);
        }
        if let Ok(v) = env::var("ZEROSCALE_TRANSPORT_ENABLED") {
            cfg.transport.enabled = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Ok(v) = env::var("ZEROSCALE_TRANSPORT_INTERVAL_SECS") {
            cfg.transport.batch_interval_secs =
                v.parse().unwrap_or(cfg.transport.batch_interval_secs);
        }
        if let Ok(v) = env::var("ZEROSCALE_TRANSPORT_ENDPOINT") {
            cfg.transport.endpoint_url = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_TRANSPORT_CA") {
            cfg.transport.ca_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_TRANSPORT_CERT") {
            cfg.transport.client_cert_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_TRANSPORT_KEY") {
            cfg.transport.client_key_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_CONTROL_POLL_ENABLED") {
            cfg.control_poll.enabled = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Ok(v) = env::var("ZEROSCALE_CONTROL_POLL_INTERVAL_SECS") {
            cfg.control_poll.interval_secs = v.parse().unwrap_or(cfg.control_poll.interval_secs);
        }
        if let Ok(v) = env::var("ZEROSCALE_CONTROL_POLL_ENDPOINT") {
            cfg.control_poll.endpoint_url = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_CONTROL_POLL_CA") {
            cfg.control_poll.ca_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_CONTROL_POLL_CERT") {
            cfg.control_poll.client_cert_path = v;
        }
        if let Ok(v) = env::var("ZEROSCALE_CONTROL_POLL_KEY") {
            cfg.control_poll.client_key_path = v;
        }

        Ok(cfg)
    }

    pub fn validate_for_run(&self) -> Result<(), String> {
        if self.agent_id.is_empty() {
            return Err("agent_id is required".to_string());
        }
        if self.server_url.is_empty() {
            return Err("server_url is required".to_string());
        }
        Ok(())
    }
}

fn parse_list_u32(input: &str) -> Vec<u32> {
    input
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect()
}

fn load_from_file(path: &str) -> Result<AgentConfig, String> {
    let p = Path::new(path);
    let data = fs::read_to_string(p).map_err(|e| format!("read config: {e}"))?;
    let cfg: AgentConfig = serde_json::from_str(&data).map_err(|e| format!("parse config: {e}"))?;
    Ok(cfg)
}
