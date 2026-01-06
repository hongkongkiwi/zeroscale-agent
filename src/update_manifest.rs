use base64::engine::general_purpose::STANDARD as b64;
use base64::Engine;
use ed25519_dalek::{Signature, Verifier};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_jcs::to_vec as to_jcs;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::keystore::KeyStore;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateArtifact {
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateImage {
    #[serde(rename = "ref")]
    pub ref_name: String,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePackage {
    pub name: String,
    pub version: String,
    pub repo_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    pub install_type: String,
    pub artifact: Option<UpdateArtifact>,
    pub image: Option<UpdateImage>,
    pub package: Option<UpdatePackage>,
    pub signed_at: String,
    pub ttl_ms: u64,
    pub allow_downgrade: bool,
    pub signature: String,
}

pub fn verify_manifest(
    manifest: &UpdateManifest,
    keys: &KeyStore,
    max_clock_skew_ms: u64,
    current_version: &str,
) -> Result<(), String> {
    let canonical = canonicalize(manifest)?;
    let sig_bytes = b64
        .decode(manifest.signature.as_bytes())
        .map_err(|_| "update signature invalid".to_string())?;
    let sig =
        Signature::from_slice(&sig_bytes).map_err(|_| "update signature invalid".to_string())?;
    let mut ok = false;
    for key in &keys.keys {
        if key.verify(&canonical, &sig).is_ok() {
            ok = true;
            break;
        }
    }
    if !ok {
        return Err("update signature invalid".to_string());
    }
    verify_timing(manifest, max_clock_skew_ms)?;
    verify_version(manifest, current_version)?;
    Ok(())
}

pub fn store_pending(state_dir: &str, manifest: &UpdateManifest) -> Result<String, String> {
    let dir = format!("{}/updates", state_dir);
    if !std::path::Path::new(&dir).exists() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir updates: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    let path = format!("{}/pending.json", dir);
    let data =
        serde_json::to_string_pretty(manifest).map_err(|e| format!("serialize manifest: {e}"))?;
    std::fs::write(&path, data).map_err(|e| format!("write manifest: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

fn verify_timing(manifest: &UpdateManifest, max_clock_skew_ms: u64) -> Result<(), String> {
    let signed_at = OffsetDateTime::parse(&manifest.signed_at, &Rfc3339)
        .map_err(|_| "signed_at invalid".to_string())?;
    let signed_unix = signed_at.unix_timestamp();
    let now = OffsetDateTime::now_utc().unix_timestamp();
    if signed_unix > now + (max_clock_skew_ms as i64 / 1000) {
        return Err("signed_at in future".to_string());
    }
    let ttl_secs = (manifest.ttl_ms / 1000) as i64;
    if now > signed_unix + ttl_secs + (max_clock_skew_ms as i64 / 1000) {
        return Err("manifest expired".to_string());
    }
    Ok(())
}

fn verify_version(manifest: &UpdateManifest, current_version: &str) -> Result<(), String> {
    let target = parse_version(&manifest.version)?;
    let current = parse_version(current_version)?;
    if target < current && !manifest.allow_downgrade {
        return Err("downgrade not allowed".to_string());
    }
    Ok(())
}

fn parse_version(input: &str) -> Result<Version, String> {
    let trimmed = input.trim().trim_start_matches('v');
    Version::parse(trimmed).map_err(|_| "invalid version".to_string())
}

fn canonicalize(manifest: &UpdateManifest) -> Result<Vec<u8>, String> {
    let mut value = serde_json::to_value(manifest).map_err(|e| e.to_string())?;
    if let Some(obj) = value.as_object_mut() {
        obj.remove("signature");
    }
    to_jcs(&value).map_err(|e| e.to_string())
}
