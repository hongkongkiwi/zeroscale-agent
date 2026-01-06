use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub ts: String,
    pub project_id: String,
    pub kind: String,
    pub action: String,
    pub outcome: String,
    pub message: String,
}

pub fn append_event(
    state_dir: &str,
    project_id: &str,
    kind: &str,
    outcome: &str,
    message: &str,
) -> Result<(), String> {
    let ts = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "".to_string());
    let event = AuditEvent {
        ts,
        project_id: project_id.to_string(),
        kind: kind.to_string(),
        action: "reconcile".to_string(),
        outcome: outcome.to_string(),
        message: message.to_string(),
    };

    let path = format!("{}/audit.log", state_dir);
    if let Some(parent) = Path::new(&path).parent() {
        if !parent.exists() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir audit dir: {e}"))?;
            #[cfg(unix)]
            {
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("open audit log: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    let line = serde_json::to_string(&event).map_err(|e| format!("serialize audit: {e}"))?;
    file.write_all(line.as_bytes())
        .map_err(|e| format!("write audit: {e}"))?;
    file.write_all(b"\n")
        .map_err(|e| format!("write audit: {e}"))?;
    Ok(())
}
