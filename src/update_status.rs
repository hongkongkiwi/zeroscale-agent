use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateStatus {
    pub agent_id: String,
    pub agent_version: String,
    pub ts: String,
    pub status: String,
    pub message: String,
}
