# Zeroscale Agent IoT Profile (v1)

This profile keeps the same protocol and security model but reduces footprint
and limits risk on constrained devices.

## Build Flags (Rust)
- See docs/build_flags.md for recommended Cargo settings.

## Feature Defaults
- HTTPS control server: disabled
- Reverse tunnel: disabled
- Exec/log streaming: disabled unless explicitly enabled
- Status update batching: enabled

## Connectivity Defaults
- Poll/heartbeat interval: 60s (configurable)
- Exponential backoff on reconnect (max 5m)
- Offline queue for status updates (bounded)

## Policy Defaults (stricter)
- Max containers per agent: 10
- Max mounts: 8
- Max ports: 10
- No host network/PID/IPC
- No privileged containers
- No device passthrough
- No bind mounts outside /srv/data

## Storage Defaults
- State: /var/lib/zeroscale-agent (minimal)
- Secrets temp: /run/zeroscale-agent/tmp (tmpfs)
- Crash cleanup on boot

## System Integration
- Prefer systemd if available; fallback to simple init script.
- Run as dedicated system user.

## Example Config
- See docs/iot_config_example.json for a minimal device config.
