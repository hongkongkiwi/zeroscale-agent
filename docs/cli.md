# Zeroscale Agent CLI

## Commands
- `run` — start the agent service.
- `policy-apply --file <path>` — apply local policy (writes checksum to state).
- `control --envelope <json>` — verify and apply a control envelope.
- `enroll --token <json> [--out-dir <path>]` — verify a join token, generate CSR + key, and store enrollment state.
- `drain-outbox [--delete]` — build batch preview, optionally delete queued files.
- `drain-outbox-delete` — alias for `drain-outbox --delete`.
- `lint-outbox` — validate queued payloads against schemas.
- `outbox-stats` — show queued count + bytes.
- `emit-update-status --status <value> [--message <text>]` — enqueue update status.
- `verify-update --file <path>` — verify update manifest signature and enqueue status.
- `stage-update --file <path>` — download + verify update artifact (tarball only).
- `apply-update --file <path>` — apply staged tarball update (restart required).
