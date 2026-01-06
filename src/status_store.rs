use crate::project_status::ProjectStatus;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub fn write_status(state_dir: &str, status: &ProjectStatus) -> Result<(), String> {
    let status_dir = format!("{}/status", state_dir);
    if !Path::new(&status_dir).exists() {
        fs::create_dir_all(&status_dir).map_err(|e| format!("mkdir status: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&status_dir, fs::Permissions::from_mode(0o700));
        }
    }
    let path = format!("{}/{}.json", status_dir, status.id);
    let data =
        serde_json::to_string_pretty(status).map_err(|e| format!("serialize status: {e}"))?;
    fs::write(&path, data).map_err(|e| format!("write status: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}
