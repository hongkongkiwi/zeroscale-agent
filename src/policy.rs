use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

use crate::state::{load_or_init, save_state};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub version: u32,
    pub allow: PolicyAllow,
    pub limits: PolicyLimits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyAllow {
    pub privileged: bool,
    pub host_network: bool,
    pub host_pid: bool,
    pub host_ipc: bool,
    pub run_as_root: bool,
    pub capabilities: Vec<String>,
    pub device_paths: Vec<String>,
    pub bind_mounts: PolicyBindMounts,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyBindMounts {
    pub allowed_paths: Vec<String>,
    pub deny_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyLimits {
    pub max_env_vars: u32,
    pub max_mounts: u32,
    pub max_ports: u32,
}

pub fn load_policy(path: &str) -> Result<Policy, String> {
    let p = Path::new(path);
    let data = fs::read_to_string(p).map_err(|e| format!("read policy: {e}"))?;
    let policy: Policy = serde_json::from_str(&data).map_err(|e| format!("parse policy: {e}"))?;
    Ok(policy)
}

pub fn apply_policy(path: &str, state_path: &str) -> Result<(), String> {
    let p = Path::new(path);
    let data = fs::read_to_string(p).map_err(|e| format!("read policy: {e}"))?;
    let _policy: Policy = serde_json::from_str(&data).map_err(|e| format!("parse policy: {e}"))?;

    let checksum = Sha256::digest(data.as_bytes());
    let checksum_hex = hex::encode(checksum);

    let mut state = load_or_init(state_path)?;
    state.policy_checksum = Some(checksum_hex);
    save_state(state_path, &state)?;
    Ok(())
}

pub fn enforce_container_policy(policy: &Policy, spec: &serde_json::Value) -> Result<(), String> {
    let env_count = count_env(spec.get("env"));
    if env_count > policy.limits.max_env_vars {
        return Err("env var limit exceeded".to_string());
    }
    let ports_count = count_list(spec.get("ports"));
    if ports_count > policy.limits.max_ports {
        return Err("ports limit exceeded".to_string());
    }
    let mount_count = count_list(spec.get("volumes")).max(count_list(spec.get("mounts")));
    if mount_count > policy.limits.max_mounts {
        return Err("mount limit exceeded".to_string());
    }

    if is_true(spec.get("privileged")) && !policy.allow.privileged {
        return Err("privileged not allowed".to_string());
    }
    if is_host_mode(spec.get("network_mode")) && !policy.allow.host_network {
        return Err("host network not allowed".to_string());
    }
    if is_host_mode(spec.get("pid")) && !policy.allow.host_pid {
        return Err("host pid not allowed".to_string());
    }
    if is_host_mode(spec.get("ipc")) && !policy.allow.host_ipc {
        return Err("host ipc not allowed".to_string());
    }
    if is_root_user(spec.get("user")) && !policy.allow.run_as_root {
        return Err("root user not allowed".to_string());
    }
    check_caps(policy, spec.get("cap_add"))?;
    check_devices(policy, spec.get("devices"))?;
    check_bind_mounts(policy, spec.get("volumes"))?;
    check_bind_mounts(policy, spec.get("mounts"))?;
    Ok(())
}

pub fn enforce_compose_policy(policy: &Policy, spec: &serde_json::Value) -> Result<(), String> {
    let services = spec
        .get("services")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "compose services missing".to_string())?;
    for (name, svc) in services {
        enforce_compose_service(policy, name, svc)?;
    }
    Ok(())
}

fn enforce_compose_service(
    policy: &Policy,
    name: &str,
    svc: &serde_json::Value,
) -> Result<(), String> {
    let env_count = count_env(svc.get("environment"));
    if env_count > policy.limits.max_env_vars {
        return Err(format!("service {name} env var limit exceeded"));
    }
    let ports_count = count_list(svc.get("ports"));
    if ports_count > policy.limits.max_ports {
        return Err(format!("service {name} ports limit exceeded"));
    }
    let mount_count = count_list(svc.get("volumes")).max(count_list(svc.get("mounts")));
    if mount_count > policy.limits.max_mounts {
        return Err(format!("service {name} mount limit exceeded"));
    }

    if is_true(svc.get("privileged")) && !policy.allow.privileged {
        return Err(format!("service {name} privileged not allowed"));
    }
    if is_host_mode(svc.get("network_mode")) && !policy.allow.host_network {
        return Err(format!("service {name} host network not allowed"));
    }
    if is_host_mode(svc.get("pid")) && !policy.allow.host_pid {
        return Err(format!("service {name} host pid not allowed"));
    }
    if is_host_mode(svc.get("ipc")) && !policy.allow.host_ipc {
        return Err(format!("service {name} host ipc not allowed"));
    }
    if is_root_user(svc.get("user")) && !policy.allow.run_as_root {
        return Err(format!("service {name} root user not allowed"));
    }
    check_caps(policy, svc.get("cap_add"))?;
    check_devices(policy, svc.get("devices"))?;
    check_bind_mounts(policy, svc.get("volumes"))?;
    check_bind_mounts(policy, svc.get("mounts"))?;
    Ok(())
}

fn is_true(val: Option<&serde_json::Value>) -> bool {
    matches!(val, Some(serde_json::Value::Bool(true)))
}

fn is_host_mode(val: Option<&serde_json::Value>) -> bool {
    val.and_then(|v| v.as_str())
        .map(|v| v.eq_ignore_ascii_case("host"))
        .unwrap_or(false)
}

fn is_root_user(val: Option<&serde_json::Value>) -> bool {
    let user = match val.and_then(|v| v.as_str()) {
        Some(v) => v.trim(),
        None => return false,
    };
    if user.eq_ignore_ascii_case("root") || user == "0" {
        return true;
    }
    user.starts_with("0:")
}

fn count_env(val: Option<&serde_json::Value>) -> u32 {
    match val {
        Some(serde_json::Value::Object(map)) => map.len() as u32,
        Some(serde_json::Value::Array(list)) => list.len() as u32,
        _ => 0,
    }
}

fn count_list(val: Option<&serde_json::Value>) -> u32 {
    match val {
        Some(serde_json::Value::Array(list)) => list.len() as u32,
        _ => 0,
    }
}

fn check_caps(policy: &Policy, val: Option<&serde_json::Value>) -> Result<(), String> {
    let Some(list) = val.and_then(|v| v.as_array()) else {
        return Ok(());
    };
    for cap in list {
        let cap = cap.as_str().unwrap_or_default();
        if !policy
            .allow
            .capabilities
            .iter()
            .any(|c| c.eq_ignore_ascii_case(cap))
        {
            return Err(format!("capability {cap} not allowed"));
        }
    }
    Ok(())
}

fn check_devices(policy: &Policy, val: Option<&serde_json::Value>) -> Result<(), String> {
    let Some(list) = val.and_then(|v| v.as_array()) else {
        return Ok(());
    };
    for dev in list {
        let path = if let Some(s) = dev.as_str() {
            s
        } else {
            dev.get("path").and_then(|v| v.as_str()).unwrap_or("")
        };
        if path.is_empty() {
            continue;
        }
        if !is_path_allowed(path, &policy.allow.device_paths, &[]) {
            return Err(format!("device path {path} not allowed"));
        }
    }
    Ok(())
}

fn check_bind_mounts(policy: &Policy, val: Option<&serde_json::Value>) -> Result<(), String> {
    let Some(list) = val.and_then(|v| v.as_array()) else {
        return Ok(());
    };
    for mount in list {
        if let Some(s) = mount.as_str() {
            if let Some(host) = parse_bind_source(s) {
                if !is_path_allowed(
                    &host,
                    &policy.allow.bind_mounts.allowed_paths,
                    &policy.allow.bind_mounts.deny_paths,
                ) {
                    return Err(format!("bind mount {host} not allowed"));
                }
            }
            continue;
        }
        let mtype = mount.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if mtype == "bind" {
            if let Some(src) = mount.get("source").and_then(|v| v.as_str()) {
                if !is_path_allowed(
                    src,
                    &policy.allow.bind_mounts.allowed_paths,
                    &policy.allow.bind_mounts.deny_paths,
                ) {
                    return Err(format!("bind mount {src} not allowed"));
                }
            }
        }
    }
    Ok(())
}

fn parse_bind_source(spec: &str) -> Option<String> {
    let parts: Vec<&str> = spec.split(':').collect();
    if parts.len() < 2 {
        return None;
    }
    let host = parts[0];
    if host.starts_with('/') {
        Some(host.to_string())
    } else {
        None
    }
}

fn is_path_allowed(path: &str, allowed: &[String], denied: &[String]) -> bool {
    if !path.starts_with('/') {
        return false;
    }
    for d in denied {
        if path.starts_with(d) {
            return false;
        }
    }
    if allowed.is_empty() {
        return false;
    }
    for a in allowed {
        if path.starts_with(a) {
            return true;
        }
    }
    false
}
