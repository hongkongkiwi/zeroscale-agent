use serde::Serialize;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::audit::AuditEvent;
use crate::heartbeat::Heartbeat;
use crate::payload_schema;
use crate::project_status::ProjectStatus;
use crate::status::StatusPayload;
use crate::update_status::UpdateStatus;

#[derive(Clone)]
pub struct OutboxConfig {
    pub dir: String,
    pub max_batch: u32,
    pub max_bytes: u64,
}

pub fn enqueue_status(cfg: &OutboxConfig, payload: &StatusPayload) -> Result<(), String> {
    let value = serde_json::to_value(payload).map_err(|e| format!("serialize status: {e}"))?;
    payload_schema::validate_status(&value)?;
    enqueue_value(cfg, "status", &value)
}

pub fn enqueue_audit(cfg: &OutboxConfig, payload: &AuditEvent) -> Result<(), String> {
    let value = serde_json::to_value(payload).map_err(|e| format!("serialize audit: {e}"))?;
    payload_schema::validate_audit(&value)?;
    enqueue_value(cfg, "audit", &value)
}

pub fn enqueue_heartbeat(cfg: &OutboxConfig, payload: &Heartbeat) -> Result<(), String> {
    let value = serde_json::to_value(payload).map_err(|e| format!("serialize heartbeat: {e}"))?;
    payload_schema::validate_heartbeat(&value)?;
    enqueue_value(cfg, "heartbeat", &value)
}

pub fn enqueue_project_status(cfg: &OutboxConfig, payload: &ProjectStatus) -> Result<(), String> {
    let value =
        serde_json::to_value(payload).map_err(|e| format!("serialize project status: {e}"))?;
    payload_schema::validate_project_status(&value)?;
    enqueue_value(cfg, "project_status", &value)
}

pub fn enqueue_update_status(cfg: &OutboxConfig, payload: &UpdateStatus) -> Result<(), String> {
    let value =
        serde_json::to_value(payload).map_err(|e| format!("serialize update status: {e}"))?;
    payload_schema::validate_update_status(&value)?;
    enqueue_value(cfg, "update_status", &value)
}

pub fn enqueue_json<T: Serialize>(
    cfg: &OutboxConfig,
    prefix: &str,
    payload: &T,
) -> Result<(), String> {
    ensure_dir(&cfg.dir)?;
    enforce_queue_limit(cfg)?;
    let ts = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "unknown".to_string());
    let id = format!("{ts}-{:016x}", rand_suffix());
    let path = format!("{}/{}-{}.json", cfg.dir, prefix, id);
    let data = serde_json::to_string(payload).map_err(|e| format!("serialize outbox: {e}"))?;
    fs::write(&path, data).map_err(|e| format!("write outbox: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn enqueue_value(
    cfg: &OutboxConfig,
    prefix: &str,
    payload: &serde_json::Value,
) -> Result<(), String> {
    ensure_dir(&cfg.dir)?;
    enforce_queue_limit(cfg)?;
    let ts = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "unknown".to_string());
    let id = format!("{ts}-{:016x}", rand_suffix());
    let path = format!("{}/{}-{}.json", cfg.dir, prefix, id);
    let data = serde_json::to_string(payload).map_err(|e| format!("serialize outbox: {e}"))?;
    fs::write(&path, data).map_err(|e| format!("write outbox: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn lint_outbox(cfg: &OutboxConfig) -> Result<(), String> {
    if !Path::new(&cfg.dir).exists() {
        return Ok(());
    }
    let entries = fs::read_dir(&cfg.dir).map_err(|e| format!("read outbox: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let data = fs::read_to_string(&path).map_err(|e| format!("read outbox file: {e}"))?;
        let value: serde_json::Value =
            serde_json::from_str(&data).map_err(|e| format!("parse outbox json: {e}"))?;
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name.starts_with("status-") {
            payload_schema::validate_status(&value)?;
        } else if name.starts_with("audit-") {
            payload_schema::validate_audit(&value)?;
        } else if name.starts_with("heartbeat-") {
            payload_schema::validate_heartbeat(&value)?;
        } else if name.starts_with("project_status-") {
            payload_schema::validate_project_status(&value)?;
        } else if name.starts_with("update_status-") {
            payload_schema::validate_update_status(&value)?;
        } else {
            return Err("unknown outbox payload type".to_string());
        }
    }
    Ok(())
}

pub fn outbox_stats(cfg: &OutboxConfig) -> Result<(u64, u64), String> {
    let mut count = 0u64;
    let mut bytes = 0u64;
    if !Path::new(&cfg.dir).exists() {
        return Ok((0, 0));
    }
    let entries = fs::read_dir(&cfg.dir).map_err(|e| format!("read outbox: {e}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            count = count.saturating_add(1);
            bytes = bytes.saturating_add(meta.len());
        }
    }
    Ok((count, bytes))
}

fn ensure_dir(path: &str) -> Result<(), String> {
    if !Path::new(path).exists() {
        fs::create_dir_all(path).map_err(|e| format!("mkdir outbox: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
        }
    }
    Ok(())
}

fn enforce_queue_limit(cfg: &OutboxConfig) -> Result<(), String> {
    let mut total: u64 = 0;
    if let Ok(entries) = fs::read_dir(&cfg.dir) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    if total > cfg.max_bytes {
        return Err("outbox queue full".to_string());
    }
    Ok(())
}

fn rand_suffix() -> u64 {
    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos();
    (nanos as u64) ^ (nanos as u64).rotate_left(17)
}
