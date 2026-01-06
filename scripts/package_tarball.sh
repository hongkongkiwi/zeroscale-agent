#!/usr/bin/env bash
set -euo pipefail

BIN_NAME=${BIN_NAME:-zeroscale-agent}
VERSION=${VERSION:-$(git describe --tags --dirty --always 2>/dev/null || echo 0.0.0)}
TARGET=${TARGET:-}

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

OUT_DIR="dist/${BIN_NAME}-${VERSION}-${TARGET}"
rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}"
install -m 0755 "${BIN_PATH}" "${OUT_DIR}/${BIN_NAME}"

tar -czf "dist/${BIN_NAME}-${VERSION}-${TARGET}.tar.gz" -C dist "${BIN_NAME}-${VERSION}-${TARGET}"

echo "Created dist/${BIN_NAME}-${VERSION}-${TARGET}.tar.gz"
