#!/usr/bin/env bash
# Builds dav1d, which decodes AV1, as a static library into the FFmpeg folder of a phone: its FFmpeg decodes AV1 only
# with hardware most phones lack. Called by build-ffmpeg.sh of each platform with the target's compiler:
#   build-dav1d.sh <prefix> <system> <ar> <strip> <compiler and its flags…>
set -euo pipefail
VERSION=1.5.5
SHA256=ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e
PREFIX="$1" SYSTEM="$2" AR="$3" STRIP="$4"
shift 4
ROOT="$HOME/.cache/nuzky/deps/dav1d-$VERSION"
ARCHIVE="$ROOT/dav1d-$VERSION.tar.xz"
WORK="$PREFIX.dav1d"

mkdir -p "$ROOT"
if [ ! -f "$ARCHIVE" ]; then
  curl --fail --location --connect-timeout 15 --max-time 120 --retry 2 \
    "https://downloads.videolan.org/pub/videolan/dav1d/$VERSION/dav1d-$VERSION.tar.xz" --output "$ARCHIVE.part"
  echo "$SHA256  $ARCHIVE.part" | shasum -a 256 --check
  mv "$ARCHIVE.part" "$ARCHIVE"
fi
echo "$SHA256  $ARCHIVE" | shasum -a 256 --check
# dav1d builds with Meson and Ninja, kept beside it instead of installed on the computer.
if [ ! -x "$ROOT/tools/bin/ninja" ]; then
  python3 -m venv "$ROOT/tools"
  "$ROOT/tools/bin/pip" install --quiet --disable-pip-version-check meson==1.13.0 ninja==1.13.2
fi
export PATH="$ROOT/tools/bin:$PATH"

rm -rf "$WORK"
mkdir -p "$WORK/source" "$PREFIX/licenses/dav1d"
tar -xf "$ARCHIVE" -C "$WORK/source" --strip-components=1
quoted() { printf "'%s', " "$@"; }
cat > "$WORK/cross.txt" <<CROSS
[binaries]
c = [$(quoted "$@")]
ar = '$AR'
strip = '$STRIP'
[host_machine]
system = '$SYSTEM'
cpu_family = 'aarch64'
cpu = 'arm64'
endian = 'little'
CROSS
meson setup "$WORK/build" "$WORK/source" --cross-file "$WORK/cross.txt" --prefix "$PREFIX" --libdir lib \
  --buildtype release --default-library static -Denable_tools=false -Denable_tests=false
ninja -C "$WORK/build" install
cp "$WORK/source/COPYING" "$PREFIX/licenses/dav1d/COPYING"
rm -rf "$WORK"
