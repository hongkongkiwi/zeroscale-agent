use base64::engine::general_purpose::STANDARD as b64;
use base64::Engine;
use ed25519_dalek::{Signature, Verifier};
use serde::{Deserialize, Serialize};
use serde_jcs::to_vec as to_jcs;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::keystore::KeyStore;
use crate::state::{load_or_init, save_state};

#[derive(Debug, Error)]
pub enum EnvelopeError {
    #[error("invalid json")]
    InvalidJson,
    #[error("invalid envelope")]
    InvalidEnvelope,
    #[error("verification not implemented")]
    VerificationNotImplemented,
    #[error("expired envelope")]
    Expired,
    #[error("envelope timestamp too far in the future")]
    FutureTimestamp,
    #[error("sequence number replay")]
    SeqReplay,
    #[error("nonce replay")]
    NonceReplay,
    #[error("state error: {0}")]
    StateError(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Envelope {
    pub agent_id: String,
    pub seq: u64,
    pub ts: String,
    pub ttl_ms: u64,
    pub nonce: String,
    pub r#type: String,
    pub payload: serde_json::Value,
    pub signature: String,
}

pub trait EnvelopeVerifier {
    fn verify(&self, env: &Envelope) -> Result<(), EnvelopeError>;
}

pub struct DefaultVerifier {
    state_path: String,
    max_clock_skew: Duration,
    nonce_ttl: Duration,
    allow_unsigned: bool,
    nonce_cache: Mutex<NonceCache>,
    keys: Option<KeyStore>,
}

impl EnvelopeVerifier for DefaultVerifier {
    fn verify(&self, env: &Envelope) -> Result<(), EnvelopeError> {
        verify_timing(env, self.max_clock_skew)?;
        let mut nonce_cache = self
            .nonce_cache
            .lock()
            .map_err(|_| EnvelopeError::InvalidEnvelope)?;
        verify_nonce(&mut nonce_cache, env, self.nonce_ttl)?;
        let mut state = load_or_init(&self.state_path).map_err(EnvelopeError::StateError)?;
        verify_sequence(&state, env)?;

        if !self.allow_unsigned {
            let store = self
                .keys
                .as_ref()
                .ok_or(EnvelopeError::VerificationNotImplemented)?;
            let canonical = canonicalize(env)?;
            let sig_bytes = b64
                .decode(env.signature.as_bytes())
                .map_err(|_| EnvelopeError::InvalidEnvelope)?;
            let sig =
                Signature::from_slice(&sig_bytes).map_err(|_| EnvelopeError::InvalidEnvelope)?;
            let mut ok = false;
            for key in &store.keys {
                if key.verify(&canonical, &sig).is_ok() {
                    ok = true;
                    break;
                }
            }
            if !ok {
                return Err(EnvelopeError::InvalidEnvelope);
            }
        }

        // Only insert nonce after successful verification.
        insert_nonce(&mut nonce_cache, env, self.nonce_ttl);

        // Update state only after signature verification succeeds.
        state.last_seq = env.seq;
        save_state(&self.state_path, &state).map_err(EnvelopeError::StateError)?;
        Ok(())
    }
}

impl DefaultVerifier {
    pub fn new(
        state_path: String,
        max_clock_skew_ms: u64,
        nonce_ttl_ms: u64,
        allow_unsigned: bool,
    ) -> Self {
        Self {
            state_path,
            max_clock_skew: Duration::from_millis(max_clock_skew_ms),
            nonce_ttl: Duration::from_millis(nonce_ttl_ms),
            allow_unsigned,
            nonce_cache: Mutex::new(NonceCache::default()),
            keys: None,
        }
    }

    pub fn with_keys(mut self, keys: KeyStore) -> Self {
        self.keys = Some(keys);
        self
    }
}

pub fn handle_control_envelope(input: &str) -> Result<(), EnvelopeError> {
    let env: Envelope = serde_json::from_str(input).map_err(|_| EnvelopeError::InvalidJson)?;
    if env.agent_id.is_empty() {
        return Err(EnvelopeError::InvalidEnvelope);
    }
    let verifier = DefaultVerifier::new(
        "/var/lib/zeroscale-agent/state/agent.json".to_string(),
        30_000,
        60_000,
        false,
    );
    verifier.verify(&env)?;
    Ok(())
}

pub fn parse_and_verify_with(
    verifier: &dyn EnvelopeVerifier,
    input: &str,
) -> Result<Envelope, EnvelopeError> {
    let env: Envelope = serde_json::from_str(input).map_err(|_| EnvelopeError::InvalidJson)?;
    if env.agent_id.is_empty() {
        return Err(EnvelopeError::InvalidEnvelope);
    }
    verifier.verify(&env)?;
    Ok(env)
}

pub fn handle_control_envelope_with(
    verifier: &dyn EnvelopeVerifier,
    input: &str,
) -> Result<(), EnvelopeError> {
    let _env = parse_and_verify_with(verifier, input)?;
    Ok(())
}

fn verify_timing(env: &Envelope, max_skew: Duration) -> Result<(), EnvelopeError> {
    let ts =
        OffsetDateTime::parse(&env.ts, &Rfc3339).map_err(|_| EnvelopeError::InvalidEnvelope)?;
    let ts_unix = ts.unix_timestamp();
    if ts_unix < 0 {
        return Err(EnvelopeError::InvalidEnvelope);
    }
    let ts_time = SystemTime::UNIX_EPOCH + Duration::from_secs(ts_unix as u64);
    let now = SystemTime::now();

    if now + max_skew < ts_time {
        return Err(EnvelopeError::FutureTimestamp);
    }
    let ttl = Duration::from_millis(env.ttl_ms);
    if now > ts_time + ttl + max_skew {
        return Err(EnvelopeError::Expired);
    }
    Ok(())
}

fn verify_sequence(state: &crate::state::AgentState, env: &Envelope) -> Result<(), EnvelopeError> {
    if env.seq <= state.last_seq {
        return Err(EnvelopeError::SeqReplay);
    }
    Ok(())
}

fn verify_nonce(
    cache: &mut NonceCache,
    env: &Envelope,
    ttl: Duration,
) -> Result<(), EnvelopeError> {
    if cache.is_seen(&env.nonce, ttl) {
        return Err(EnvelopeError::NonceReplay);
    }
    Ok(())
}

fn insert_nonce(cache: &mut NonceCache, env: &Envelope, ttl: Duration) {
    cache.insert(env.nonce.clone(), ttl);
}

#[derive(Default)]
struct NonceCache {
    entries: VecDeque<(String, SystemTime)>,
}

impl NonceCache {
    fn is_seen(&self, nonce: &str, ttl: Duration) -> bool {
        let now = SystemTime::now();
        for (n, t) in &self.entries {
            if now.duration_since(*t).unwrap_or_default() <= ttl && n == nonce {
                return true;
            }
        }
        false
    }

    fn insert(&mut self, nonce: String, ttl: Duration) {
        let now = SystemTime::now();
        while let Some((_, t)) = self.entries.front() {
            if now.duration_since(*t).unwrap_or_default() > ttl {
                self.entries.pop_front();
            } else {
                break;
            }
        }
        self.entries.push_back((nonce, SystemTime::now()));
    }
}

fn canonicalize(env: &Envelope) -> Result<Vec<u8>, EnvelopeError> {
    let mut value = serde_json::to_value(env).map_err(|_| EnvelopeError::InvalidEnvelope)?;
    if let Some(obj) = value.as_object_mut() {
        obj.remove("signature");
    }
    to_jcs(&value).map_err(|_| EnvelopeError::InvalidEnvelope)
}
