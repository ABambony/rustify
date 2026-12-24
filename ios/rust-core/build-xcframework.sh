#!/usr/bin/env bash
# Build an iPhone arm64 + universal Simulator static XCFramework. No downloads:
# install the Rust targets in README.md and choose a full Xcode first.
set -euo pipefail
if [ "$(uname -s)" != Darwin ]; then
  echo "Building an XCFramework needs macOS with Xcode. Use test.sh for host tests." >&2
  exit 2
fi
for tool in cargo xcrun xcodebuild; do
  command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 2; }
done
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here"
out="$here/build"
mkdir -p "$out"
work="$(mktemp -d "$out/staging.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/device" "$work/simulator"
export CARGO_TARGET_DIR="$out/cargo"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.0}"
build() {
  local sdk="$1" target="$2" sdk_path
  sdk_path="$(xcrun --sdk "$sdk" --show-sdk-path)"
  SDKROOT="$sdk_path" cargo build --manifest-path "$here/Cargo.toml" \
    --target "$target" --release --locked --offline
}
build iphoneos aarch64-apple-ios
build iphonesimulator aarch64-apple-ios-sim
build iphonesimulator x86_64-apple-ios
cp "$CARGO_TARGET_DIR/aarch64-apple-ios/release/librustify_ios_core.a" "$work/device/libRustifyCore.a"
xcrun lipo -create \
  "$CARGO_TARGET_DIR/aarch64-apple-ios-sim/release/librustify_ios_core.a" \
  "$CARGO_TARGET_DIR/x86_64-apple-ios/release/librustify_ios_core.a" \
  -output "$work/simulator/libRustifyCore.a"
xcrun lipo -verify_arch arm64 "$work/device/libRustifyCore.a"
xcrun lipo -verify_arch arm64 x86_64 "$work/simulator/libRustifyCore.a"
xcodebuild -create-xcframework \
  -library "$work/device/libRustifyCore.a" -headers "$here/include" \
  -library "$work/simulator/libRustifyCore.a" -headers "$here/include" \
  -output "$work/RustifyCore.xcframework"
test -f "$work/RustifyCore.xcframework/Info.plist"
if [ -e "$out/RustifyCore.xcframework" ]; then
  mv "$out/RustifyCore.xcframework" "$work/previous.xcframework"
fi
mv "$work/RustifyCore.xcframework" "$out/RustifyCore.xcframework"
echo "Built $out/RustifyCore.xcframework"
