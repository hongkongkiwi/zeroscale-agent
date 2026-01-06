use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectStatus {
    pub id: String,
    pub kind: String,
    pub applied: bool,
    pub state: String,
    pub message: String,
    pub last_applied_ts: String,
    pub detail: Value,
}

impl ProjectStatus {
    pub fn new_success(id: &str, kind: &str, state: &str, detail: Value) -> Self {
        let ts = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_else(|_| "".to_string());
        Self {
            id: id.to_string(),
            kind: kind.to_string(),
            applied: true,
            state: state.to_string(),
            message: "applied".to_string(),
            last_applied_ts: ts,
            detail,
        }
    }

    pub fn new_error(id: &str, kind: &str, message: &str) -> Self {
        let ts = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_else(|_| "".to_string());
        Self {
            id: id.to_string(),
            kind: kind.to_string(),
            applied: false,
            state: "error".to_string(),
            message: message.to_string(),
            last_applied_ts: ts,
            detail: Value::Null,
        }
    }
}
