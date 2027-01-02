#!/usr/bin/env bash
# Builds the engine for the phone app as libnuzky.so for Android arm64-v8a, with the shared libraries it needs.
set -euo pipefail
cd "$(dirname "$0")/../.."
API=26
SDK="$HOME/Library/Android/sdk"
NDK="${ANDROID_NDK_HOME:-$SDK/ndk/27.1.12297006}"
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/darwin-x86_64"
FFMPEG="$HOME/.cache/nuzky/deps/ffmpeg-android-8.1.3-dav1d-lame-p010-both/arm64-v8a"
MODULE=mobile/modules/nuzky-engine/android
OUT="$MODULE/src/main/jniLibs/arm64-v8a"
[ -f "$FFMPEG/lib/libavcodec.a" ] || bash scripts/android/build-ffmpeg.sh
# Microsoft's ONNX Runtime for Android is a shared library; the engine links it and the app ships it beside the engine.
ORT=$(node scripts/fetch-onnxruntime.mjs android)

export CC_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android$API-clang"
export CXX_aarch64_linux_android="$TOOLCHAIN/bin/aarch64-linux-android$API-clang++"
export AR_aarch64_linux_android="$TOOLCHAIN/bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=$TOOLCHAIN/sysroot"
# whisper.cpp builds with CMake's own Android support; whisper-rs-sys hands it every CMAKE_ variable.
export CMAKE_ANDROID_NDK="$NDK" CMAKE_ANDROID_ARCH_ABI=arm64-v8a CMAKE_SYSTEM_VERSION=$API
export PATH="$SDK/cmake/3.22.1/bin:$PATH"
# whisper-rs-sys links ggml-blas whenever the build runs on a Mac, but ggml builds no BLAS for Android; an empty
# archive stands in for it.
STUB=target/aarch64-linux-android/ggml-blas-stub
mkdir -p "$STUB"
"$AR_aarch64_linux_android" rc "$STUB/libggml-blas.a"

# FFmpeg's MediaCodec code calls libmediandk, which ffmpeg-sys-next does not link; --no-undefined keeps a library
# missing here from failing only when the phone loads the engine. Google Play needs 16 KB pages.
FFMPEG_DIR="$FFMPEG" ORT_LIB_PATH="$(dirname "$ORT")" ORT_PREFER_DYNAMIC_LINK=1 RUSTFLAGS="-L native=$PWD/$STUB" \
  env -u SDKROOT cargo rustc --release --target aarch64-linux-android -p nuzky-mobile --crate-type cdylib -- \
  -l z -l mediandk -L native="$FFMPEG/lib" -l static=dav1d -l static=mp3lame -C link-arg=-Wl,--no-undefined -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-soname,libnuzky.so

mkdir -p "$OUT"
cp target/aarch64-linux-android/release/libnuzky_mobile.so "$OUT/libnuzky.so"
cp "$TOOLCHAIN/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" "$ORT" "$OUT/"
# The licences of the libraries in the engine, which the app carries as the desktop's installers do.
LICENSES="$MODULE/src/main/assets/licenses"
rm -rf "$LICENSES"
mkdir -p "$LICENSES/onnxruntime"
cp "$(dirname "$ORT")/LICENSE" "$(dirname "$ORT")/ThirdPartyNotices.txt" "$LICENSES/onnxruntime/"
cp -R "$FFMPEG/licenses/" "$LICENSES/"
# What Settings, Licences shows, from what this build was made of.
node scripts/mobile-licences.mjs
