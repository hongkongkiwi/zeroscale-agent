# IoT Build Flags (Rust)

## Cargo.toml (release profile)
```toml
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = "symbols"
```

## .cargo/config.toml (musl targets)
```toml
[build]
target = "aarch64-unknown-linux-musl"

[target.aarch64-unknown-linux-musl]
rustflags = ["-C", "link-arg=-s"]
```

## Notes
- Use x86_64-unknown-linux-musl for x86 IoT devices.
- Prefer rustls over OpenSSL to reduce dependency footprint.
