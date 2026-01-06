.PHONY: build test lint release release-x86_64 release-aarch64 release-armv7 package-tarball package-deb package-rpm package-apk docker-image

UNAME_M := $(shell uname -m)
ifeq ($(UNAME_M),x86_64)
TARGET ?= x86_64-unknown-linux-musl
else ifeq ($(UNAME_M),aarch64)
TARGET ?= aarch64-unknown-linux-musl
else ifeq ($(UNAME_M),arm64)
TARGET ?= aarch64-unknown-linux-musl
else
$(error Unsupported arch "$(UNAME_M)". Set TARGET=... explicitly.)
endif

build:
	cargo build

test:
	cargo test

lint:
	cargo fmt --check
	cargo clippy -- -D warnings

release:
	CARGO_PROFILE_RELEASE_OPT_LEVEL=z \
	CARGO_PROFILE_RELEASE_LTO=true \
	CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
	CARGO_PROFILE_RELEASE_PANIC=abort \
	CARGO_PROFILE_RELEASE_STRIP=symbols \
	cargo build --release --target $(TARGET)

release-x86_64:
	$(MAKE) release TARGET=x86_64-unknown-linux-musl

release-aarch64:
	$(MAKE) release TARGET=aarch64-unknown-linux-musl

release-armv7:
	$(MAKE) release TARGET=armv7-unknown-linux-musleabihf

package-tarball:
	bash scripts/package_tarball.sh

package-deb:
	bash scripts/package_deb.sh

package-rpm:
	bash scripts/package_rpm.sh

package-apk:
	bash scripts/package_apk.sh

docker-image:
	bash scripts/build_docker_image.sh
