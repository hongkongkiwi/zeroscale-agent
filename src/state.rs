use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentState {
    pub last_seq: u64,
    pub last_seen: String,
    pub server_fingerprint: String,
    pub policy_checksum: Option<String>,
    pub enrolled_agent_id: String,
    pub enrolled_server_url: String,
    pub transport_last_success: String,
    pub transport_last_error: String,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            last_seq: 0,
            last_seen: "".to_string(),
            server_fingerprint: "".to_string(),
            policy_checksum: None,
            enrolled_agent_id: "".to_string(),
            enrolled_server_url: "".to_string(),
            transport_last_success: "".to_string(),
            transport_last_error: "".to_string(),
        }
    }
}

pub fn load_state(path: &str) -> Result<AgentState, String> {
    let p = Path::new(path);
    let data = fs::read_to_string(p).map_err(|e| format!("read state: {e}"))?;
    let state: AgentState = serde_json::from_str(&data).map_err(|e| format!("parse state: {e}"))?;
    Ok(state)
}

pub fn load_or_init(path: &str) -> Result<AgentState, String> {
    if Path::new(path).exists() {
        load_state(path)
    } else {
        Ok(AgentState::default())
    }
}

pub fn save_state(path: &str, state: &AgentState) -> Result<(), String> {
    let data = serde_json::to_string_pretty(state).map_err(|e| format!("serialize state: {e}"))?;
    fs::write(path, data).map_err(|e| format!("write state: {e}"))?;
    Ok(())
}

pub fn update_last_seen(path: &str, ts: &str) -> Result<(), String> {
    let mut state = load_or_init(path)?;
    state.last_seen = ts.to_string();
    save_state(path, &state)
}

pub fn update_transport_success(path: &str, ts: &str) -> Result<(), String> {
    let mut state = load_or_init(path)?;
    state.transport_last_success = ts.to_string();
    state.transport_last_error.clear();
    save_state(path, &state)
}

pub fn update_transport_error(path: &str, msg: &str) -> Result<(), String> {
    let mut state = load_or_init(path)?;
    state.transport_last_error = msg.to_string();
    save_state(path, &state)
}

pub fn update_enrollment(
    path: &str,
    agent_id: &str,
    fingerprint: &str,
    server_url: &str,
) -> Result<(), String> {
    let mut state = load_or_init(path)?;
    state.enrolled_agent_id = agent_id.to_string();
    state.server_fingerprint = fingerprint.to_string();
    state.enrolled_server_url = server_url.to_string();
    save_state(path, &state)
}
