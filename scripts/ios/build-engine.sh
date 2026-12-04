#!/usr/bin/env bash
# Builds the engine for the phone app as NuzkyEngine.xcframework; ONLY=ios-arm64-simulator builds one slice.
set -euo pipefail
cd "$(dirname "$0")/../.."
FFMPEG="$HOME/.cache/nuzky/deps/ffmpeg-ios-8.1.3"
OUT=mobile/modules/nuzky-engine/ios/NuzkyEngine.xcframework
[ -d "$FFMPEG/ios-arm64" ] || bash scripts/ios/build-ffmpeg.sh

libraries=()
for pair in aarch64-apple-ios:ios-arm64 aarch64-apple-ios-sim:ios-arm64-simulator; do
  target=${pair%%:*}
  slice=${pair#*:}
  if [ -n "${ONLY:-}" ] && [ "$ONLY" != "$slice" ]; then
    continue
  fi
  FFMPEG_DIR="$FFMPEG/$slice" PKG_CONFIG_ALLOW_CROSS=1 IPHONEOS_DEPLOYMENT_TARGET=17.0 \
    env -u SDKROOT cargo build --release --target "$target" -p nuzky-mobile
  dir="target/$target/release/xcframework"
  mkdir -p "$dir"
  libtool -static -o "$dir/libnuzky.a" "target/$target/release/libnuzky_mobile.a" \
    "$FFMPEG/$slice"/lib/lib{avcodec,avformat,avutil,swresample,swscale}.a
  libraries+=(-library "$dir/libnuzky.a")
done
rm -rf "$OUT"
xcodebuild -create-xcframework "${libraries[@]}" -output "$OUT"
