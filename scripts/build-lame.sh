#!/usr/bin/env bash
# Builds LAME, which writes MP3, as a static library into the FFmpeg folder of a phone: FFmpeg has no MP3 encoder of its
# own. LAME is LGPL, as this FFmpeg is. Called by build-ffmpeg.sh of each platform with the target's compiler:
#   build-lame.sh <prefix> <host> <ar> <ranlib> <compiler and its flags…>
set -euo pipefail
VERSION=4.1
SHA256=9e429838b6f7d222c1c8b13aba22adf51a3dbb5e85ef835a1a9dc3d17967bb11
PREFIX="$1" HOST="$2" AR="$3" RANLIB="$4"
shift 4
ROOT="$HOME/.cache/nuzky/deps/lame-$VERSION"
ARCHIVE="$ROOT/lame-$VERSION.tar.gz"
WORK="$PREFIX.lame"

mkdir -p "$ROOT"
if [ ! -f "$ARCHIVE" ]; then
  curl --fail --location --connect-timeout 15 --max-time 120 --retry 2 \
    "https://downloads.sourceforge.net/project/lame/lame/$VERSION/lame-$VERSION.tar.gz" --output "$ARCHIVE.part"
  echo "$SHA256  $ARCHIVE.part" | shasum -a 256 --check
  mv "$ARCHIVE.part" "$ARCHIVE"
fi
echo "$SHA256  $ARCHIVE" | shasum -a 256 --check

rm -rf "$WORK"
mkdir -p "$WORK" "$PREFIX/include/lame" "$PREFIX/lib" "$PREFIX/licenses/lame"
tar -xf "$ARCHIVE" -C "$WORK" --strip-components=1
(
  cd "$WORK"
  ./configure --host="$HOST" --prefix="$PREFIX" CC="$*" AR="$AR" RANLIB="$RANLIB" \
    --enable-static --disable-shared --with-pic --disable-frontend --disable-decoder --disable-dependency-tracking
  make -C libmp3lame -j"$(sysctl -n hw.ncpu)"
)
cp "$WORK/libmp3lame/.libs/libmp3lame.a" "$PREFIX/lib/"
cp "$WORK/include/lame.h" "$PREFIX/include/lame/"
cp "$WORK/COPYING" "$PREFIX/licenses/lame/COPYING"
rm -rf "$WORK"
