# Zeroscale Agent Architecture (v1)

## Goals
- Docker Engine only (swarm/k8s later).
- Outbound-only connectivity by default (no inbound ports on agent).
- Strong command authenticity/integrity (mTLS + server-signed envelopes).
- Minimal attack surface and minimal on-disk state.
- Support single containers and compose projects.
- Support both realtime (agent-connected) and push (SSH-triggered) control paths.

## Non-goals (v1)
- Building images on the agent.
- Swarm or Kubernetes support.
- Local HTTP UI or agent-admin API.
- Filesystem browsing or host file manipulation endpoints.
- GitOps-style build/deploy on the agent.

## High-level Components
- Control Server
  - Stores desired state per agent.
  - Signs command envelopes.
  - Receives status updates and audit events.
- Agent (system service)
  - Maintains outbound mTLS connection.
  - Verifies server identity and command signatures.
  - Reconciles desired vs actual state.
  - Applies changes using Docker Engine API and docker compose CLI.
  - Docker socket path is configurable (default /var/run/docker.sock; env: ZEROSCALE_DOCKER_SOCKET).

## Connectivity Model
- Agent opens a persistent outbound WebSocket over TLS.
- mTLS required; server validates client certs, agent pins server CA.
- WebSocket chosen for maximum compatibility (works through most proxies).
- gRPC can be added later as an alternative transport.
- Optional push mode: server SSHes into host and invokes a local
  agent control interface (CLI, unix socket, or HTTPS server).
- HTTPS control server is optional and disabled by default; it should
  bind to loopback and require mTLS if enabled.
- Optional reverse tunnel mode:
  - Agent keeps a lightweight poll/heartbeat.
  - Server can request a short-lived reverse tunnel when needed.
  - Tunnel credentials are short-lived and encrypted to the agent.
  - Tunnel state machine: IDLE -> REQUIRED -> ACTIVE -> IDLE.
  - Tunnel inactivity timeout closes ACTIVE sessions by default.
  - Tunnel is implemented as an agent-side Docker API proxy (no generic TCP).
  - Poll frequency is configurable to reduce control-plane load.
  - On inactivity close, agent sends a final state snapshot and revokes creds.

## Trust and Security Model
- Agent identity is a per-agent certificate issued by your CA.
- Server signs every command envelope (Ed25519) and agent verifies.
- Replay protection: monotonic sequence number + nonce + TTL.
- Authorization policy enforced on server and verified by agent (allowlist).
- Agent enforces a local safety policy that rejects unsafe container settings
  even if the server requests them, unless explicitly allowlisted.

## Enrollment and Key Management
- Join token bootstrap (recommended):
  - Token contains server URL, server CA fingerprint, agent ID, expiry, and
    signature by the control plane.
  - Agent generates a keypair locally, submits a CSR with the join token, and
    receives an mTLS client cert.
- Certs are short-lived and rotated automatically.
- Revocation uses a server-maintained denylist pushed to agents on connect.
  (CRL/OCSP can be added for enterprise environments.)
- Pinned CA fingerprint is stored in /var/lib/zeroscale-agent/state/agent.json
  with owner-only permissions. Re-enrollment requires explicit operator action
  and a new join token.
- CA rotation uses a dual-trust window:
  - Operator applies a new join token that includes the new CA fingerprint.
  - Agent temporarily trusts both old and new CA fingerprints.
  - After confirmation or timeout, the old CA is removed.

## Desired State Model
- Unified internal model: project with services.
- Execution path:
  - Single container -> Docker Engine API
  - Compose project -> render JSON to YAML -> `docker compose up`
- Agent evaluates an explicit policy file (local) plus a server allowlist
  for unsafe settings before applying any changes.
  - Default policy path: /etc/zeroscale/policy.json (root:agent, 0640).
  - Policy is immutable unless applied via local CLI.
  - Default network isolation per project; cross-project networking must be
    explicitly allowlisted.
- Deployment strategy: Docker (pull/run) only; GitOps is future scope.

## State Storage (minimal)
- /var/lib/zeroscale-agent/state/agent.json
  - last_seq, last_seen, server_fingerprint
- /var/lib/zeroscale-agent/state/desired/<project>.json
- /var/lib/zeroscale-agent/state/rendered/<project>.yaml (compose only)
- /var/lib/zeroscale-agent/state/status/<project>.json
- /var/lib/zeroscale-agent/state/audit.log (append-only JSONL)
- /var/lib/zeroscale-agent/state/outbox/*.json (queued outbound reports)
- /var/lib/zeroscale-agent/state/outbox_batches/latest.json (batch preview)
- /var/lib/zeroscale-agent/state/agent.json includes last transport success/error timestamps and enrollment data.
- /var/lib/zeroscale-agent/state/updates/pending.json (latest verified update manifest)
- /var/lib/zeroscale-agent/state/tunnel/pending.json (tunnel request payload)
- /var/lib/zeroscale-agent/state/enroll/agent.key + agent.csr (join token CSR output)

No history by default. All state files are owner-only (0600/0700).

## Reconcile Loop
- Periodically re-applies desired state from disk to detect drift.
- Per-project exponential backoff on repeated failures.
- Configure with ZEROSCALE_RECONCILE_INTERVAL_SECS, ZEROSCALE_RECONCILE_BACKOFF_BASE_SECS, ZEROSCALE_RECONCILE_BACKOFF_MAX_SECS.

## Outbound Reporting
- Status, project status, audit, and heartbeat events are queued to an on-disk outbox for later delivery.
- Configure with ZEROSCALE_OUTBOX_DIR, ZEROSCALE_OUTBOX_MAX_BATCH, ZEROSCALE_OUTBOX_MAX_BYTES.
- A local batcher builds preview batches (state/outbox_batches) as a transport stub.
- `zeroscale-agent drain-outbox --delete` can be used to test delivery and cleanup.
- `zeroscale-agent drain-outbox-delete` is a convenience alias.
- Agent validates outbound payloads against JSON schemas before enqueueing.
- `zeroscale-agent lint-outbox` validates queued payloads against schemas.
- `zeroscale-agent outbox-stats` shows queued count + bytes.
- `zeroscale-agent emit-update-status --status <value>` queues an update status event.
- Optional mTLS transport can POST batches to a server endpoint.
- Transport config: ZEROSCALE_TRANSPORT_ENABLED, ZEROSCALE_TRANSPORT_INTERVAL_SECS, ZEROSCALE_TRANSPORT_ENDPOINT, ZEROSCALE_TRANSPORT_CA, ZEROSCALE_TRANSPORT_CERT, ZEROSCALE_TRANSPORT_KEY.
- Optional control poll can GET envelopes from a server endpoint.
- Control poll config: ZEROSCALE_CONTROL_POLL_ENABLED, ZEROSCALE_CONTROL_POLL_INTERVAL_SECS, ZEROSCALE_CONTROL_POLL_ENDPOINT, ZEROSCALE_CONTROL_POLL_CA, ZEROSCALE_CONTROL_POLL_CERT, ZEROSCALE_CONTROL_POLL_KEY.

## CLI
- See docs/cli.md for the operator command list.

## Secrets Handling
- Secrets are encrypted by the server to the agent's public key.
- Agent decrypts in memory.
- If compose requires file-based secrets, write to a temp file
  in /run/zeroscale-agent/tmp (tmpfs) with 0600 permissions, then delete.
- Crash cleanup removes any leftover temp secrets on startup.
- Agent encryption keys are rotated alongside mTLS cert rotation.
- Current implementation rejects `secrets` in desired state until decrypt/apply is implemented.

## Reconciliation Loop
1. Receive desired state update (WebSocket or local push).
2. Verify envelope signature, seq, ttl, nonce.
3. Read current Docker state.
4. Diff + plan.
5. Apply with engine/compose executors.
6. Report status + audit event back to server.
7. Periodically send minimal system info (Docker-relevant only).

## Auto-update Strategy
- Update method depends on installation type:
  - deb/rpm: update via package manager.
  - tarball: download verified binary and atomically swap.
  - container: pull signed image and restart.
- Updates are opt-in per agent.
- Server supports staged rollouts (canary).
- All update artifacts and manifests are signed.
- Update flow: receive manifest -> verify signature -> download/pull ->
  verify checksum/digest -> apply -> restart -> rollback on failure.
- Rollback criteria: failed health check or repeated crash within window.
- Anti-downgrade: refuse lower versions unless explicitly allowed in manifest.
- Update signing key paths: ZEROSCALE_UPDATE_SIGNING_KEY_PATH, ZEROSCALE_UPDATE_SIGNING_KEYS_DIR.
- `zeroscale-agent stage-update --file <path>` stages tarball updates (download + verify only).

## Agent-side Safety Policy (default deny)
Unsafe settings are rejected unless explicitly allowlisted per agent:
- privileged containers
- host network, host PID, host IPC
- device passthrough
- bind mounts to /, /proc, /sys, /var/run, or the Docker socket
- running as root unless explicitly allowed
- extra Linux capabilities (cap_add) unless explicitly allowed

## Hardening Checklist
- Outbound-only connection by default; no local listener unless explicitly enabled.
- Runs as a dedicated system user.
- Read-only FS where possible; minimal writable dirs.
- Drop Linux capabilities (if containerized).
- If local control socket is enabled, root + agent group permissions.
- If HTTPS control server is enabled, loopback bind + mTLS + client
  cert allowlist + rate limiting.
- Strict allowlist of operations and project IDs.
- Rate limiting and backoff for repeated failures.

## Operational Patterns (Kamal/Coolify/Dokploy/CapRover inspired)
- SSH push mode uses dedicated per-host keys and pubkey auth.
- Support SSH options like user/port/proxy and keys-only selection.
- If SSH is used, prefer forced-command entries in authorized_keys to
  only invoke the agent CLI (no shell).
- Health-gated rollouts: route traffic to new containers only after
  `/up` returns 200, then drain old traffic before stop.
- If a proxy is used, keep explicit deploy/drain timeouts and avoid
  routing to a target until it is healthy.
- Prefer a dedicated proxy for routing/TLS so the agent does not terminate
  TLS or expose HTTP endpoints.
- If builds are introduced later, prefer an external build server that
  pushes to a registry; deployment nodes remain pull-only.

## IoT Profile (optional)
- Same protocol and security model; tighter defaults for footprint.
- Build: static binary (musl), LTO, strip symbols, panic=abort.
- Connectivity: longer poll interval, aggressive reconnect backoff,
  offline queue for status updates.
- Features: disable HTTPS control server and reverse tunnel by default.
- Policy: stricter limits on ports, mounts, and container count.
