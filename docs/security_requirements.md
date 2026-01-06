# Zeroscale Agent Security Requirements (v1)

## Scope
Applies to the agent, its local control surfaces (CLI, unix socket, HTTPS),
and the agent <-> control server protocol.

## Threat Model (high level)
- Control plane compromise must not automatically yield full host compromise.
- Agent runs with high privileges; local interfaces must be hardened.
- Network adversaries may attempt MITM or replay.
- Secrets must not persist on disk beyond necessary windows.

## Identity and Transport
- mTLS required for realtime transport and HTTPS control server.
- Agent pins server CA fingerprint on first enrollment.
- Client cert allowlist enforced on HTTPS control endpoint.
- TLS 1.2+ only; prefer TLS 1.3.

## Command Authenticity and Replay Protection
- All messages wrapped in signed envelopes (Ed25519).
- Envelopes validated for signature, seq, nonce, and TTL.
- Allow clock skew with `max_clock_skew_ms`.
- Reject stale or duplicate seq/nonces.

## Enrollment
- Join token required for initial registration.
- Token is signed by control plane and has a strict expiry.
- Agent generates keypair locally and submits CSR with join token.

## Revocation and Rotation
- Certs are short-lived; rotate automatically.
- Server maintains a denylist pushed to agents on connect.
- Dedicated update signing key is used for update manifests.
- CA rotation must support a dual-trust window with operator approval.

## Agent-side Safety Policy (default deny)
Agent rejects unsafe container settings unless explicitly allowlisted:
- privileged containers
- host network / host PID / host IPC
- device passthrough
- bind mounts to /, /proc, /sys, /var/run, or the Docker socket
- running as root unless explicitly allowed
- cap_add or extra capabilities unless explicitly allowed
- cross-project network attachments unless explicitly allowlisted

## Local Control Surfaces
- CLI requires OS-level permission (root or agent user).
- Unix socket requires root + agent group perms and peer-cred validation.
- HTTPS control server disabled by default; if enabled:
  - loopback bind by default
  - mTLS + client-cert allowlist
  - rate limiting and audit logging
- No unauthenticated endpoints.
- No filesystem browsing or host file manipulation endpoints.

## SSH Push Hardening (if enabled)
- Pubkey auth only; disable password auth.
- Dedicated per-host SSH keys.
- authorized_keys with forced command to invoke agent CLI.
- Disable port forwarding, agent forwarding, and PTY for push key.
- Store SSH keys in root-only directory (0600) and protect authorized_keys.
- Prefer ED25519 keys and strict .ssh permissions (0700 for .ssh, 0600 for keys).
- If SSHD is configured, prefer `PermitRootLogin prohibit-password`.

## Secrets Handling
- Secrets are encrypted to the agent public key.
- Decrypt in memory only.
- If temp files are required (compose):
  - place in /run/zeroscale-agent/tmp (tmpfs)
  - 0600 perms
  - delete immediately after use
  - cleanup on crash/restart

## Logging and Audit
- Audit every command and state change with envelope metadata.
- Never log plaintext secrets.
- Rate-limit logs to prevent log flooding.

## Update Security
- Update manifest is signed with a dedicated update key.
- Verify manifest signature before download.
- Verify checksum/digest before apply.
- Atomic swap and rollback on failure.
- Updates are opt-in per agent and canary-based.
- Rollback criteria: failed health check or repeated crash within window.
- Refuse version downgrades unless explicitly allowed in the manifest.

## Hardening Defaults
- Dedicated system user for agent.
- Minimal writable dirs: /var/lib/zeroscale-agent, /run/zeroscale-agent.
- Read-only FS where possible.
- Drop Linux capabilities if containerized.
- Disable core dumps.

## Build/Deploy Separation (if builds are introduced)
- Build artifacts should be produced on an external build server.
- Deployment nodes remain pull-only with scoped registry credentials.

## Validation and Testing
- Fuzz envelope parsing and compose spec validation.
- Integration tests for replay protection and signature verification.
- Negative tests for unsafe container configs.

## Policy Evaluation (agent-side)
- Agent loads a local policy file with explicit allowlists.
- Server may request additional allowlist entries, but only within
  the bounds of local policy (deny takes precedence).
- Policy changes are auditable and require operator approval.
- Default policy path: /etc/zeroscale/policy.json (root:agent, 0640).

### Policy File (example)
```json
{
  "version": 1,
  "allow": {
    "privileged": false,
    "host_network": false,
    "host_pid": false,
    "host_ipc": false,
    "run_as_root": false,
    "capabilities": [],
    "device_paths": [],
    "bind_mounts": {
      "allowed_paths": ["/srv/data", "/var/lib/app"],
      "deny_paths": ["/", "/proc", "/sys", "/var/run", "/var/run/docker.sock"]
    }
  },
  "limits": {
    "max_env_vars": 100,
    "max_mounts": 16,
    "max_ports": 20
  }
}
```

### Operator Approval Flow (minimal)
1. Operator edits local policy file on host.
2. Agent detects change and requires a local CLI confirmation:
   `zeroscale-agent policy apply --file /etc/zeroscale/policy.json`
3. Agent logs the policy checksum and effective allowlist.

## Standards Mapping (pragmatic)

### CIS Docker Benchmark (selected)
- Deny privileged containers, host network/PID/IPC, and dangerous mounts.
- Require explicit allowlists for capabilities and root user.
- Avoid exposing the Docker socket to containers.

### CIS Linux Benchmark (selected)
- Dedicated system user for agent.
- Minimize writable directories and enforce strict permissions.
- Disable core dumps and harden systemd service settings.

### NIST SP 800-190 (Container Security)
- Strong image provenance (signed updates).
- Least privilege on containers and runtime configs.
- Separation of duties between control plane and agent.

### NIST SP 800-63 (Digital Identity)
- mTLS with strong client auth for agent identity.
- Secure enrollment via signed join token.
- Short-lived certs and rotation.

### TLS Best Practices (IETF)
- TLS 1.2+ only, prefer TLS 1.3.
- Disable weak ciphers, enforce cert validation and pinning.

### SLSA / Supply Chain
- Signed update manifests and artifacts.
- Immutable versioning and canary rollout.

### OpenSSF Scorecard (project hygiene)
- Signed releases and dependency hygiene.
- CI policy gates for security checks.

### SOC 2 / ISO 27001 (controls alignment)
- Audit logging for command execution.
- Change management via signed envelopes.
- Access controls and least privilege policy.

## Kubernetes-inspired Security Patterns
- These are minimal, conceptual patterns only. We are not adopting any
  Kubernetes components or APIs. The goal is to keep attack surface minimal.
- Bootstrap token + CSR enrollment (kubelet TLS bootstrapping model).
- Node-scoped authorization (kubelet can only access its own resources).
- Enforce admission-like restrictions on agent actions (deny-by-default).
- Disable unauthenticated read-only endpoints (analogous to kubelet read-only port).
- Avoid "AlwaysAllow" authz; require explicit authn/authz for all endpoints.
