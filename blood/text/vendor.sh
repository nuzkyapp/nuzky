#!/usr/bin/env bash
# Builds HarfBuzz and FreeType as static libraries into blood/text/vendor, where package.blood links them from. The
# archives stay in ~/.cache/nuzky/deps. Does nothing when the folder already holds this build.
set -euo pipefail
cd "$(dirname "$0")"
HB_VERSION=12.3.0
HB_SHA256=e93af4816128fc0a02d2e84106fdfe36a3fde01086b723be8f0656a65562ca9e
FT_VERSION=2-14-3
FT_SHA256=dc49de6b01a266eef4876a4dd34d9842c475d3e28ff2eff63bd2fb760ab56261
CACHE="$HOME/.cache/nuzky/deps/blood-text"
STAMP="$(cat vendor.sh native/harfbuzz.patch native/freetype.patch native/ftmodule_nuzky.h | shasum -a 256 | cut -d' ' -f1)"
if [ -f vendor/stamp ] && [ "$(cat vendor/stamp)" = "$STAMP" ]; then exit 0; fi

mkdir -p "$CACHE"
fetch() { bash ../../scripts/fetch-archive.sh "$1" "$2" "$3"; }
fetch "https://github.com/harfbuzz/harfbuzz/archive/refs/tags/$HB_VERSION.tar.gz" "$HB_SHA256" "$CACHE/harfbuzz-$HB_VERSION.tar.gz"
fetch "https://github.com/freetype/freetype/archive/refs/tags/VER-$FT_VERSION.tar.gz" "$FT_SHA256" "$CACHE/freetype-$FT_VERSION.tar.gz"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/hb" "$WORK/ft" "$WORK/obj"
tar -xf "$CACHE/harfbuzz-$HB_VERSION.tar.gz" -C "$WORK/hb" --strip-components=1 \
  "harfbuzz-$HB_VERSION/src" "harfbuzz-$HB_VERSION/COPYING"
tar -xf "$CACHE/freetype-$FT_VERSION.tar.gz" -C "$WORK/ft" --strip-components=1
patch -s -p1 -d "$WORK/hb" < native/harfbuzz.patch
patch -s -p1 -d "$WORK/ft" < native/freetype.patch
cp native/ftmodule_nuzky.h "$WORK/ft/include/"

# harfrust, which laid out every project so far, has no list of fonts whose tables are not trusted.
FLAGS=(-O2 -fPIC -fvisibility=hidden)
if [ "$(uname)" = Darwin ]; then FLAGS+=(-mmacosx-version-min=15.0); fi
"${CXX:-c++}" "${FLAGS[@]}" -std=c++17 -fno-exceptions -fno-rtti -fno-threadsafe-statics \
  -DHB_NO_OT_LAYOUT_BLOCKLIST -DHAVE_PTHREAD -DHAVE_MMAP -DHAVE_SYS_MMAN_H -DHAVE_UNISTD_H -DHAVE_SYSCONF \
  -c "$WORK/hb/src/harfbuzz.cc" -o "$WORK/obj/harfbuzz.o"
for source in base/ftbase base/ftinit base/ftsystem base/ftmm base/ftdebug base/ftbitmap gzip/ftgzip autofit/autofit \
  truetype/truetype sfnt/sfnt cff/cff psaux/psaux pshinter/pshinter psnames/psnames; do
  "${CC:-cc}" "${FLAGS[@]}" -DFT2_BUILD_LIBRARY '-DFT_CONFIG_MODULES_H=<ftmodule_nuzky.h>' -I"$WORK/ft/include" \
    -c "$WORK/ft/src/$source.c" -o "$WORK/obj/ft-$(basename "$source").o"
done

rm -rf vendor
mkdir -p vendor/lib vendor/include/internal vendor/licenses
ar rcs vendor/lib/libnzharfbuzz.a "$WORK/obj/harfbuzz.o"
ar rcs vendor/lib/libnzfreetype.a "$WORK"/obj/ft-*.o
cp "$WORK"/hb/src/hb*.h vendor/include/
cp -R "$WORK/ft/include/ft2build.h" "$WORK/ft/include/freetype" vendor/include/
cp "$WORK"/ft/src/truetype/{ttobjs.h,ttinterp.h} vendor/include/internal/
cp "$WORK/hb/COPYING" vendor/licenses/harfbuzz.txt
cp "$WORK/ft/docs/FTL.TXT" vendor/licenses/freetype.txt
echo "$STAMP" > vendor/stamp
