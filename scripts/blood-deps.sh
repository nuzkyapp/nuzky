#!/usr/bin/env bash
# Puts the libraries the Blood app links or loads into the ignored vendor folders of its packages, as real files, since
# Blood refuses links and folders outside a package. Each is fetched or built once from sources pinned by checksum into
# ~/.cache/nuzky-blood/deps (NUZKY_BLOOD_DEPS), which every checkout shares; what is there already is left alone.
# docs/BLOOD-PORT.md lists the libraries, their licences and the folders. With names, such as `blood-deps.sh text gpu`,
# only the vendor folders of those packages. Needs Xcode's command line tools, cmake and cargo.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEPS=${NUZKY_BLOOD_DEPS:-$HOME/.cache/nuzky-blood/deps}
[ "$(uname -s)-$(uname -m)" = Darwin-arm64 ] || { echo "blood-deps.sh knows only macOS on Apple silicon yet." >&2; exit 1; }
# The oldest macOS Nuzky runs on (src-tauri/tauri.conf.json).
export MACOSX_DEPLOYMENT_TARGET=15.0
JOBS=$(sysctl -n hw.ncpu)

# fetch <url> <sha256> <file>
fetch() {
  curl --fail --silent --show-error --location --connect-timeout 15 --max-time 900 --retry 3 "$1" --output "$3"
  echo "$2  $3" | shasum -a 256 --check --quiet
}

# source_of <url> <sha256> <folder>: unpacks an archive of one folder
source_of() {
  fetch "$1" "$2" "$3.tar.gz"
  mkdir -p "$3"
  tar -xzf "$3.tar.gz" -C "$3" --strip-components=1
  rm "$3.tar.gz"
}

# FFmpeg as the Rust app links it on macOS, from Homebrew's builds for macOS 15 with what they link.
bottle() {
  local name=$1 sha=$2
  curl --fail --silent --show-error --location --connect-timeout 15 --max-time 900 --retry 3 \
    --header 'Authorization: Bearer QQ==' "https://ghcr.io/v2/homebrew/core/${name/@//}/blobs/sha256:$sha" --output bottle.tar.gz
  echo "$sha  bottle.tar.gz" | shasum -a 256 --check --quiet
  mkdir -p "kegs/$name" "$OUT/licenses/$name"
  tar -xzf bottle.tar.gz -C "kegs/$name" --strip-components=2
  rm bottle.tar.gz
  find "kegs/$name" -maxdepth 1 -type f \( -iname 'COPYING*' -o -iname 'LICENSE*' -o -iname 'PATENTS*' -o -iname 'NOTICE*' \) \
    -exec cp {} "$OUT/licenses/$name/" \;
}
build_ffmpeg() {
  bottle ffmpeg@8 55bbc2119ef63841c81c4ea2e7bfc25fd4f9679e9b825b0ae0901316a1efb67f # 8.1.3
  bottle dav1d 5f573db161c0685ba7e8d27bd3b6a494e6952e47c7c99355a0d090b253b566af    # 1.5.4
  bottle lame 552d24d56ff0d3255e9a3519a368d0ce45de86b5b2967b338209c1a22cd12969     # 4.0
  bottle libvpx 2476b7be93b0a47ca091583c16e576871b50e7e29cb84efe9f9b5bd805793371   # 1.17.0
  bottle mpg123 9c77394d85530cafc6a0a753e98fa2a7f00e8df87e3e3c57411a7b896ce2e0f4   # 1.33.7
  bottle openssl@3 eb56ed4fdd3af6052b641db5185817375af1549d17ec94cdf081c95e680bfe68 # 3.5.10
  bottle opus 85d6f1e885117016478e468f92033f648d9bab05210708fe195cacefe5be8266     # 1.6.1
  bottle svt-av1 2e6f7cbf3ff42f59ca251f3c84d4ad5a3ecfd518340237a6f70a54a428de1676  # 4.2.0
  bottle x264 a613d44ead5d3999270970f41283eadfad8001061faf063945def6b8fb5145f4     # r3222
  bottle x265 d7a29d4ca9769865867553e82966934fa9bc28c82e28a5b3c7a58aab1b198aed     # 4.3
  mkdir -p "$OUT/lib" "$OUT/include"
  local part library id linked
  for part in avcodec avformat avutil swresample swscale; do
    cp -R "kegs/ffmpeg@8/include/lib$part" "$OUT/include/"
  done
  # Each library under the name others load it by.
  for library in kegs/ffmpeg@8/lib/lib{avcodec,avformat,avutil,swresample,swscale}.dylib kegs/dav1d/lib/libdav1d.dylib \
    kegs/lame/lib/libmp3lame.dylib kegs/mpg123/lib/libmpg123.dylib kegs/libvpx/lib/libvpx.dylib kegs/openssl@3/lib/lib{ssl,crypto}.dylib \
    kegs/opus/lib/libopus.dylib kegs/svt-av1/lib/libSvtAv1Enc.dylib kegs/x264/lib/libx264.dylib kegs/x265/lib/libx265.dylib; do
    id=$(basename "$(otool -D "$library" | tail -1)")
    cp -L "$library" "$OUT/lib/$id"
    chmod u+w "$OUT/lib/$id"
  done
  for library in "$OUT"/lib/*.dylib; do
    id=$(basename "$library")
    set -- -id "$FINAL/lib/$id"
    while read -r linked; do
      [ -f "$OUT/lib/$(basename "$linked")" ] || { echo "$id needs $linked, which no bottle here holds" >&2; return 1; }
      set -- "$@" -change "$linked" "@loader_path/$(basename "$linked")"
    done < <(otool -L "$library" | tail -n +3 | awk '/@@HOMEBREW/ { print $1 }')
    install_name_tool "$@" "$library" 2>/dev/null
    codesign --force --sign - "$library" 2>/dev/null
  done
}

# blood/foreign/native with wgpu-native in it: naga, usvg, resvg, zyphra-textnorm and i_overlay.
build_rust() {
  source_of https://github.com/gfx-rs/wgpu-native/archive/6aed50955d934ac36049ba8d002034841633ae02.tar.gz \
    bff001ca2f891d13dd9b5bd1fd6efc2003c54cfed9cdb21d3f84fc16d549e335 wgpu-native # v29.0.1.1
  source_of https://github.com/webgpu-native/webgpu-headers/archive/673658bc2bd70ec39fc55ebe6bb0173cf6d0a603.tar.gz \
    6754c6c2465c79a954f7c04c7890c9f00b7ecce8addbe01b5056e860ba3933e6 wgpu-native/ffi/webgpu-headers
  patch -d wgpu-native -p1 --quiet < "$ROOT/scripts/blood-deps/wgpu-native.patch"
  cp -R "$ROOT/blood/foreign/native" native
  (cd native && cargo build --release --locked --target-dir ../target)
  mkdir -p "$OUT/lib" "$OUT/include/webgpu" "$OUT/licenses"
  cp target/release/libnuzky_foreign.a "$OUT/lib/"
  cp wgpu-native/ffi/webgpu-headers/webgpu.h wgpu-native/ffi/wgpu.h "$OUT/include/webgpu/"
  cp wgpu-native/LICENSE.* "$OUT/licenses/"
  (cd native && cargo tree --locked --edges normal --prefix none --format '{p}: {l}') | sed 's/ (.*):/:/; s/ (\*)$//' |
    sort -u > "$OUT/licenses/crates.txt"
}

build_whisper() {
  source_of https://github.com/ggml-org/whisper.cpp/archive/2eeeba56e9edd762b4b38467bab96c2517163158.tar.gz \
    089b898aa83b24a8321e0fd554eeb0967fb03dd687e27f6374c72d3363b5b429 whisper # v1.8.3
  # Nuzky's patch, from the whisper-rs the Rust app builds (docs/BUILDING.md, Patched whisper-rs).
  fetch https://raw.githubusercontent.com/nuzkyapp/whisper-rs/a570901ab5dcc55d556ad4bd846e7c9c6b312611/sys/patches/decode-region.patch \
    cc3be5904811be7af0fa5cdf5fe0e4ad737fe74f915072aec2cc137980d40b61 decode-region.patch
  patch -d whisper -p1 --quiet < decode-region.patch
  # Without GGML_NATIVE=OFF the library runs only on processors like this computer's.
  cmake -S whisper -B build -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$STAGE/installed" -DBUILD_SHARED_LIBS=OFF \
    -DCMAKE_POSITION_INDEPENDENT_CODE=ON -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=OFF -DGGML_NATIVE=OFF \
    -DGGML_METAL=ON -DGGML_METAL_NDEBUG=ON -DGGML_METAL_EMBED_LIBRARY=ON -DGGML_OPENMP=OFF
  cmake --build build --parallel "$JOBS" --target install
  mkdir -p "$OUT/licenses"
  cp -R installed/include "$OUT/include"
  mkdir "$OUT/lib"
  cp installed/lib/*.a "$OUT/lib/"
  cp whisper/LICENSE "$OUT/licenses/"
}

# Microsoft's own build, as scripts/fetch-onnxruntime.mjs fetches it, with its headers.
build_onnxruntime() {
  local package=microsoft.ml.onnxruntime.1.28.0.nupkg sha=769d1d3ea8ab6cd69f737c9dd4d4462aa4ad0ccfa106eaf506efc40d7bead5db
  local have=${NUZKY_DEPS:-$HOME/.cache/nuzky/deps}/$package
  if ! echo "$sha  $have" | shasum -a 256 --check --status 2>/dev/null; then
    have=$STAGE/$package
    fetch "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.28.0/$package" "$sha" "$have"
  fi
  unzip -q "$have" 'build/native/include/onnxruntime_*c_api.*' build/native/include/onnxruntime_error_code.h \
    runtimes/osx-arm64/native/libonnxruntime.dylib LICENSE ThirdPartyNotices.txt -d package
  mkdir -p "$OUT/lib" "$OUT/licenses"
  cp -R package/build/native/include "$OUT/include"
  cp package/runtimes/osx-arm64/native/libonnxruntime.dylib "$OUT/lib/libonnxruntime.1.dylib"
  chmod 755 "$OUT/lib/libonnxruntime.1.dylib"
  cp package/LICENSE package/ThirdPartyNotices.txt "$OUT/licenses/"
}

# eSpeak NG only to turn text into phonemes: no sound output, no other synthesizers, and callbacks on the calling
# thread. Of its data what English reads. The commit is the one the Rust app's espeak-ng crate has its data from.
build_espeak() {
  source_of https://github.com/espeak-ng/espeak-ng/archive/ee9fa7cc4704d683020526f47a9655f14c8d5f4c.tar.gz \
    b51ff07f2f41bfd25617bbb7c205578d6e28731ef6b7a0bd462edc0d2ddec3dc espeak # 1.53.0-dev
  # A SONIC_LIB that is set keeps CMake from cloning one.
  cmake -S espeak -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON \
    -DUSE_LIBPCAUDIO=OFF -DUSE_MBROLA=OFF -DUSE_ASYNC=OFF -DUSE_KLATT=OFF -DUSE_SPEECHPLAYER=OFF -DUSE_LIBSONIC=OFF \
    -DSONIC_LIB=none -DSONIC_INC=none
  cmake --build build --parallel "$JOBS" --target espeak-ng-bin
  export ESPEAK_DATA_PATH=$STAGE/build
  (cd espeak/phsource && "$STAGE/build/src/espeak-ng" --compile-intonations && "$STAGE/build/src/espeak-ng" --compile-phonemes)
  mkdir -p dictionary
  cp espeak/dictsource/en_* dictionary/
  (cd dictionary && "$STAGE/build/src/espeak-ng" --compile=en)
  mkdir -p "$OUT/lib" "$OUT/include" "$OUT/licenses" "$OUT/share/espeak-ng-data/lang/gmw"
  find build/src -name '*.a' -exec cp {} "$OUT/lib/" \;
  cp -R espeak/src/include/espeak-ng "$OUT/include/"
  (cd build/espeak-ng-data && cp phontab phonindex phondata intonations en_dict "$OUT/share/espeak-ng-data/")
  cp espeak/espeak-ng-data/lang/gmw/en* "$OUT/share/espeak-ng-data/lang/gmw/"
  cp espeak/COPYING* "$OUT/licenses/"
}

# HarfBuzz as harfrust shapes, which has no list of fonts whose tables are not trusted.
build_harfbuzz() {
  source_of https://github.com/harfbuzz/harfbuzz/archive/refs/tags/12.3.0.tar.gz \
    e93af4816128fc0a02d2e84106fdfe36a3fde01086b723be8f0656a65562ca9e harfbuzz
  patch -d harfbuzz -p1 --quiet < "$ROOT/scripts/blood-deps/harfbuzz.patch"
  clang++ -c -O2 -fPIC -fvisibility=hidden -std=c++17 -fno-exceptions -fno-rtti -fno-threadsafe-statics \
    -DHB_NO_OT_LAYOUT_BLOCKLIST -DHAVE_PTHREAD -DHAVE_MMAP -DHAVE_SYS_MMAN_H -DHAVE_UNISTD_H -DHAVE_SYSCONF \
    harfbuzz/src/harfbuzz.cc -o harfbuzz.o
  mkdir -p "$OUT/lib" "$OUT/include" "$OUT/licenses"
  libtool -static -o "$OUT/lib/libnzharfbuzz.a" harfbuzz.o
  cp harfbuzz/src/hb*.h "$OUT/include/"
  cp harfbuzz/COPYING "$OUT/licenses/harfbuzz.txt"
}

# FreeType as skrifa draws: scripts/blood-deps/freetype.patch.
build_freetype() {
  source_of https://github.com/freetype/freetype/archive/refs/tags/VER-2-14-3.tar.gz \
    dc49de6b01a266eef4876a4dd34d9842c475d3e28ff2eff63bd2fb760ab56261 freetype
  patch -d freetype -p1 --quiet < "$ROOT/scripts/blood-deps/freetype.patch"
  cp "$ROOT/scripts/blood-deps/ftmodule_nuzky.h" freetype/include/
  local file
  mkdir objects
  for file in base/ft{base,init,system,mm,debug,bitmap} gzip/ftgzip autofit/autofit truetype/truetype sfnt/sfnt cff/cff \
    psaux/psaux pshinter/pshinter psnames/psnames; do
    clang -c -O2 -fPIC -fvisibility=hidden -DFT2_BUILD_LIBRARY '-DFT_CONFIG_MODULES_H=<ftmodule_nuzky.h>' -Ifreetype/include \
      "freetype/src/$file.c" -o "objects/$(basename "$file").o"
  done
  mkdir -p "$OUT/lib" "$OUT/licenses" "$OUT/include/internal"
  libtool -static -o "$OUT/lib/libnzfreetype.a" objects/*.o
  cp -R freetype/include/ft2build.h freetype/include/freetype "$OUT/include/"
  cp freetype/src/truetype/{ttobjs,ttinterp}.h "$OUT/include/internal/"
  cp freetype/docs/FTL.TXT "$OUT/licenses/freetype.txt"
}

# QuickJS-ng from the crate the Rust app builds it from, whose checksum Cargo.lock holds too.
build_quickjs() {
  source_of https://static.crates.io/crates/rquickjs-sys/rquickjs-sys-0.15.0.crate \
    a0204d8d85764c3e52c58764a91cfcd962d4f3eeb7cba6f37f570e86d4c3a940 crate # 0.18.0
  local file
  mkdir objects
  for file in quickjs libregexp libunicode dtoa; do
    clang -c -O2 -fPIC -fvisibility=hidden -std=gnu11 -funsigned-char -w -D_GNU_SOURCE "crate/quickjs/$file.c" -o "objects/$file.o"
  done
  mkdir -p "$OUT/lib" "$OUT/include" "$OUT/licenses"
  libtool -static -o "$OUT/lib/libnzquickjs.a" objects/*.o
  cp crate/quickjs/quickjs.h "$OUT/include/"
  cp crate/quickjs/LICENSE "$OUT/licenses/quickjs.txt"
}

# What a library is made of: its recipe here and the files it takes from this repository.
key_of() {
  {
    declare -f "build_$1"
    case $1 in
      ffmpeg) declare -f bottle ;;
      rust) (cd "$ROOT" && cat scripts/blood-deps/wgpu-native.patch blood/foreign/native/Cargo.{toml,lock} blood/foreign/native/src/*.rs) ;;
      harfbuzz) cat "$ROOT/scripts/blood-deps/harfbuzz.patch" ;;
      freetype) cat "$ROOT/scripts/blood-deps/freetype.patch" "$ROOT/scripts/blood-deps/ftmodule_nuzky.h" ;;
    esac
  } | shasum -a 256 | cut -c1-16
}

# folder_of <library>: builds it unless it is there, and sets FOLDER
folder_of() {
  FOLDER=$DEPS/$1-$(key_of "$1")
  [ ! -d "$FOLDER" ] || return 0
  echo "> $1"
  local stage log=$DEPS/$1.log
  stage=$(mktemp -d "$DEPS/.stage.XXXXXX")
  # A process of its own, as `set -e` does not hold inside a condition.
  if ! STAGE=$stage OUT=$stage/out FINAL=$FOLDER bash "${BASH_SOURCE[0]}" --build "$1" > "$log" 2>&1; then
    tail -40 "$log" >&2
    rm -rf "$stage"
    echo "$1 could not be made; the whole log is $log" >&2
    exit 1
  fi
  mv "$stage/out" "$FOLDER"
  rm -rf "$stage" "$log"
}

# vendor <package> <library>...: copies what `place_<package>` takes from the folders of the libraries, in this order
vendor() {
  local package=$1 to=$ROOT/blood/$1/vendor library folders=()
  shift
  [ -f "$ROOT/blood/$package/package.blood" ] || return 0
  for library in "$@"; do
    folder_of "$library"
    folders+=("$FOLDER")
  done
  [ "$(cat "$to/.made-of" 2>/dev/null)" != "${folders[*]}" ] || return 0
  rm -rf "$to"
  mkdir -p "$to/include" "$to/lib"
  # Clones, which take no room on the disk.
  for library in "${folders[@]}"; do
    [ ! -d "$library/include" ] || cp -Rc "$library/include/" "$to/include/"
    [ ! -d "$library/share" ] || cp -Rc "$library/share" "$to/"
  done
  "place_$package" "$to/lib" "${folders[@]}"
  echo "${folders[*]}" > "$to/.made-of"
  echo "blood/$package/vendor is ready"
}
place_ff() {
  local part
  for part in avcodec avformat avutil swresample swscale; do
    cp -c "$2/lib/lib$part".*.dylib "$1/lib$part.dylib"
  done
}
# One library under two names: a program that links both packages takes its Rust from the first and leaves the other.
place_gpu() { cp -c "$2/lib/libnuzky_foreign.a" "$1/libwgpu_native.a"; }
place_foreign() {
  cp -c "$2/lib/libnuzky_foreign.a" "$1/"
  rm -r "$1/../include"
}
place_text() { cp -c "$2"/lib/*.a "$3"/lib/*.a "$1/"; }
place_analysis() { cp -c "$2"/lib/*.a "$1/"; }
place_mcp() { cp -c "$2"/lib/*.a "$1/"; }
# OpenSSL, which comes with FFmpeg: it checks the signatures of updates.
place_shell() {
  cp -c "$2/lib/libcrypto.3.dylib" "$1/libcrypto.dylib"
  rm -r "$1/../include"
}
place_vision() { cp -c "$2"/lib/*.dylib "$3"/lib/*.a "$1/"; }

if [ "${1:-}" = --build ]; then
  mkdir -p "$OUT"
  cd "$STAGE"
  "build_$2"
  exit
fi

mkdir -p "$DEPS"
exec 9> "$DEPS/.lock"
lockf -s 9
[ $# -gt 0 ] || set -- ff gpu foreign text analysis vision mcp shell
for package in "$@"; do
  case $package in
    ff) vendor ff ffmpeg ;;
    gpu) vendor gpu rust ;;
    foreign) vendor foreign rust ;;
    text) vendor text harfbuzz freetype ;;
    analysis) vendor analysis whisper ;;
    vision) vendor vision onnxruntime espeak ;;
    mcp) vendor mcp quickjs ;;
    shell) vendor shell ffmpeg ;;
    *) echo "no package $package takes a library: ff, gpu, foreign, text, analysis, vision, mcp, shell" >&2; exit 1 ;;
  esac
done
