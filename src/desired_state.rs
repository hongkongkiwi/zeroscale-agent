use serde_json::Value;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::compose_schema;
use crate::policy::{enforce_compose_policy, enforce_container_policy, Policy};

const MAX_PROJECT_ID_LEN: usize = 48;

pub fn apply_desired_state(
    payload: &Value,
    policy: &Policy,
    state_dir: &str,
) -> Result<Vec<Value>, String> {
    let projects = payload
        .get("projects")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "desired_state_update missing projects".to_string())?;

    let mut applied = Vec::new();
    for project in projects {
        let (id, _kind) = validate_project(project, policy)?;
        store_project(state_dir, &id, project)?;
        applied.push(project.clone());
    }

    Ok(applied)
}

pub fn validate_project(project: &Value, policy: &Policy) -> Result<(String, String), String> {
    let id = project
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "project id missing".to_string())?;
    validate_project_id(id)?;
    if project
        .get("secrets")
        .and_then(|v| v.as_array())
        .map(|v| !v.is_empty())
        .unwrap_or(false)
    {
        return Err("secrets not supported yet".to_string());
    }
    let kind = project
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "project kind missing".to_string())?;

    match kind {
        "compose" => {
            let spec = project
                .get("compose_spec")
                .ok_or_else(|| format!("compose_spec missing for {id}"))?;
            compose_schema::validate(spec).map_err(|e| format!("compose schema: {e}"))?;
            enforce_compose_policy(policy, spec).map_err(|e| format!("policy reject: {e}"))?;
        }
        "container" => {
            enforce_container_policy(policy, project).map_err(|e| format!("policy reject: {e}"))?;
        }
        _ => return Err(format!("unsupported project kind: {kind}")),
    }
    Ok((id.to_string(), kind.to_string()))
}

fn store_project(state_dir: &str, id: &str, project: &Value) -> Result<(), String> {
    let desired_dir = format!("{}/desired", state_dir);
    if !Path::new(&desired_dir).exists() {
        fs::create_dir_all(&desired_dir).map_err(|e| format!("mkdir desired: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&desired_dir, fs::Permissions::from_mode(0o700));
        }
    }
    let path = format!("{}/{}.json", desired_dir, id);
    let data =
        serde_json::to_string_pretty(project).map_err(|e| format!("serialize project: {e}"))?;
    fs::write(&path, data).map_err(|e| format!("write desired: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn validate_project_id(id: &str) -> Result<(), String> {
    if id.len() > MAX_PROJECT_ID_LEN {
        return Err("project id too long".to_string());
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("project id must be lowercase [a-z0-9-]".to_string());
    }
    Ok(())
}
