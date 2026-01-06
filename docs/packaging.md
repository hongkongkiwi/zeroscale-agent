# Packaging and Install Artifacts

We support four installation methods:
- tarball (static binary)
- deb/rpm packages
- apk package (Alpine)
- docker image

## Requirements
- Rust toolchain (cargo)
- For deb/rpm: `fpm` (gem install fpm)
- For docker image: Docker

## Make Targets
- `make release` (builds a static musl binary for host arch)
- `make release-x86_64`
- `make release-aarch64`
- `make release-armv7`

## Tarball
```bash
VERSION=0.1.0 BIN_NAME=zeroscale-agent TARGET=x86_64-unknown-linux-musl \
  bash scripts/package_tarball.sh
```

## Debian Package
```bash
VERSION=0.1.0 BIN_NAME=zeroscale-agent TARGET=x86_64-unknown-linux-musl \
  bash scripts/package_deb.sh
```

## RPM Package
```bash
VERSION=0.1.0 BIN_NAME=zeroscale-agent TARGET=x86_64-unknown-linux-musl \
  bash scripts/package_rpm.sh
```

## Alpine APK Package
```bash
VERSION=0.1.0 BIN_NAME=zeroscale-agent TARGET=x86_64-unknown-linux-musl \
  bash scripts/package_apk.sh
```

## Docker Image
```bash
IMAGE_TAG=zeroscale-agent:0.1.0 TARGET=x86_64-unknown-linux-musl \
  bash scripts/build_docker_image.sh
```

## Output
- Tarball: `dist/*.tar.gz`
- Packages: `dist/*.deb` or `dist/*.rpm`
- Packages: `dist/*.apk`
- Docker image: local tag `IMAGE_TAG` (release workflow publishes multi-arch to GHCR)
- Release workflow generates `SHA256SUMS` and optional `SHA256SUMS.asc`

## Release Signing (GitHub Actions)
Set the following repo secrets to enable signing:
- `GPG_PRIVATE_KEY` (base64-encoded private key)
- `GPG_PASSPHRASE`
- `GPG_KEY_ID` (required for native signing)
- `APK_SIGN_PRIVATE_KEY` (base64-encoded, optional)
- `APK_SIGN_PUB_KEY` (base64-encoded, optional)

Signing behavior:
- `SHA256SUMS.asc` is generated.
- Detached signatures are generated for `*.deb`, `*.rpm`, `*.apk`, `*.tar.gz`,
  and `docker-image.txt` when present.
- Native signing (optional):
  - `dpkg-sig` is used for `.deb` if GPG secrets are set.
  - `rpmsign` is used for `.rpm` if GPG secrets are set.
  - `abuild-sign` is used for `.apk` if APK signing keys are set.

## Key Generation (examples)

### GPG (deb/rpm + checksums)
```bash
gpg --batch --full-generate-key
gpg --list-secret-keys --keyid-format=long
gpg --export-secret-keys <KEY_ID> | base64 -w0 > gpg_private_key.b64
```

### Alpine APK signing keys
```bash
openssl genrsa -out apk_signing_key.rsa 2048
openssl rsa -in apk_signing_key.rsa -pubout -out apk_signing_key.rsa.pub
base64 -w0 apk_signing_key.rsa > apk_signing_key.rsa.b64
base64 -w0 apk_signing_key.rsa.pub > apk_signing_key.rsa.pub.b64
```
