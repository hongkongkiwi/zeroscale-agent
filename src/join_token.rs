use base64::engine::general_purpose::STANDARD as b64;
use base64::Engine;
use ed25519_dalek::{Signature, Verifier};
use serde::{Deserialize, Serialize};
use serde_jcs::to_vec as to_jcs;
use time::OffsetDateTime;

use crate::keystore::KeyStore;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinToken {
    pub agent_id: String,
    pub server_url: String,
    pub ca_fingerprint: String,
    pub exp: i64,
    pub signature: String,
}

pub fn verify_join_token(token: &JoinToken, keys: &KeyStore) -> Result<(), String> {
    if token.agent_id.is_empty() || token.server_url.is_empty() || token.ca_fingerprint.is_empty() {
        return Err("invalid join token fields".to_string());
    }
    let now = OffsetDateTime::now_utc().unix_timestamp();
    if token.exp < now {
        return Err("join token expired".to_string());
    }
    let canonical = canonicalize(token)?;
    let sig_bytes = b64
        .decode(token.signature.as_bytes())
        .map_err(|_| "join token signature invalid".to_string())?;
    let sig = Signature::from_slice(&sig_bytes)
        .map_err(|_| "join token signature invalid".to_string())?;
    let mut ok = false;
    for key in &keys.keys {
        if key.verify(&canonical, &sig).is_ok() {
            ok = true;
            break;
        }
    }
    if !ok {
        return Err("join token signature invalid".to_string());
    }
    Ok(())
}

fn canonicalize(token: &JoinToken) -> Result<Vec<u8>, String> {
    let mut value = serde_json::to_value(token).map_err(|e| e.to_string())?;
    if let Some(obj) = value.as_object_mut() {
        obj.remove("signature");
    }
    to_jcs(&value).map_err(|e| e.to_string())
}
