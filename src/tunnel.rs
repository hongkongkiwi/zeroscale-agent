use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub fn store_request(state_dir: &str, payload: &serde_json::Value) -> Result<String, String> {
    let dir = format!("{}/tunnel", state_dir);
    if !Path::new(&dir).exists() {
        fs::create_dir_all(&dir).map_err(|e| format!("mkdir tunnel: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
    }
    let path = format!("{}/pending.json", dir);
    let data =
        serde_json::to_string_pretty(payload).map_err(|e| format!("serialize tunnel: {e}"))?;
    fs::write(&path, data).map_err(|e| format!("write tunnel: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}
