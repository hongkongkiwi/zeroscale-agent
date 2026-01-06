use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusPayload {
    pub agent_id: String,
    pub agent_version: String,
    pub ts: String,
    pub system: Value,
}
