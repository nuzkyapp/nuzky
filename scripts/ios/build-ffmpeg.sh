#!/usr/bin/env bash
# Builds LGPL FFmpeg static libraries for iOS devices and arm64 simulators.
set -euo pipefail

VERSION=8.1.3
SHA256=7138d28c96d9d3e3af4ee3d8cad72741f8ffb40da90c1112235dea3ecd3178a3
ROOT="$HOME/.cache/nuzky/deps/ffmpeg-ios-$VERSION"
ARCHIVE="$ROOT/ffmpeg-$VERSION.tar.xz"
JOBS="$(sysctl -n hw.ncpu)"

mkdir -p "$ROOT/build"
if [ ! -f "$ARCHIVE" ]; then
  curl --fail --location --connect-timeout 15 --max-time 120 --retry 2 \
    "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz" --output "$ARCHIVE.part"
  echo "$SHA256  $ARCHIVE.part" | shasum -a 256 --check
  mv "$ARCHIVE.part" "$ARCHIVE"
fi
echo "$SHA256  $ARCHIVE" | shasum -a 256 --check

for SLICE in ios-arm64 ios-arm64-simulator; do
  PREFIX="$ROOT/$SLICE"
  WORK="$ROOT/build/$SLICE"
  if [ -f "$PREFIX/lib/libavcodec.a" ]; then
    echo "Skipping $SLICE: lib/libavcodec.a already exists"
    continue
  fi
  SDK=iphoneos
  TARGET=arm64-apple-ios17.0
  if [ "$SLICE" = ios-arm64-simulator ]; then
    SDK=iphonesimulator
    TARGET=arm64-apple-ios17.0-simulator
  fi
  SYSROOT="$(xcrun --sdk "$SDK" --show-sdk-path)"
  START="$(date +%s)"
  rm -rf "$WORK"
  mkdir -p "$WORK"
  tar -xf "$ARCHIVE" -C "$WORK" --strip-components=1
  (
    cd "$WORK"
    ./configure \
      --prefix="$PREFIX" \
      --target-os=darwin --arch=arm64 --enable-cross-compile \
      --cc="$(xcrun --sdk "$SDK" --find clang)" \
      --ar="$(xcrun --sdk "$SDK" --find ar)" \
      --ranlib="$(xcrun --sdk "$SDK" --find ranlib)" \
      --sysroot="$SYSROOT" \
      --extra-cflags="-target $TARGET" \
      --extra-ldflags="-target $TARGET" \
      --enable-static --disable-shared --enable-pic \
      --disable-gpl --disable-nonfree --disable-autodetect \
      --enable-videotoolbox --enable-audiotoolbox --enable-zlib \
      --disable-programs --disable-doc --disable-avdevice --disable-avfilter \
      --disable-network --disable-protocols --enable-protocol=file
    make -j"$JOBS"
    make install
  )
  echo "$SLICE built in $(( $(date +%s) - START )) seconds"
done

for SLICE in ios-arm64 ios-arm64-simulator; do
  echo "=== $SLICE ==="
  xcrun lipo -info "$ROOT/$SLICE/lib/libavcodec.a"
  grep -E 'ff_(.*videotoolbox|aac)_encoder' "$ROOT/build/$SLICE/libavcodec/codec_list.c"
done
