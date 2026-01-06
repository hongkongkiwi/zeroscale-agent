#![allow(dead_code)]

mod audit;
mod compose_schema;
mod config;
mod control;
mod control_poll;
mod desired_state;
mod dispatch;
mod docker_client;
mod enrollment;
mod envelope;
mod heartbeat;
mod join_token;
mod keystore;
mod outbox;
mod payload_schema;
mod policy;
mod project_status;
mod reconcile_loop;
mod reconciler;
mod reporter;
mod state;
mod status;
mod status_store;
mod system_info;
mod tls_client;
mod transport;
mod tunnel;
mod update_apply;
mod update_manifest;
mod update_status;

use crate::dispatch::ControlProcessor;
use clap::{Parser, Subcommand};
use std::path::Path;

#[derive(Parser)]
#[command(name = "zeroscale-agent")]
#[command(about = "Zeroscale Docker agent", long_about = None)]
struct Cli {
    /// Path to config file (JSON)
    #[arg(long)]
    config: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the agent daemon
    Run,
    /// Apply a policy file (requires local operator confirmation)
    PolicyApply {
        /// Path to policy file
        #[arg(long)]
        file: String,
    },
    /// Handle a control envelope via CLI
    Control {
        /// JSON envelope input
        #[arg(long)]
        envelope: String,
    },
    /// Enroll using a join token
    Enroll {
        /// Join token JSON
        #[arg(long)]
        token: String,
        /// Output directory for key and CSR
        #[arg(long)]
        out_dir: Option<String>,
    },
    /// Drain outbox and optionally delete files (for testing)
    DrainOutbox {
        /// Delete files after creating batch preview
        #[arg(long, default_value_t = false)]
        delete: bool,
    },
    /// Drain outbox and mark delivered (alias for drain-outbox --delete)
    DrainOutboxDelete,
    /// Validate outbox payloads against schemas
    LintOutbox,
    /// Show outbox queue stats (count + bytes)
    OutboxStats,
    /// Emit an update status event (manual test)
    EmitUpdateStatus {
        /// Status string (e.g., downloaded, verified, applied)
        #[arg(long)]
        status: String,
        /// Message text
        #[arg(long, default_value = "")]
        message: String,
    },
    /// Verify an update manifest signature
    VerifyUpdate {
        /// Path to update manifest JSON
        #[arg(long)]
        file: String,
    },
    /// Stage an update (download + verify only)
    StageUpdate {
        /// Path to update manifest JSON
        #[arg(long)]
        file: String,
    },
    /// Apply a staged update (tarball only)
    ApplyUpdate {
        /// Path to update manifest JSON
        #[arg(long)]
        file: String,
    },
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Command::Run => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            if let Err(err) = cfg.validate_for_run() {
                eprintln!("config invalid: {err}");
                std::process::exit(1);
            }
            let state_path = format!("{}/agent.json", cfg.state_dir);
            if !Path::new(&cfg.state_dir).exists() {
                if let Err(err) = std::fs::create_dir_all(&cfg.state_dir) {
                    eprintln!("state dir create failed: {err}");
                    std::process::exit(1);
                }
            }
            let mut verifier = envelope::DefaultVerifier::new(
                state_path.clone(),
                cfg.max_clock_skew_ms,
                cfg.nonce_ttl_ms,
                cfg.allow_unsigned,
            );
            if !cfg.allow_unsigned {
                let keys = keystore::KeyStore::load_from_file(&cfg.server_signing_key_path)
                    .or_else(|_| keystore::KeyStore::load_from_dir(&cfg.server_signing_keys_dir))
                    .unwrap_or_default();
                if keys.keys.is_empty() {
                    eprintln!("no signing keys loaded");
                    std::process::exit(1);
                }
                verifier = verifier.with_keys(keys);
            }
            let verifier = std::sync::Arc::new(verifier);
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let processor = std::sync::Arc::new(dispatch::DefaultProcessor::new(
                cfg.policy_path.clone(),
                cfg.state_dir.clone(),
                cfg.docker_socket_path.clone(),
                outbox_cfg.clone(),
                cfg.update_signing_key_path.clone(),
                cfg.update_signing_keys_dir.clone(),
                cfg.max_clock_skew_ms,
            ));

            if let Err(err) =
                control::start_unix_socket(&cfg.control, verifier.clone(), processor.clone())
            {
                eprintln!("unix control failed: {err}");
                std::process::exit(1);
            }
            if cfg.control.https_enabled {
                if let Err(err) =
                    control::start_https(&cfg.control, verifier.clone(), processor.clone())
                {
                    eprintln!("https control failed: {err}");
                    std::process::exit(1);
                }
            }
            control_poll::start_poll(
                control_poll::ControlPollConfig {
                    enabled: cfg.control_poll.enabled,
                    interval_secs: cfg.control_poll.interval_secs,
                    endpoint_url: cfg.control_poll.endpoint_url.clone(),
                    ca_path: cfg.control_poll.ca_path.clone(),
                    client_cert_path: cfg.control_poll.client_cert_path.clone(),
                    client_key_path: cfg.control_poll.client_key_path.clone(),
                },
                verifier.clone(),
                processor.clone(),
            );

            if let Ok(state) = state::load_or_init(&state_path) {
                println!(
                    "zeroscale-agent run (scaffold), last_seq={}",
                    state.last_seq
                );
            } else {
                println!("zeroscale-agent run (scaffold)");
            }

            reconcile_loop::start_periodic(
                cfg.state_dir.clone(),
                cfg.policy_path.clone(),
                cfg.docker_socket_path.clone(),
                outbox_cfg.clone(),
                cfg.reconcile_interval_secs,
                cfg.reconcile_backoff_base_secs,
                cfg.reconcile_backoff_max_secs,
            );
            reporter::start_batcher(outbox_cfg.clone());
            if cfg.transport.enabled {
                transport::start_transport(
                    transport::TransportClientConfig {
                        batch_interval_secs: cfg.transport.batch_interval_secs,
                        endpoint_url: cfg.transport.endpoint_url.clone(),
                        ca_path: cfg.transport.ca_path.clone(),
                        client_cert_path: cfg.transport.client_cert_path.clone(),
                        client_key_path: cfg.transport.client_key_path.clone(),
                        state_path: state_path.clone(),
                        agent_id: cfg.agent_id.clone(),
                    },
                    outbox_cfg.clone(),
                );
            }

            let docker = docker_client::DockerClient::new(cfg.docker_socket_path.clone());
            let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
            loop {
                let info = rt.block_on(system_info::collect(
                    env!("CARGO_PKG_VERSION"),
                    Some(&docker),
                ));
                let ts = time::OffsetDateTime::now_utc()
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_default();
                let _ = state::update_last_seen(&state_path, &ts);
                let payload = status::StatusPayload {
                    agent_id: cfg.agent_id.clone(),
                    agent_version: env!("CARGO_PKG_VERSION").to_string(),
                    ts: ts.clone(),
                    system: serde_json::to_value(&info).unwrap_or(serde_json::Value::Null),
                };
                let payload_value =
                    serde_json::to_value(&payload).unwrap_or(serde_json::Value::Null);
                if let Err(err) = payload_schema::validate_status(&payload_value) {
                    eprintln!("status payload validation failed: {err}");
                }
                let hb = heartbeat::Heartbeat {
                    agent_id: cfg.agent_id.clone(),
                    agent_version: env!("CARGO_PKG_VERSION").to_string(),
                    ts,
                };
                println!(
                    "status: uptime={}s, mem_free={} bytes, disk_free={} bytes",
                    info.uptime_secs, info.memory.free_bytes, info.disk.free_bytes
                );
                if let Err(err) = outbox::enqueue_status(&outbox_cfg, &payload) {
                    eprintln!("outbox status enqueue failed: {err}");
                }
                if let Err(err) = outbox::enqueue_heartbeat(&outbox_cfg, &hb) {
                    eprintln!("outbox heartbeat enqueue failed: {err}");
                }
                std::thread::sleep(std::time::Duration::from_secs(cfg.status_interval_secs));
            }
        }
        Command::PolicyApply { file } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let state_path = format!("{}/agent.json", cfg.state_dir);
            if !Path::new(&cfg.state_dir).exists() {
                if let Err(err) = std::fs::create_dir_all(&cfg.state_dir) {
                    eprintln!("state dir create failed: {err}");
                    std::process::exit(1);
                }
            }
            if let Err(err) = policy::apply_policy(&file, &state_path) {
                eprintln!("policy apply failed: {err}");
                std::process::exit(1);
            }
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let ts = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| "".to_string());
            let payload = update_status::UpdateStatus {
                agent_id: cfg.agent_id.clone(),
                agent_version: env!("CARGO_PKG_VERSION").to_string(),
                ts,
                status: "policy_applied".to_string(),
                message: format!("policy applied: {file}"),
            };
            let _ = outbox::enqueue_update_status(&outbox_cfg, &payload);
            println!("policy applied: {file}");
        }
        Command::Control { envelope } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let state_path = format!("{}/agent.json", cfg.state_dir);
            let processor = dispatch::DefaultProcessor::new(
                cfg.policy_path.clone(),
                cfg.state_dir.clone(),
                cfg.docker_socket_path.clone(),
                outbox::OutboxConfig {
                    dir: cfg.report.outbox_dir.clone(),
                    max_batch: cfg.report.max_batch_size,
                    max_bytes: cfg.report.max_queue_bytes,
                },
                cfg.update_signing_key_path.clone(),
                cfg.update_signing_keys_dir.clone(),
                cfg.max_clock_skew_ms,
            );
            let mut verifier = envelope::DefaultVerifier::new(
                state_path,
                cfg.max_clock_skew_ms,
                cfg.nonce_ttl_ms,
                cfg.allow_unsigned,
            );
            if !cfg.allow_unsigned {
                let keys = keystore::KeyStore::load_from_file(&cfg.server_signing_key_path)
                    .or_else(|_| keystore::KeyStore::load_from_dir(&cfg.server_signing_keys_dir))
                    .unwrap_or_default();
                if keys.keys.is_empty() {
                    eprintln!("no signing keys loaded");
                    std::process::exit(1);
                }
                verifier = verifier.with_keys(keys);
            }
            let env = match envelope::parse_and_verify_with(&verifier, &envelope) {
                Ok(v) => v,
                Err(err) => {
                    eprintln!("control failed: {err}");
                    std::process::exit(1);
                }
            };
            if let Err(err) = processor.handle(env) {
                eprintln!("control failed: {err}");
                std::process::exit(1);
            }
            println!("control envelope accepted");
        }
        Command::Enroll { token, out_dir } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let state_path = format!("{}/agent.json", cfg.state_dir);
            if !Path::new(&cfg.state_dir).exists() {
                if let Err(err) = std::fs::create_dir_all(&cfg.state_dir) {
                    eprintln!("state dir create failed: {err}");
                    std::process::exit(1);
                }
            }
            let join: join_token::JoinToken = match serde_json::from_str(&token) {
                Ok(v) => v,
                Err(err) => {
                    eprintln!("join token parse failed: {err}");
                    std::process::exit(1);
                }
            };
            let keys = keystore::KeyStore::load_from_file(&cfg.server_signing_key_path)
                .or_else(|_| keystore::KeyStore::load_from_dir(&cfg.server_signing_keys_dir))
                .unwrap_or_default();
            if keys.keys.is_empty() {
                eprintln!("no join token verification keys loaded");
                std::process::exit(1);
            }
            if let Err(err) = join_token::verify_join_token(&join, &keys) {
                eprintln!("join token invalid: {err}");
                std::process::exit(1);
            }
            let out_dir = out_dir.unwrap_or_else(|| format!("{}/enroll", cfg.state_dir));
            let output = match enrollment::generate_csr(&join.agent_id, &out_dir) {
                Ok(v) => v,
                Err(err) => {
                    eprintln!("csr generation failed: {err}");
                    std::process::exit(1);
                }
            };
            if let Err(err) = state::update_enrollment(
                &state_path,
                &join.agent_id,
                &join.ca_fingerprint,
                &join.server_url,
            ) {
                eprintln!("update enrollment failed: {err}");
                std::process::exit(1);
            }
            println!(
                "enrolled agent_id={} server_url={} csr={} key={}",
                join.agent_id, join.server_url, output.csr_path, output.key_path
            );
        }
        Command::DrainOutbox { delete } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let batch = reporter::build_batch(&outbox_cfg).unwrap_or_else(|err| {
                eprintln!("outbox read failed: {err}");
                std::process::exit(1);
            });
            if let Err(err) = reporter::write_batch_preview(&outbox_cfg.dir, &batch) {
                eprintln!("write batch preview failed: {err}");
                std::process::exit(1);
            }
            if delete {
                if let Err(err) = reporter::mark_delivered(&batch) {
                    eprintln!("delete outbox files failed: {err}");
                    std::process::exit(1);
                }
            }
            println!("outbox batch size={}", batch.payloads.len());
        }
        Command::DrainOutboxDelete => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let batch = reporter::build_batch(&outbox_cfg).unwrap_or_else(|err| {
                eprintln!("outbox read failed: {err}");
                std::process::exit(1);
            });
            if let Err(err) = reporter::write_batch_preview(&outbox_cfg.dir, &batch) {
                eprintln!("write batch preview failed: {err}");
                std::process::exit(1);
            }
            if let Err(err) = reporter::mark_delivered(&batch) {
                eprintln!("delete outbox files failed: {err}");
                std::process::exit(1);
            }
            println!("outbox batch size={} deleted", batch.payloads.len());
        }
        Command::LintOutbox => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            if let Err(err) = outbox::lint_outbox(&outbox_cfg) {
                eprintln!("outbox lint failed: {err}");
                std::process::exit(1);
            }
            println!("outbox lint ok");
        }
        Command::OutboxStats => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let (count, bytes) = outbox::outbox_stats(&outbox_cfg).unwrap_or_else(|err| {
                eprintln!("outbox stats failed: {err}");
                std::process::exit(1);
            });
            println!("outbox count={} bytes={}", count, bytes);
        }
        Command::EmitUpdateStatus { status, message } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let ts = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| "".to_string());
            let payload = update_status::UpdateStatus {
                agent_id: cfg.agent_id.clone(),
                agent_version: env!("CARGO_PKG_VERSION").to_string(),
                ts,
                status,
                message,
            };
            if let Err(err) = outbox::enqueue_update_status(&outbox_cfg, &payload) {
                eprintln!("update status enqueue failed: {err}");
                std::process::exit(1);
            }
            println!("update status queued");
        }
        Command::VerifyUpdate { file } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let data = std::fs::read_to_string(&file).unwrap_or_else(|err| {
                eprintln!("read update manifest failed: {err}");
                std::process::exit(1);
            });
            let manifest: update_manifest::UpdateManifest = serde_json::from_str(&data)
                .unwrap_or_else(|err| {
                    eprintln!("parse update manifest failed: {err}");
                    std::process::exit(1);
                });
            let keys = keystore::KeyStore::load_from_file(&cfg.update_signing_key_path)
                .or_else(|_| keystore::KeyStore::load_from_dir(&cfg.update_signing_keys_dir))
                .unwrap_or_default();
            if keys.keys.is_empty() {
                eprintln!("no update signing keys loaded");
                std::process::exit(1);
            }
            if let Err(err) = update_manifest::verify_manifest(
                &manifest,
                &keys,
                cfg.max_clock_skew_ms,
                env!("CARGO_PKG_VERSION"),
            ) {
                eprintln!("update manifest invalid: {err}");
                std::process::exit(1);
            }
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let ts = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| "".to_string());
            let payload = update_status::UpdateStatus {
                agent_id: cfg.agent_id.clone(),
                agent_version: env!("CARGO_PKG_VERSION").to_string(),
                ts,
                status: "verified".to_string(),
                message: format!("update manifest verified: {}", manifest.version),
            };
            let _ = outbox::enqueue_update_status(&outbox_cfg, &payload);
            println!("update manifest verified");
        }
        Command::StageUpdate { file } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let data = std::fs::read_to_string(&file).unwrap_or_else(|err| {
                eprintln!("read update manifest failed: {err}");
                std::process::exit(1);
            });
            let manifest: update_manifest::UpdateManifest = serde_json::from_str(&data)
                .unwrap_or_else(|err| {
                    eprintln!("parse update manifest failed: {err}");
                    std::process::exit(1);
                });
            let keys = keystore::KeyStore::load_from_file(&cfg.update_signing_key_path)
                .or_else(|_| keystore::KeyStore::load_from_dir(&cfg.update_signing_keys_dir))
                .unwrap_or_default();
            if keys.keys.is_empty() {
                eprintln!("no update signing keys loaded");
                std::process::exit(1);
            }
            if let Err(err) = update_manifest::verify_manifest(
                &manifest,
                &keys,
                cfg.max_clock_skew_ms,
                env!("CARGO_PKG_VERSION"),
            ) {
                eprintln!("update manifest invalid: {err}");
                std::process::exit(1);
            }
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            let rt = tokio::runtime::Runtime::new().expect("update runtime");
            if let Err(err) = rt.block_on(update_apply::stage_update(
                &manifest,
                &cfg.state_dir,
                &outbox_cfg,
                &cfg.agent_id,
                env!("CARGO_PKG_VERSION"),
            )) {
                eprintln!("update stage failed: {err}");
                std::process::exit(1);
            }
            println!("update staged");
        }
        Command::ApplyUpdate { file } => {
            let cfg = config::AgentConfig::load(cli.config).unwrap_or_default();
            let data = std::fs::read_to_string(&file).unwrap_or_else(|err| {
                eprintln!("read update manifest failed: {err}");
                std::process::exit(1);
            });
            let manifest: update_manifest::UpdateManifest = serde_json::from_str(&data)
                .unwrap_or_else(|err| {
                    eprintln!("parse update manifest failed: {err}");
                    std::process::exit(1);
                });
            let outbox_cfg = outbox::OutboxConfig {
                dir: cfg.report.outbox_dir.clone(),
                max_batch: cfg.report.max_batch_size,
                max_bytes: cfg.report.max_queue_bytes,
            };
            if let Err(err) = update_apply::apply_update(
                &manifest,
                &cfg.state_dir,
                &outbox_cfg,
                &cfg.agent_id,
                env!("CARGO_PKG_VERSION"),
            ) {
                eprintln!("update apply failed: {err}");
                std::process::exit(1);
            }
            println!("update applied (restart required)");
        }
    }
}
