#!/usr/bin/env bash
# Measures the engine on a connected iPhone, apart from an installed Nuzky: builds scripts/ios/bench into an app of its
# own, copies projects and the media and models they use, and prints for each call how long it took and how much of the
# processor and the graphics chip. Build the engine first: ONLY=ios-arm64 bash scripts/ios/build-engine.sh.
#
#     PROFILE=<development .mobileprovision> bash scripts/ios/bench.sh <device UDID> <calls file> [folder to copy]
#
# ENGINE names another build of the engine's library, to compare two. The folder is copied into the app's own once: `in/` holds projects whose paths start with $DOCS, `media/` what they
# use and `nuzky/models/` the models. `calls` are lines as crates/mobile/examples/drive.rs reads them (Bench.swift).
set -euo pipefail
cd "$(dirname "$0")/../.."
device=$1 calls=$2 folder=${3:-}
: "${PROFILE:?PROFILE names a development provisioning profile that has the device}"
app=target/ios-bench/Bench.app
mkdir -p "$app"
security cms -D -i "$PROFILE" -o target/ios-bench/profile.plist
plutil -extract Entitlements xml1 -o target/ios-bench/entitlements.plist target/ios-bench/profile.plist
id=$(plutil -extract Entitlements.application-identifier raw target/ios-bench/profile.plist)
team=${id%%.*} id=${id#*.}
[ "$id" != '*' ] || id=app.nuzky.bench
plutil -replace application-identifier -string "$team.$id" target/ios-bench/entitlements.plist
cat >"$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$id</string><key>CFBundleExecutable</key><string>Bench</string>
<key>CFBundleName</key><string>Nuzky bench</string><key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>1</string><key>CFBundleVersion</key><string>1</string>
<key>MinimumOSVersion</key><string>17.0</string><key>LSRequiresIPhoneOS</key><true/>
<key>UILaunchScreen</key><dict/>
<key>UIApplicationSceneManifest</key><dict><key>UIApplicationSupportsMultipleScenes</key><false/></dict><key>UIFileSharingEnabled</key><true/>
<key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array><key>UIDeviceFamily</key><array><integer>1</integer></array>
</dict></plist>
PLIST
frameworks=()
for name in VideoToolbox AudioToolbox CoreMedia CoreVideo Metal MetalKit QuartzCore Accelerate AVFAudio CoreAudio Security \
  CoreGraphics AuthenticationServices BackgroundTasks CoreML UIKit AVFoundation; do
  frameworks+=(-framework "$name")
done
xcrun -sdk iphoneos swiftc -O -parse-as-library -target arm64-apple-ios17.0 \
  -import-objc-header mobile/modules/nuzky-engine/ios/nuzky.h scripts/ios/bench/Bench.swift \
  "${ENGINE:-target/aarch64-apple-ios/release/xcframework/libnuzky.a}" "${frameworks[@]}" -lc++ -lz -liconv -o "$app/Bench"
cp "$PROFILE" "$app/embedded.mobileprovision"
codesign --force --sign "${IDENTITY:-Apple Development}" --entitlements target/ios-bench/entitlements.plist "$app"
xcrun devicectl device install app --device "$device" "$app" --quiet
copy() {
  xcrun devicectl device copy to --device "$device" --domain-type appDataContainer --domain-identifier "$id" --quiet \
    --source "$1" --destination "$2"
}
[ -z "$folder" ] || for part in "$folder"/*; do copy "$part" "Documents/$(basename "$part")"; done
copy "$calls" Documents/calls.txt
xcrun devicectl device process launch --device "$device" --terminate-existing --console "$id"
