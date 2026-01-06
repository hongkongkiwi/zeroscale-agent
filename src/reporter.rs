use crate::outbox::OutboxConfig;
use serde_json::Value;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct OutboxBatch {
    pub files: Vec<String>,
    pub payloads: Vec<Value>,
}

pub fn start_batcher(cfg: OutboxConfig) {
    std::thread::spawn(move || loop {
        if let Ok(batch) = build_batch(&cfg) {
            if !batch.payloads.is_empty() {
                let _ = write_batch_preview(&cfg.dir, &batch);
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    });
}

pub fn build_batch(cfg: &OutboxConfig) -> Result<OutboxBatch, String> {
    if !Path::new(&cfg.dir).exists() {
        return Ok(OutboxBatch {
            files: Vec::new(),
            payloads: Vec::new(),
        });
    }
    let mut entries: Vec<_> = fs::read_dir(&cfg.dir)
        .map_err(|e| format!("read outbox: {e}"))?
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());

    let mut files = Vec::new();
    let mut payloads = Vec::new();
    for entry in entries {
        if payloads.len() as u32 >= cfg.max_batch {
            break;
        }
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let data = match fs::read_to_string(&path) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Ok(value) = serde_json::from_str::<Value>(&data) {
            files.push(path.to_string_lossy().to_string());
            payloads.push(value);
        }
    }
    Ok(OutboxBatch { files, payloads })
}

pub fn mark_delivered(batch: &OutboxBatch) -> Result<(), String> {
    for file in &batch.files {
        let _ = fs::remove_file(file);
    }
    Ok(())
}

pub fn write_batch_preview(outbox_dir: &str, batch: &OutboxBatch) -> Result<(), String> {
    let parent = Path::new(outbox_dir)
        .parent()
        .unwrap_or_else(|| Path::new(outbox_dir));
    let dir = format!("{}/outbox_batches", parent.to_string_lossy());
    if !Path::new(&dir).exists() {
        fs::create_dir_all(&dir).map_err(|e| format!("mkdir outbox_batches: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
    }
    let path = format!("{}/latest.json", dir);
    let data = serde_json::to_string_pretty(&batch.payloads)
        .map_err(|e| format!("serialize batch: {e}"))?;
    if data.len() > 1_048_576 {
        return Err("batch preview too large".to_string());
    }
    fs::write(&path, data).map_err(|e| format!("write batch: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
