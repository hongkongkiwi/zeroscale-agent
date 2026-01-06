# Zeroscale Agent Protocol (v1)

## Transports
- Realtime: WebSocket over TLS with mTLS authentication.
- Push: SSH into host and invoke a local agent control interface.

## Envelope
All messages are wrapped in a signed envelope.

```json
{
  "agent_id": "uuid",
  "seq": 1234,
  "ts": "2026-01-06T12:00:00Z",
  "ttl_ms": 30000,
  "nonce": "base64",
  "type": "desired_state_update",
  "payload": { ... },
  "signature": "base64(ed25519_sig)"
}
```

### Envelope Rules
- Agent rejects if `seq` <= last_seq.
- Agent rejects if `ts + ttl_ms` is expired.
- Agent rejects if `nonce` was seen within ttl window.
- `signature` is over the canonical JSON form of the envelope
  with `signature` field excluded.
- Agent allows a limited clock skew (`max_clock_skew_ms`) to avoid false rejects.

## Push Interfaces (local)
- CLI: root-only command that accepts a single envelope JSON payload.
- UNIX socket: root + agent group permissions, accepts a single envelope JSON payload.
- HTTPS server: optional, disabled by default, loopback bind, mTLS required.

### HTTPS Control Endpoint (if enabled)
- `POST /control/envelope`
- Request body: envelope JSON
- Response: JSON with success/error and verification detail
- Client cert must match an allowlist and pass revocation checks.
- Request body size limit and strict method/path allowlist.
- TLS 1.2+ only, prefer TLS 1.3, disable weak ciphers.

## Enrollment (Join Token)
The agent bootstraps identity using a signed join token.

```json
{
  "agent_id": "uuid",
  "server_url": "https://control.example.com",
  "server_ca_fingerprint": "sha256:...",
  "expires_at": "2026-01-06T12:00:00Z",
  "signature": "base64(ed25519_sig)"
}
```

### Enrollment Rules
- Agent pins `server_ca_fingerprint` during first connect.
- Token must be unexpired and signature-verified before issuing a cert.
- Agent generates a keypair locally and submits a CSR with the token.
- Re-enrollment requires operator override and a new join token.

## Message Types (server -> agent)
- `desired_state_update`
  - Full desired state for the agent.
- `command`
  - One-off actions (exec, logs, pause) with explicit audit.
- `rotate_credentials`
  - Provides new short-lived tokens or cert metadata.
- `update_available`
  - Signed update manifest with method hints.
- `tunnel_request`
  - Request a short-lived reverse tunnel with encrypted credentials.

## Message Types (agent -> server)
- `status_update`
  - Observed state summary and health.
- `audit_event`
  - Applied changes, failures, and security rejections.
- `heartbeat`
  - Lightweight liveness and version info.
- `project_status_update`
  - Per-project apply result and state.
- `update_status`
  - Downloaded/verified/applied/rolled back.
- `tunnel_status`
  - Tunnel opened/closed and error states.

## System Info Payload (status_update)
Keep this minimal and Docker-relevant to reduce attack surface.

```json
{
  "agent_version": "0.1.0",
  "os": {
    "name": "linux",
    "arch": "x86_64",
    "kernel": "6.5.0"
  },
  "uptime_secs": 123456,
  "cpu": { "cores": 4, "load_1m": 0.42 },
  "memory": { "total_bytes": 8589934592, "free_bytes": 2147483648 },
  "disk": { "total_bytes": 107374182400, "free_bytes": 53687091200 },
  "docker": {
    "version": "25.0.0",
    "api_version": "1.45",
    "root_dir": "/var/lib/docker",
    "driver": "overlay2",
    "cgroup_version": "v2",
    "containers_total": 12,
    "containers_running": 5
  }
}
```

### System Info Rules
- Do not include environment variables or secrets.
- Do not include full process lists or network configs.
- Sample at a fixed interval; avoid high-frequency collection.

## Join Token (enrollment)
Join token is signed by the control plane and used for initial enrollment.

```json
{
  "agent_id": "agent-123",
  "server_url": "https://control.example.com",
  "ca_fingerprint": "sha256:...",
  "exp": 1767748800,
  "signature": "base64(ed25519_sig)"
}
```

Rules:
- Signature is over canonical JSON (RFC 8785), excluding `signature`.
- `exp` is a Unix timestamp; token is rejected if expired.
- Agent generates a keypair + CSR and submits CSR to the control plane.
- CSR is DER-encoded by default in the CLI helper.

## Outbound Queue (agent)
- Agent writes `status_update`, `audit_event`, `heartbeat`, and `project_status_update` to an on-disk outbox.
- Files are JSON payloads with a timestamped filename.
- The transport layer will batch and deliver later; outbox is bounded.
- A local batcher can build preview batches to validate payload shape.
- Optional transport POSTs batches to the control server over mTLS.

## Transport Endpoint (server)
- Agent POSTs a JSON array of `{ type, payload }` objects to a single endpoint.
- Example endpoint: `POST /agent/report` (mTLS required).
- Agent includes `X-Zeroscale-Agent-ID` header.
- Server responds `200` to accept and delete batch; non-2xx keeps files queued.

### Transport Batch Example
```json
[
  { "type": "status_update", "payload": { "agent_id": "agent-123", "agent_version": "0.1.0", "ts": "2026-01-06T12:00:00Z", "system": {} } },
  { "type": "heartbeat", "payload": { "agent_id": "agent-123", "agent_version": "0.1.0", "ts": "2026-01-06T12:00:00Z" } }
]
```

## Control Poll Endpoint (server)
- Agent can GET a control endpoint that returns an array of envelopes.
- Example endpoint: `GET /agent/control` (mTLS required).
- If no work, server should respond `204 No Content`.

## Heartbeat Payload (heartbeat)
```json
{
  "agent_id": "agent-123",
  "agent_version": "0.1.0",
  "ts": "2026-01-06T12:00:00Z"
}
```

## Project Status Payload (project_status_update)
```json
{
  "id": "redis",
  "kind": "container",
  "applied": true,
  "state": "running",
  "message": "applied",
  "last_applied_ts": "2026-01-06T12:00:00Z",
  "detail": {
    "container_id": "abcd1234",
    "image": "redis:7.2.4",
    "config_hash": "hex"
  }
}
```

## Update Status Payload (update_status)
```json
{
  "agent_id": "agent-123",
  "agent_version": "0.1.0",
  "ts": "2026-01-06T12:00:00Z",
  "status": "downloaded",
  "message": "update artifact downloaded"
}
```

## Schemas
- status_update: docs/status_schema.json
- audit_event: docs/audit_schema.json
- heartbeat: docs/heartbeat_schema.json
- project_status_update: docs/project_status_schema.json
- update_status: docs/update_status_schema.json

## Validation
- Agent validates outbound payloads against the schemas before enqueueing.

## Desired State Payload (summary)
```json
{
  "projects": [
    {
      "id": "web-prod",
      "kind": "compose",
      "compose_spec": { ... },
      "secrets": [
        {
          "id": "db_password",
          "alg": "x25519-aesgcm",
          "nonce": "...",
          "ciphertext": "..."
        }
      ]
    },
    {
      "id": "redis",
      "kind": "container",
      "image": "redis",
      "tag": "7.2.4",
      "state": "running",
      "env": { "TZ": "UTC" },
      "ports": ["6379:6379"],
      "volumes": ["redis-data:/data"]
    }
  ]
}
```

### Desired State Rules
- Agent validates compose spec JSON against a schema
  (see docs/compose_schema.json).
- Project IDs are sanitized (lowercase, [a-z0-9-], max length).
- Unsafe container settings are rejected unless explicitly allowlisted.
- Container `state` defaults to `running`; supported values: `running`, `stopped`.

## Update Manifest (summary)
The update manifest is signed and then delivered inside the envelope.
The agent verifies both the envelope signature and the manifest signature.

```json
{
  "version": "0.2.0",
  "install_type": "tarball",
  "artifact": {
    "url": "https://updates.example.com/zeroscale-agent/0.2.0/agent.tgz",
    "sha256": "hex",
    "size_bytes": 1234567
  },
  "image": {
    "ref": "registry.example.com/zeroscale-agent:0.2.0",
    "digest": "sha256:..."
  },
  "package": {
    "name": "zeroscale-agent",
    "version": "0.2.0",
    "repo_url": "https://packages.example.com/zeroscale"
  },
  "signed_at": "2026-01-06T12:00:00Z",
  "ttl_ms": 3600000,
  "allow_downgrade": false,
  "signature": "base64(ed25519_sig)"
}
```

### Manifest Rules
- `install_type` must match the agent's detected install type.
- `signature` is over canonical JSON (RFC 8785), excluding `signature`.
- `artifact` is required for `tarball` updates.
- `image` is required for `container` updates.
- `package` is required for `deb`/`rpm` updates.
- Manifest is signed with a dedicated update key (distinct from the server key).
- Agent refuses downgrades unless `allow_downgrade` is true.

## Crypto
- mTLS: agent certs issued by your CA; server pins CA.
- Command signing: Ed25519 server key.
- Secret encryption: X25519 + AES-GCM envelope.
- Update manifest signing: Ed25519 update key (dedicated).

## Canonicalization
- Use RFC 8785 (JSON Canonicalization Scheme) for signing.
- Reject if canonicalized payload does not verify.

## Compatibility Notes
- WebSocket JSON is the default for max compatibility.
- gRPC can be added later with the same envelope semantics.
- HTTPS control server is optional; prefer SSH or local socket to keep
  attack surface minimal.
- Reverse tunnel mode is optional and disabled by default.

## Reverse Tunnel Lifecycle (summary)
- Server sets tunnel status to `REQUIRED` with encrypted creds.
- Agent opens tunnel, reports `ACTIVE`.
- On inactivity timeout or server signal, agent closes tunnel and reports `IDLE`.
- Credentials are short-lived and unique per session.
- Tunnel scope is limited to Docker Engine API only (no host shell).
  Implementation: agent-side Docker API proxy that only forwards whitelisted
  Docker API paths and methods; non-matching requests are rejected.
- Agent sends periodic keepalives while ACTIVE to avoid idle drop.
- On close, agent sends a final state snapshot and revokes tunnel creds.

## Docker API Proxy Allowlist (default)
The reverse tunnel proxy only forwards the following Docker Engine API paths
and methods. All others are rejected.

- GET /_ping
- GET /version
- GET /info
- GET /containers/json
- POST /containers/create
- GET /containers/{id}/json
- GET /containers/{id}/stats
- GET /containers/{id}/logs
- POST /containers/{id}/start
- POST /containers/{id}/stop
- POST /containers/{id}/restart
- POST /containers/{id}/kill
- POST /containers/{id}/pause
- POST /containers/{id}/unpause
- POST /containers/{id}/rename
- POST /containers/{id}/update
- POST /containers/{id}/wait
- GET /images/json
- POST /images/create
- GET /images/{name}/json
- GET /networks/json
- POST /networks/create
- GET /networks/{id}
- POST /networks/{id}/connect
- POST /networks/{id}/disconnect
- GET /volumes
- POST /volumes/create
- GET /volumes/{name}

Note: exec, build, plugins, system prune, and filesystem-related endpoints
are intentionally excluded to minimize attack surface.
