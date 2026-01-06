use serde_json::{json, Value};
use sha2::Digest;
use std::collections::BTreeMap;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use crate::docker_client::DockerClient;
use crate::project_status::ProjectStatus;

pub fn reconcile_project(
    project: &Value,
    docker_socket: &str,
    state_dir: &str,
) -> Result<ProjectStatus, String> {
    let kind = project
        .get("kind")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "project kind missing".to_string())?;
    match kind {
        "container" => reconcile_container(project, docker_socket),
        "compose" => reconcile_compose(project, state_dir),
        _ => Err("unsupported project kind".to_string()),
    }
}

fn reconcile_compose(project: &Value, state_dir: &str) -> Result<ProjectStatus, String> {
    let id = project
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "compose project id missing".to_string())?;
    let spec = project
        .get("compose_spec")
        .ok_or_else(|| format!("compose_spec missing for {id}"))?;

    let rendered_dir = format!("{}/rendered", state_dir);
    if !Path::new(&rendered_dir).exists() {
        fs::create_dir_all(&rendered_dir).map_err(|e| format!("mkdir rendered: {e}"))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&rendered_dir, fs::Permissions::from_mode(0o700));
        }
    }
    let yaml = serde_yaml::to_string(spec).map_err(|e| format!("compose yaml: {e}"))?;
    let path = format!("{}/{}.yaml", rendered_dir, id);
    fs::write(&path, yaml).map_err(|e| format!("write compose yaml: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }

    let status = Command::new("docker")
        .arg("compose")
        .arg("-p")
        .arg(id)
        .arg("-f")
        .arg(&path)
        .arg("up")
        .arg("-d")
        .arg("--remove-orphans")
        .status()
        .map_err(|e| format!("docker compose failed: {e}"))?;
    if !status.success() {
        return Err(format!(
            "docker compose exited {}",
            status.code().unwrap_or(1)
        ));
    }
    let mut detail = json!({ "compose_file": path });
    if let Ok(output) = Command::new("docker")
        .arg("compose")
        .arg("-p")
        .arg(id)
        .arg("-f")
        .arg(&path)
        .arg("ps")
        .arg("--format")
        .arg("json")
        .output()
    {
        if output.status.success() {
            if let Ok(text) = String::from_utf8(output.stdout) {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    detail["compose_ps"] = value;
                } else {
                    detail["compose_ps_raw"] = Value::String(text);
                }
            }
        }
    }
    Ok(ProjectStatus::new_success(id, "compose", "running", detail))
}

fn reconcile_container(project: &Value, docker_socket: &str) -> Result<ProjectStatus, String> {
    let id = project
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "container id missing".to_string())?;
    let image = project
        .get("image")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("container {id} missing image"))?;
    let tag = project
        .get("tag")
        .and_then(|v| v.as_str())
        .unwrap_or("latest");
    let desired_state = project
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("running");
    let desired_image = format!("{image}:{tag}");
    let config_hash = compute_container_hash(project)?;

    let docker = DockerClient::new(docker_socket.to_string());
    let list = block_on(docker.list_containers(true))?;
    let existing = list.into_iter().find(|c| container_has_name(c, id));

    if desired_state == "stopped" && existing.is_none() {
        return Ok(ProjectStatus::new_success(
            id,
            "container",
            "stopped",
            json!({ "container_id": "", "image": desired_image, "config_hash": config_hash }),
        ));
    }

    block_on(docker.pull_image(image, tag))?;

    if let Some(container) = existing {
        let cid = container.get("Id").and_then(|v| v.as_str()).unwrap_or("");
        if cid.is_empty() {
            return Err("container id missing".to_string());
        }
        let inspect = block_on(docker.inspect_container(cid))?;
        let running = inspect
            .get("State")
            .and_then(|v| v.get("Running"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let labels = inspect
            .get("Config")
            .and_then(|v| v.get("Labels"))
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        let current_hash = labels
            .get("io.zeroscale.config_hash")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if current_hash != config_hash {
            if running {
                let _ = block_on(docker.stop_container(cid, 10));
            }
            let _ = block_on(docker.remove_container(cid, true));
            let mut final_id = String::new();
            if desired_state != "stopped" {
                let create_id = block_on(docker.create_container(
                    id,
                    &build_container_create(id, &desired_image, &config_hash, project),
                ))?;
                block_on(docker.start_container(&create_id))?;
                final_id = create_id;
            }
            let state = if desired_state == "stopped" {
                "stopped"
            } else {
                "running"
            };
            return Ok(ProjectStatus::new_success(
                id,
                "container",
                state,
                json!({ "container_id": final_id, "image": desired_image, "config_hash": config_hash }),
            ));
        }
        if desired_state == "running" && !running {
            block_on(docker.start_container(cid))?;
        }
        if desired_state == "stopped" && running {
            block_on(docker.stop_container(cid, 10))?;
        }
        let final_state = if desired_state == "running" {
            "running"
        } else {
            "stopped"
        };
        return Ok(ProjectStatus::new_success(
            id,
            "container",
            final_state,
            json!({ "container_id": cid, "image": desired_image, "config_hash": config_hash }),
        ));
    }

    if desired_state == "stopped" {
        return Ok(ProjectStatus::new_success(
            id,
            "container",
            "stopped",
            json!({ "container_id": "", "image": desired_image, "config_hash": config_hash }),
        ));
    }
    let create_id = block_on(docker.create_container(
        id,
        &build_container_create(id, &desired_image, &config_hash, project),
    ))?;
    block_on(docker.start_container(&create_id))?;
    Ok(ProjectStatus::new_success(
        id,
        "container",
        "running",
        json!({ "container_id": create_id, "image": desired_image, "config_hash": config_hash }),
    ))
}

fn container_has_name(container: &Value, name: &str) -> bool {
    let names = container.get("Names").and_then(|v| v.as_array());
    if let Some(names) = names {
        for n in names {
            if let Some(n) = n.as_str() {
                if n.trim_start_matches('/') == name {
                    return true;
                }
            }
        }
    }
    false
}

fn build_container_create(id: &str, image: &str, config_hash: &str, project: &Value) -> Value {
    let env = parse_env(project.get("env"));
    let (exposed, bindings) = parse_ports(project.get("ports"));
    let (binds, mounts) = parse_binds_and_mounts(project.get("volumes"), project.get("mounts"));
    let restart_policy = parse_restart(project);
    let user = project.get("user").and_then(|v| v.as_str());
    let privileged = project.get("privileged").and_then(|v| v.as_bool());
    let network_mode = project.get("network_mode").and_then(|v| v.as_str());
    let cap_add = parse_string_list(project.get("cap_add"));
    let devices = parse_devices(project.get("devices"));

    let mut labels = BTreeMap::new();
    labels.insert(
        "io.zeroscale.project".to_string(),
        Value::String(id.to_string()),
    );
    labels.insert(
        "io.zeroscale.config_hash".to_string(),
        Value::String(config_hash.to_string()),
    );

    let mut host_config = json!({});
    if !bindings.is_empty() {
        host_config["PortBindings"] = Value::Object(bindings);
    }
    if !binds.is_empty() {
        host_config["Binds"] = Value::Array(binds.into_iter().map(Value::String).collect());
    }
    if !mounts.is_empty() {
        host_config["Mounts"] = Value::Array(mounts);
    }
    if let Some(restart) = restart_policy {
        host_config["RestartPolicy"] = restart;
    }
    if let Some(mode) = network_mode {
        host_config["NetworkMode"] = Value::String(mode.to_string());
    }
    if let Some(privileged) = privileged {
        host_config["Privileged"] = Value::Bool(privileged);
    }
    if !cap_add.is_empty() {
        host_config["CapAdd"] = Value::Array(cap_add.into_iter().map(Value::String).collect());
    }
    if !devices.is_empty() {
        host_config["Devices"] = Value::Array(devices);
    }

    let mut cfg = json!({
        "Image": image,
        "Labels": labels
    });
    if !env.is_empty() {
        cfg["Env"] = Value::Array(env.into_iter().map(Value::String).collect());
    }
    if !exposed.is_empty() {
        cfg["ExposedPorts"] = Value::Object(exposed);
    }
    if let Some(user) = user {
        cfg["User"] = Value::String(user.to_string());
    }
    if host_config
        .as_object()
        .map(|o| !o.is_empty())
        .unwrap_or(false)
    {
        cfg["HostConfig"] = host_config;
    }
    cfg
}

fn parse_env(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::Object(map)) => map
            .iter()
            .map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or(&v.to_string())))
            .collect(),
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_ports(
    val: Option<&Value>,
) -> (
    serde_json::Map<String, Value>,
    serde_json::Map<String, Value>,
) {
    let mut exposed = serde_json::Map::new();
    let mut bindings = serde_json::Map::new();
    let Some(list) = val.and_then(|v| v.as_array()) else {
        return (exposed, bindings);
    };
    for item in list {
        let Some(spec) = item.as_str() else {
            continue;
        };
        if let Some(binding) = parse_port_binding(spec) {
            let key = format!("{}/{}", binding.container_port, binding.proto);
            exposed.insert(key.clone(), json!({}));
            let entry = json!([{
                "HostPort": binding.host_port,
                "HostIp": binding.host_ip.unwrap_or_else(|| "".to_string())
            }]);
            bindings.insert(key, entry);
        }
    }
    (exposed, bindings)
}

fn parse_binds_and_mounts(
    volumes: Option<&Value>,
    mounts: Option<&Value>,
) -> (Vec<String>, Vec<Value>) {
    let mut binds = Vec::new();
    let mut out_mounts = Vec::new();

    if let Some(list) = volumes.and_then(|v| v.as_array()) {
        for item in list {
            if let Some(s) = item.as_str() {
                binds.push(s.to_string());
            }
        }
    }
    if let Some(list) = mounts.and_then(|v| v.as_array()) {
        for item in list {
            if let Some(s) = item.as_str() {
                binds.push(s.to_string());
                continue;
            }
            if let Some(obj) = item.as_object() {
                out_mounts.push(Value::Object(obj.clone()));
            }
        }
    }
    (binds, out_mounts)
}

fn parse_restart(project: &Value) -> Option<Value> {
    let name = project
        .get("restart_policy")
        .or_else(|| project.get("restart"))
        .and_then(|v| v.as_str())?;
    Some(json!({ "Name": name }))
}

#[derive(Debug)]
struct PortBinding {
    host_port: String,
    container_port: String,
    proto: String,
    host_ip: Option<String>,
}

fn parse_port_binding(spec: &str) -> Option<PortBinding> {
    let mut proto = "tcp".to_string();
    let mut base = spec;
    if let Some((b, p)) = spec.rsplit_once('/') {
        base = b;
        proto = p.to_string();
    }
    let parts: Vec<&str> = base.split(':').collect();
    if parts.len() == 2 {
        return Some(PortBinding {
            host_port: parts[0].to_string(),
            container_port: parts[1].to_string(),
            proto,
            host_ip: None,
        });
    }
    if parts.len() == 3 {
        return Some(PortBinding {
            host_ip: Some(parts[0].to_string()),
            host_port: parts[1].to_string(),
            container_port: parts[2].to_string(),
            proto,
        });
    }
    None
}

fn parse_string_list(val: Option<&Value>) -> Vec<String> {
    let Some(list) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect()
}

fn parse_devices(val: Option<&Value>) -> Vec<Value> {
    let Some(list) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list {
        if let Some(s) = item.as_str() {
            let parts: Vec<&str> = s.split(':').collect();
            if parts.len() >= 2 {
                out.push(json!({
                    "PathOnHost": parts[0],
                    "PathInContainer": parts[1],
                    "CgroupPermissions": parts.get(2).copied().unwrap_or("rwm")
                }));
            }
            continue;
        }
        if let Some(obj) = item.as_object() {
            out.push(Value::Object(obj.clone()));
        }
    }
    out
}

fn compute_container_hash(project: &Value) -> Result<String, String> {
    let mut obj = serde_json::Map::new();
    for key in [
        "id",
        "image",
        "tag",
        "env",
        "ports",
        "volumes",
        "restart_policy",
        "restart",
        "state",
        "network_mode",
        "privileged",
        "user",
        "cap_add",
        "devices",
        "mounts",
    ] {
        if let Some(v) = project.get(key) {
            obj.insert(key.to_string(), v.clone());
        }
    }
    let canonical =
        serde_jcs::to_vec(&Value::Object(obj)).map_err(|_| "hash canonicalize".to_string())?;
    let digest = sha2::Sha256::digest(&canonical);
    Ok(hex::encode(digest))
}

fn block_on<F, T>(future: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        tokio::task::block_in_place(|| handle.block_on(future))
    } else {
        let rt = tokio::runtime::Runtime::new().map_err(|e| format!("runtime: {e}"))?;
        rt.block_on(future)
    }
}
