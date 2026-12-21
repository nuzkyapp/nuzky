#!/usr/bin/env bash
# Builds the engine for the phone app as NuzkyEngine.xcframework; ONLY=ios-arm64-simulator builds one slice.
set -euo pipefail
cd "$(dirname "$0")/../.."
FFMPEG="$HOME/.cache/nuzky/deps/ffmpeg-ios-8.1.3"
OUT=mobile/modules/nuzky-engine/ios/NuzkyEngine.xcframework
[ -d "$FFMPEG/ios-arm64" ] || bash scripts/ios/build-ffmpeg.sh
# Microsoft's ONNX Runtime for iOS is a static library; it goes into the engine's library as FFmpeg does.
ORT=$(node scripts/fetch-onnxruntime.mjs ios)

libraries=()
for pair in aarch64-apple-ios:ios-arm64:ios-arm64 aarch64-apple-ios-sim:ios-arm64-simulator:ios-arm64_x86_64-simulator; do
  IFS=: read -r target slice ort_slice <<<"$pair"
  if [ -n "${ONLY:-}" ] && [ "$ONLY" != "$slice" ]; then
    continue
  fi
  FFMPEG_DIR="$FFMPEG/$slice" ORT_IOS_XCFWK_LOCATION="$ORT" PKG_CONFIG_ALLOW_CROSS=1 IPHONEOS_DEPLOYMENT_TARGET=17.0 \
    env -u SDKROOT cargo build --release --target "$target" -p nuzky-mobile
  dir="target/$target/release/xcframework"
  mkdir -p "$dir"
  lipo -thin arm64 "$ORT/$ort_slice/onnxruntime.framework/onnxruntime" -output "$dir/libonnxruntime.a"
  libtool -static -o "$dir/libnuzky.a" "target/$target/release/libnuzky_mobile.a" "$dir/libonnxruntime.a" \
    "$FFMPEG/$slice"/lib/lib{avcodec,avformat,avutil,swresample,swscale}.a
  libraries+=(-library "$dir/libnuzky.a")
done
rm -rf "$OUT"
xcodebuild -create-xcframework "${libraries[@]}" -output "$OUT"
# ONNX Runtime's licence and notices, which the app carries as the desktop's installers do.
LICENSES=mobile/modules/nuzky-engine/ios/licenses/onnxruntime
mkdir -p "$LICENSES"
cp "$ORT/../LICENSE" "$ORT/../ThirdPartyNotices.txt" "$LICENSES/"
# What Settings, Licences shows, from what this build was made of.
node scripts/mobile-licences.mjs
