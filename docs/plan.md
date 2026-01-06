# Implementation Plan (v1)

## Phase 0: Project Skeleton
- Rust workspace + agent crate.
- Basic config loading and logging.

## Phase 1: Secure Transport
- mTLS WebSocket client.
- Envelope verification (signature, seq, ttl, nonce).
- Basic heartbeat and status messages.
- Join token enrollment and CSR flow.
- Optional reverse tunnel request/response flow.

## Phase 2: Docker Engine Support (single container)
- Read container state via Docker Engine API.
- Apply desired state: pull, create, start/stop, update.
- Report status diffs.

## Phase 3: Compose Support
- Compose spec JSON -> YAML renderer.
- Apply via `docker compose up -d`.
- Capture status via `docker compose ps` or Engine API filters.

## Phase 4: Reconciliation Loop
- Periodic reconciliation and backoff.
- Failure handling and retry policy.
- Minimal on-disk state (last_seq + last applied).
- Tunnel state machine and inactivity timeout.

## Phase 5: Hardening
- Strict allowlists and project scoping.
- Secrets handling (decrypt in memory, temp files only when needed).
- Systemd unit and hardening defaults.
- Local push auth (unix socket peer creds, HTTPS mTLS allowlist).
- No filesystem browsing endpoints.

## Phase 6: Auto-update
- Update method based on install type (deb/rpm, tarball, container).
- Signed update manifest and artifact verification.
- Staged rollout support (canary).
