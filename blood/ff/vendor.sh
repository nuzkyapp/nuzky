#!/bin/sh
# Copies the headers and shared libraries of the FFmpeg in `$1`, by default Homebrew's ffmpeg@8, which the Rust build
# links, into vendor/. Blood refuses links and folders outside the package. The copies keep the name they load by, so a
# program still loads the installed ones.
set -eu
cd "$(dirname "$0")"
from=${1:-/opt/homebrew/opt/ffmpeg@8}
rm -rf vendor
mkdir -p vendor/include vendor/lib
for name in avformat avcodec avutil swscale swresample; do
  cp -RL "$from/include/lib$name" vendor/include/
  if [ -e "$from/lib/lib$name.dylib" ]; then cp -L "$from/lib/lib$name.dylib" vendor/lib/; else cp -L "$from/lib/lib$name.so" vendor/lib/; fi
done
