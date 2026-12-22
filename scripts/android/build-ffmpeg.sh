#!/usr/bin/env bash
# Builds LGPL FFmpeg static libraries for Android arm64-v8a, with MediaCodec for hardware video,
# dav1d for AV1 and LAME for MP3.
set -euo pipefail
cd "$(dirname "$0")/../.."

VERSION=8.1.3
SHA256=7138d28c96d9d3e3af4ee3d8cad72741f8ffb40da90c1112235dea3ecd3178a3
API=26
ROOT="$HOME/.cache/nuzky/deps/ffmpeg-android-$VERSION-dav1d-lame"
ARCHIVE="$ROOT/ffmpeg-$VERSION.tar.xz"
PREFIX="$ROOT/arm64-v8a"
WORK="$ROOT/build/arm64-v8a"
NDK="${ANDROID_NDK_HOME:-$HOME/Library/Android/sdk/ndk/27.1.12297006}"
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/darwin-x86_64"
JOBS="$(sysctl -n hw.ncpu)"

mkdir -p "$ROOT/build"
if [ ! -f "$ARCHIVE" ]; then
  curl --fail --location --connect-timeout 15 --max-time 120 --retry 2 \
    "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz" --output "$ARCHIVE.part"
  echo "$SHA256  $ARCHIVE.part" | shasum -a 256 --check
  mv "$ARCHIVE.part" "$ARCHIVE"
fi
echo "$SHA256  $ARCHIVE" | shasum -a 256 --check

if [ -f "$PREFIX/lib/libavcodec.a" ]; then
  echo "Skipping arm64-v8a: lib/libavcodec.a already exists"
else
  START="$(date +%s)"
  rm -rf "$WORK"
  mkdir -p "$WORK"
  tar -xf "$ARCHIVE" -C "$WORK" --strip-components=1
  bash scripts/build-dav1d.sh "$PREFIX" android "$TOOLCHAIN/bin/llvm-ar" "$TOOLCHAIN/bin/llvm-strip" \
    "$TOOLCHAIN/bin/aarch64-linux-android$API-clang"
  bash scripts/build-lame.sh "$PREFIX" aarch64-linux-android "$TOOLCHAIN/bin/llvm-ar" "$TOOLCHAIN/bin/llvm-ranlib" \
    "$TOOLCHAIN/bin/aarch64-linux-android$API-clang"
  (
    cd "$WORK"
    PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig" ./configure \
      --prefix="$PREFIX" \
      --target-os=android --arch=aarch64 --enable-cross-compile \
      --cc="$TOOLCHAIN/bin/aarch64-linux-android$API-clang" \
      --ar="$TOOLCHAIN/bin/llvm-ar" \
      --ranlib="$TOOLCHAIN/bin/llvm-ranlib" \
      --nm="$TOOLCHAIN/bin/llvm-nm" \
      --strip="$TOOLCHAIN/bin/llvm-strip" \
      --sysroot="$TOOLCHAIN/sysroot" \
      --extra-cflags="-I$PREFIX/include" --extra-ldflags="-L$PREFIX/lib" \
      --enable-static --disable-shared --enable-pic \
      --disable-gpl --disable-nonfree --disable-autodetect \
      --enable-libdav1d --enable-libmp3lame --pkg-config=pkg-config \
      --enable-jni --enable-mediacodec --enable-zlib \
      --disable-programs --disable-doc --disable-avdevice --disable-avfilter \
      --disable-network --disable-protocols --enable-protocol=file
    make -j"$JOBS"
    make install
  )
  mkdir -p "$PREFIX/licenses/ffmpeg"
  cp "$WORK/COPYING.LGPLv2.1" "$PREFIX/licenses/ffmpeg/"
  cp "$WORK/libavcodec/codec_list.c" "$PREFIX/"
  rm -rf "$WORK"
  echo "arm64-v8a built in $(( $(date +%s) - START )) seconds"
fi

grep -E 'ff_(h264|hevc)(_mediacodec)?_(decoder|encoder)|ff_(aac|flac|libmp3lame)_encoder|ff_libdav1d_decoder' "$PREFIX/codec_list.c"
