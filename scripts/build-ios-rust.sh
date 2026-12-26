#!/bin/sh
set -eu

REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
if [ -x "$REPO_ROOT/../cargo/bin/cargo" ] && [ -d "$REPO_ROOT/../rustup" ]; then
  export CARGO_HOME="${CARGO_HOME:-$REPO_ROOT/../cargo}"
  export RUSTUP_HOME="${RUSTUP_HOME:-$REPO_ROOT/../rustup}"
  export PATH="$REPO_ROOT/../cargo/bin:$PATH"
fi
if [ -n "${CARGO_HOME:-}" ]; then
  export PATH="$CARGO_HOME/bin:$PATH"
fi

case "${PLATFORM_NAME:-iphoneos}" in
  iphoneos) RUST_TARGET=aarch64-apple-ios ;;
  iphonesimulator)
    SIM_ARCH="${ARCHS:-${CURRENT_ARCH:-}}"
    case "$SIM_ARCH" in
      ""|undefined_arch) SIM_ARCH=$(uname -m) ;;
    esac
    case "$SIM_ARCH" in
      arm64) RUST_TARGET=aarch64-apple-ios-sim ;;
      x86_64) RUST_TARGET=x86_64-apple-ios ;;
      *) echo "Build a single simulator architecture: set ARCHS=arm64 or ARCHS=x86_64 (got '$SIM_ARCH')." >&2; exit 1 ;;
    esac ;;
  *) echo "Unsupported Apple platform: ${PLATFORM_NAME:-unset}" >&2; exit 1 ;;
esac

case "${CONFIGURATION:-Debug}" in
  Release) PROFILE=release; PROFILE_FLAG=--release ;;
  *) PROFILE=debug; PROFILE_FLAG= ;;
esac

if ! command -v cargo >/dev/null 2>&1; then
  echo "Install Rust with rustup before building Rustify for iOS." >&2
  exit 1
fi

cd "$REPO_ROOT"
cargo build --locked -p rustify-ios --target "$RUST_TARGET" $PROFILE_FLAG
cp "${CARGO_TARGET_DIR:-target}/$RUST_TARGET/$PROFILE/librustify_ios.a" "${BUILT_PRODUCTS_DIR:?}/librustify_ios.a"
