use base64::engine::general_purpose::STANDARD as b64;
use base64::Engine;
use ed25519_dalek::VerifyingKey;
use std::fs;
use std::path::Path;

#[derive(Default, Clone)]
pub struct KeyStore {
    pub keys: Vec<VerifyingKey>,
}

impl KeyStore {
    pub fn load_from_file(path: &str) -> Result<Self, String> {
        let data = fs::read_to_string(path).map_err(|e| format!("read key: {e}"))?;
        let raw = b64
            .decode(data.trim())
            .map_err(|_| "invalid base64 key".to_string())?;
        let key = VerifyingKey::from_bytes(
            raw.as_slice()
                .try_into()
                .map_err(|_| "invalid key len".to_string())?,
        )
        .map_err(|_| "invalid key".to_string())?;
        Ok(Self { keys: vec![key] })
    }

    pub fn load_from_dir(path: &str) -> Result<Self, String> {
        let mut store = KeyStore::default();
        let dir = Path::new(path);
        if !dir.exists() {
            return Ok(store);
        }
        for entry in fs::read_dir(dir).map_err(|e| format!("read dir: {e}"))? {
            let entry = entry.map_err(|e| format!("read dir entry: {e}"))?;
            let p = entry.path();
            if p.is_file() {
                if let Ok(data) = fs::read_to_string(&p) {
                    if let Ok(raw) = b64.decode(data.trim()) {
                        if raw.len() == 32 {
                            let bytes: [u8; 32] = raw.as_slice().try_into().unwrap();
                            if let Ok(key) = VerifyingKey::from_bytes(&bytes) {
                                store.keys.push(key);
                            }
                        }
                    }
                }
            }
        }
        Ok(store)
    }
}
