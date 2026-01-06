#!/usr/bin/env bash
set -euo pipefail

BIN_NAME=${BIN_NAME:-zeroscale-agent}
VERSION=${VERSION:-$(git describe --tags --dirty --always 2>/dev/null || echo 0.0.0)}
IMAGE_TAG=${IMAGE_TAG:-${BIN_NAME}:${VERSION}}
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

docker build \
  --build-arg BIN_SRC="${BIN_PATH}" \
  -t "${IMAGE_TAG}" \
  -f Dockerfile .

echo "Built image ${IMAGE_TAG}"
