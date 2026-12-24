#!/usr/bin/env bash
# Unsigned arm64 device app; not directly installable until personally signed.
set -euo pipefail
DIR="$(cd "$(dirname "$0")/.." && pwd)"
command -v xcodebuild >/dev/null || { echo "Full Xcode on macOS required" >&2; exit 2; }
test -f "$DIR/rust-core/build/RustifyCore.xcframework/Info.plist" || { echo "First run bash ios/rust-core/build-xcframework.sh" >&2; exit 2; }
mkdir -p "$DIR/build"
WORK="$(mktemp -d "$DIR/build/package-XXXXXXXX")"
trap 'rm -rf "$WORK"' EXIT
xcodebuild -project "$DIR/RustifyIOS.xcodeproj" -scheme RustifyIOS \
  -configuration Release -destination 'generic/platform=iOS' -sdk iphoneos \
  -derivedDataPath "$DIR/build/DerivedDevice" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build | tee "$DIR/build/xcodebuild-device.log"
APP="$DIR/build/DerivedDevice/Build/Products/Release-iphoneos/RustifyIOS.app"
EXEC=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP/Info.plist")
test -f "$APP/$EXEC"
test -f "$APP/PrivacyInfo.xcprivacy"
test -f "$APP/LICENSE"
test -f "$APP/AppIcon-NOTICE.txt"
xcrun lipo "$APP/$EXEC" -verify_arch arm64
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleSupportedPlatforms:0' "$APP/Info.plist")" = iPhoneOS
xcrun vtool -show-build "$APP/$EXEC" >"$WORK/load-commands.txt"
grep -Eq 'platform[[:space:]]+IOS[[:space:]]*$' "$WORK/load-commands.txt"
mkdir "$WORK/Payload"
/usr/bin/ditto "$APP" "$WORK/Payload/RustifyIOS.app"
(cd "$WORK"; /usr/bin/ditto -c -k --norsrc --keepParent Payload Rustify-iOS-unsigned.ipa)
unzip -tq "$WORK/Rustify-iOS-unsigned.ipa"
mv -f "$WORK/Rustify-iOS-unsigned.ipa" "$DIR/build/Rustify-iOS-unsigned.ipa"
(cd "$DIR/build"; shasum -a 256 Rustify-iOS-unsigned.ipa >Rustify-iOS-unsigned.ipa.sha256)
echo "Unsigned device IPA: $DIR/build/Rustify-iOS-unsigned.ipa"
