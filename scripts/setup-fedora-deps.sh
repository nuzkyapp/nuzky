#!/usr/bin/env bash
# Installs what the release's .rpm is built from on the current Fedora, as root in CI's container
# (.github/workflows/linux-packages.yml). Fedora's own FFmpeg can neither read phone videos nor write H.264, and RPM
# Fusion's has libfdk_aac, which the GPL does not allow Nuzky to ship (docs/BUILDING.md, Redistribution), so this builds
# FFmpeg against RPM Fusion's x264 and x265. scripts/build-bundles.mjs puts the three into the .rpm.
#
# Prints the folder of the FFmpeg it built, whose lib/pkgconfig goes on PKG_CONFIG_PATH. With `source <folder>`, run
# after that, it puts the source of the three there in one archive, which the release publishes beside the .rpm.
set -euo pipefail

VERSION=8.1.3
SHA256=7138d28c96d9d3e3af4ee3d8cad72741f8ffb40da90c1112235dea3ecd3178a3
DEPS="${NUZKY_DEPS:-$HOME/.cache/nuzky/deps}"
PREFIX="$DEPS/ffmpeg-fedora-$VERSION"

if [ "${1:-}" = source ]; then
  version="$(node -p 'require("./src-tauri/tauri.conf.json").version')"
  name="Nuzky_${version}_third-party-source-fedora"
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  mkdir "$work/$name"
  # The very packages the libraries came from, by their source package's version.
  mapfile -t packages < <(rpm -q --qf '%{NAME}-%{VERSION}-%{RELEASE}\n' x264-libs x265-libs)
  dnf -y download --source --destdir "$work/$name" "${packages[@]}" >&2
  cp "$DEPS/ffmpeg-$VERSION.tar.xz" "${BASH_SOURCE[0]}" "$work/$name/"
  ls "$work/$name" >&2
  [ "$(find "$work/$name" -name '*.src.rpm' | wc -l)" -eq 2 ]
  tar -C "$work" -czf "$2/$name.tar.gz" "$name"
  exit
fi

{
  dnf -y install "https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm"
  dnf -y install git-core gcc gcc-c++ libstdc++-static make cmake clang nasm patchelf rpm rpm-build rpmrebuild xz diffutils findutils file jq \
    rust cargo nodejs22 nodejs22-npm \
    webkit2gtk4.1-devel gtk3-devel libsoup3-devel alsa-lib-devel dbus-devel openssl-devel librsvg2-devel \
    vulkan-loader-devel vulkan-headers glslc \
    x264-devel x265-devel svt-av1-devel libdav1d-devel lame-devel libvpl-devel libva-devel libdrm-devel 'pkgconfig(ffnvcodec)' zlib-devel bzip2-devel xz-devel
} >&2

if [ ! -f "$PREFIX/.ready" ]; then
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  mkdir -p "$DEPS"
  archive="$DEPS/ffmpeg-$VERSION.tar.xz"
  if [ ! -f "$archive" ]; then
    curl --fail --location --silent --show-error --retry 2 "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz" --output "$archive.part"
    mv "$archive.part" "$archive"
  fi
  echo "$SHA256  $archive" | sha256sum --check >&2
  tar -xf "$archive" -C "$work" --strip-components=1
  (
    cd "$work"
    # Local files only: Nuzky never lets FFmpeg reach the network (clippy.toml).
    ./configure --prefix="$PREFIX" --enable-shared --disable-static --enable-gpl --enable-version3 \
      --disable-autodetect --disable-network --disable-programs --disable-doc --disable-avdevice --disable-avfilter \
      --enable-libx264 --enable-libx265 --enable-libsvtav1 --enable-libdav1d --enable-libmp3lame \
      --enable-libvpl --enable-vaapi --enable-libdrm --enable-ffnvcodec --enable-nvenc --enable-zlib --enable-bzlib --enable-lzma
    make -j"$(nproc)"
    make install
    install -Dm644 COPYING.GPLv3 LICENSE.md -t "$PREFIX/licenses"
  ) >&2
  touch "$PREFIX/.ready"
fi
echo "$PREFIX"
