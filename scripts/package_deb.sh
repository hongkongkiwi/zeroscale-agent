#!/usr/bin/env bash
set -euo pipefail

BIN_NAME=${BIN_NAME:-zeroscale-agent}
VERSION=${VERSION:-$(git describe --tags --dirty --always 2>/dev/null || echo 0.0.0)}
TARGET=${TARGET:-}

if ! command -v fpm >/dev/null 2>&1; then
  echo "fpm is required (gem install fpm)" >&2
  exit 1
fi

if [[ -z "${TARGET}" ]]; then
  arch=$(uname -m)
  case "${arch}" in
    x86_64) TARGET=x86_64-unknown-linux-musl ;;
    aarch64|arm64) TARGET=aarch64-unknown-linux-musl ;;
    armv7l|armv7) TARGET=armv7-unknown-linux-musleabihf ;;
    *) echo "Unsupported arch ${arch}. Set TARGET=..." >&2; exit 1 ;;
  esac
fi

make release TARGET="${TARGET}"

BIN_PATH="target/${TARGET}/release/${BIN_NAME}"
if [[ ! -f "${BIN_PATH}" ]]; then
  echo "Binary not found at ${BIN_PATH}" >&2
  exit 1
fi

case "${TARGET}" in
  x86_64-unknown-linux-musl) DEB_ARCH=amd64 ;;
  aarch64-unknown-linux-musl) DEB_ARCH=arm64 ;;
  armv7-unknown-linux-musleabihf) DEB_ARCH=armhf ;;
  *) echo "Unsupported TARGET ${TARGET} for deb" >&2; exit 1 ;;
 esac

fpm -s dir -t deb \
  -n "${BIN_NAME}" \
  -v "${VERSION}" \
  -a "${DEB_ARCH}" \
  --prefix /usr/local/bin \
  "${BIN_PATH}"

mkdir -p dist
mv ./*.deb dist/ || true

echo "Created deb in dist/"
