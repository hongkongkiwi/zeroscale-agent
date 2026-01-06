use crate::outbox;
use crate::update_manifest::UpdateManifest;
use crate::update_status::UpdateStatus;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use tar::Archive;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub async fn stage_update(
    manifest: &UpdateManifest,
    state_dir: &str,
    outbox_cfg: &outbox::OutboxConfig,
    agent_id: &str,
    agent_version: &str,
) -> Result<(), String> {
    if manifest.install_type != "tarball" {
        let payload = status_payload(
            agent_id,
            agent_version,
            "unsupported",
            "only tarball staging supported",
        );
        let _ = outbox::enqueue_update_status(outbox_cfg, &payload);
        return Err("unsupported install_type".to_string());
    }
    let artifact = manifest
        .artifact
        .as_ref()
        .ok_or_else(|| "missing artifact".to_string())?;

    let base_dir = format!("{}/updates/{}", state_dir, manifest.version);
    if !Path::new(&base_dir).exists() {
        fs::create_dir_all(&base_dir).map_err(|e| format!("mkdir update: {e}"))?;
    }
    let target = format!("{}/artifact.tgz", base_dir);
    let start = status_payload(agent_id, agent_version, "download_start", &artifact.url);
    let _ = outbox::enqueue_update_status(outbox_cfg, &start);

    let bytes = reqwest::get(&artifact.url)
        .await
        .map_err(|e| format!("download: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("download: {e}"))?;
    fs::write(&target, &bytes).map_err(|e| format!("write artifact: {e}"))?;

    let downloaded = status_payload(agent_id, agent_version, "downloaded", &target);
    let _ = outbox::enqueue_update_status(outbox_cfg, &downloaded);

    let actual = sha256_file(&target)?;
    if actual != artifact.sha256 {
        let payload = status_payload(agent_id, agent_version, "verify_failed", "sha256 mismatch");
        let _ = outbox::enqueue_update_status(outbox_cfg, &payload);
        return Err("sha256 mismatch".to_string());
    }
    let verified = status_payload(agent_id, agent_version, "verified", "artifact verified");
    let _ = outbox::enqueue_update_status(outbox_cfg, &verified);
    Ok(())
}

pub fn apply_update(
    manifest: &UpdateManifest,
    state_dir: &str,
    outbox_cfg: &outbox::OutboxConfig,
    agent_id: &str,
    agent_version: &str,
) -> Result<(), String> {
    if manifest.install_type != "tarball" {
        let payload = status_payload(
            agent_id,
            agent_version,
            "unsupported",
            "only tarball apply supported",
        );
        let _ = outbox::enqueue_update_status(outbox_cfg, &payload);
        return Err("unsupported install_type".to_string());
    }
    let base_dir = format!("{}/updates/{}", state_dir, manifest.version);
    let tar_path = format!("{}/artifact.tgz", base_dir);
    if !Path::new(&tar_path).exists() {
        return Err("artifact not staged".to_string());
    }

    let extract_dir = format!("{}/extract", base_dir);
    if Path::new(&extract_dir).exists() {
        let _ = fs::remove_dir_all(&extract_dir);
    }
    fs::create_dir_all(&extract_dir).map_err(|e| format!("mkdir extract: {e}"))?;
    let tar_gz = fs::File::open(&tar_path).map_err(|e| format!("open tarball: {e}"))?;
    let dec = GzDecoder::new(tar_gz);
    let mut archive = Archive::new(dec);
    archive
        .unpack(&extract_dir)
        .map_err(|e| format!("extract: {e}"))?;

    let bin = find_binary(&extract_dir, "zeroscale-agent")?;
    let current = std::env::current_exe().map_err(|e| format!("current exe: {e}"))?;
    let backup = current.with_extension("bak");
    let _ = fs::copy(&current, &backup);
    fs::copy(&bin, &current).map_err(|e| format!("copy new binary: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&current, fs::Permissions::from_mode(0o755));
    }

    let payload = status_payload(
        agent_id,
        agent_version,
        "applied",
        "update applied, restart required",
    );
    let _ = outbox::enqueue_update_status(outbox_cfg, &payload);
    Ok(())
}

fn find_binary(root: &str, name: &str) -> Result<PathBuf, String> {
    let mut stack = vec![PathBuf::from(root)];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(&path) {
                for entry in entries.flatten() {
                    stack.push(entry.path());
                }
            }
            continue;
        }
        if path.file_name().and_then(|s| s.to_str()) == Some(name) {
            return Ok(path);
        }
    }
    Err("binary not found in tarball".to_string())
}

fn sha256_file(path: &str) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("open file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("read file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn status_payload(
    agent_id: &str,
    agent_version: &str,
    status: &str,
    message: &str,
) -> UpdateStatus {
    let ts = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "".to_string());
    UpdateStatus {
        agent_id: agent_id.to_string(),
        agent_version: agent_version.to_string(),
        ts,
        status: status.to_string(),
        message: message.to_string(),
    }
}
