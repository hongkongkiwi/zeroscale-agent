use serde::{Deserialize, Serialize};
use sysinfo::{Disks, System};

use crate::docker_client::DockerClient;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub agent_version: String,
    pub os: OsInfo,
    pub uptime_secs: u64,
    pub cpu: CpuInfo,
    pub memory: MemInfo,
    pub disk: DiskInfo,
    pub docker: DockerInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsInfo {
    pub name: String,
    pub arch: String,
    pub kernel: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuInfo {
    pub cores: u32,
    pub load_1m: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerInfo {
    pub version: String,
    pub api_version: String,
    pub root_dir: String,
    pub driver: String,
    pub cgroup_version: String,
    pub containers_total: u64,
    pub containers_running: u64,
}

pub async fn collect(agent_version: &str, docker: Option<&DockerClient>) -> SystemInfo {
    let mut sys = System::new_all();
    sys.refresh_all();

    let cpu_count = sys.cpus().len() as u32;
    let load_1m = System::load_average().one as f32;
    let total_mem = sys.total_memory() * 1024;
    let free_mem = sys.available_memory() * 1024;

    let disks = Disks::new_with_refreshed_list();
    let (disk_total, disk_free) = disks.iter().fold((0u64, 0u64), |(t, f), d| {
        (t + d.total_space(), f + d.available_space())
    });

    let mut docker_info = DockerInfo {
        version: "unknown".to_string(),
        api_version: "unknown".to_string(),
        root_dir: "unknown".to_string(),
        driver: "unknown".to_string(),
        cgroup_version: "unknown".to_string(),
        containers_total: 0,
        containers_running: 0,
    };

    if let Some(d) = docker {
        if let Ok(v) = d.get_version().await {
            docker_info.version = v
                .get("Version")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            docker_info.api_version = v
                .get("ApiVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            docker_info.root_dir = v
                .get("DockerRootDir")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            docker_info.driver = v
                .get("Driver")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            docker_info.cgroup_version = v
                .get("CgroupVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
        }
        if let Ok(list) = d.list_containers(true).await {
            docker_info.containers_total = list.len() as u64;
            let mut running = 0u64;
            for c in list {
                if c.get("State")
                    .and_then(|v| v.as_str())
                    .map(|s| s == "running")
                    .unwrap_or(false)
                {
                    running += 1;
                }
            }
            docker_info.containers_running = running;
        }
    }

    SystemInfo {
        agent_version: agent_version.to_string(),
        os: OsInfo {
            name: System::name().unwrap_or_else(|| "unknown".to_string()),
            arch: std::env::consts::ARCH.to_string(),
            kernel: System::kernel_version().unwrap_or_else(|| "unknown".to_string()),
        },
        uptime_secs: System::uptime(),
        cpu: CpuInfo {
            cores: cpu_count,
            load_1m,
        },
        memory: MemInfo {
            total_bytes: total_mem,
            free_bytes: free_mem,
        },
        disk: DiskInfo {
            total_bytes: disk_total,
            free_bytes: disk_free,
        },
        docker: docker_info,
    }
}
