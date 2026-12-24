#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")/.." && pwd)"
command -v xcodebuild >/dev/null || { echo "Full Xcode on macOS required" >&2; exit 2; }
test -f "$DIR/rust-core/build/RustifyCore.xcframework/Info.plist" || { echo "First run bash ios/rust-core/build-xcframework.sh" >&2; exit 2; }
mkdir -p "$DIR/build"
OUT="$(mktemp -d "$DIR/build/test-XXXXXXXX")"
PROJECT=(-project "$DIR/RustifyIOS.xcodeproj" -scheme RustifyIOS)
xcodebuild "${PROJECT[@]}" -showdestinations >"$OUT/destinations.txt"
if [ -n "${SIMULATOR_UDID:-}" ]; then
  UDID="$SIMULATOR_UDID"
else
  UDID="$(python3 "$DIR/scripts/choose-simulator.py" "$(uname -m)" <"$OUT/destinations.txt")" || {
    cat "$OUT/destinations.txt" >&2; echo "Install an iOS Simulator in Xcode > Settings > Components." >&2; exit 2;
  }
fi
printf 'Using iPhone Simulator %s\n' "$UDID"
xcrun simctl bootstatus "$UDID" -b
xcodebuild "${PROJECT[@]}" -configuration Debug \
  -destination "platform=iOS Simulator,id=$UDID" -destination-timeout 120 \
  -derivedDataPath "$DIR/build/DerivedData" -resultBundlePath "$OUT/Rustify.xcresult" \
  -maximum-concurrent-test-simulator-destinations 1 -parallel-testing-enabled NO \
  test | tee "$OUT/xcodebuild-test.log"
echo "Native XCTest results: $OUT/Rustify.xcresult"
