#!/usr/bin/env bash
# Builds LGPL FFmpeg static libraries, with dav1d for AV1 and LAME for MP3, for iOS devices and arm64 simulators.
set -euo pipefail
cd "$(dirname "$0")/../.."

VERSION=8.1.3
SHA256=7138d28c96d9d3e3af4ee3d8cad72741f8ffb40da90c1112235dea3ecd3178a3
ROOT="$HOME/.cache/nuzky/deps/ffmpeg-ios-$VERSION-dav1d-lame"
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
  find_tool() { xcrun --sdk "$SDK" --find "$1"; }
  bash scripts/build-dav1d.sh "$PREFIX" darwin "$(find_tool ar)" "$(find_tool strip)" \
    "$(find_tool clang)" -target "$TARGET" -isysroot "$SYSROOT"
  bash scripts/build-lame.sh "$PREFIX" aarch64-apple-darwin "$(find_tool ar)" "$(find_tool ranlib)" \
    "$(find_tool clang)" -target "$TARGET" -isysroot "$SYSROOT"
  (
    cd "$WORK"
    PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig" ./configure \
      --prefix="$PREFIX" \
      --target-os=darwin --arch=arm64 --enable-cross-compile \
      --cc="$(xcrun --sdk "$SDK" --find clang)" \
      --ar="$(xcrun --sdk "$SDK" --find ar)" \
      --ranlib="$(xcrun --sdk "$SDK" --find ranlib)" \
      --sysroot="$SYSROOT" \
      --extra-cflags="-target $TARGET -I$PREFIX/include" \
      --extra-ldflags="-target $TARGET -L$PREFIX/lib" \
      --enable-static --disable-shared --enable-pic \
      --disable-gpl --disable-nonfree --disable-autodetect \
      --enable-libdav1d --enable-libmp3lame --pkg-config=pkg-config \
      --enable-videotoolbox --enable-audiotoolbox --enable-zlib \
      --disable-programs --disable-doc --disable-avdevice --disable-avfilter \
      --disable-network --disable-protocols --enable-protocol=file
    make -j"$JOBS"
    make install
  )
  mkdir -p "$PREFIX/licenses/ffmpeg"
  cp "$WORK/COPYING.LGPLv2.1" "$PREFIX/licenses/ffmpeg/"
  cp "$WORK/libavcodec/codec_list.c" "$PREFIX/"
  rm -rf "$WORK"
  echo "$SLICE built in $(( $(date +%s) - START )) seconds"
done

for SLICE in ios-arm64 ios-arm64-simulator; do
  echo "=== $SLICE ==="
  xcrun lipo -info "$ROOT/$SLICE/lib/libavcodec.a"
  grep -E 'ff_(.*videotoolbox|aac|flac|libmp3lame)_encoder|ff_libdav1d_decoder' "$ROOT/$SLICE/codec_list.c"
done
