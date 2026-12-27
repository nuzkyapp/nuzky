#!/bin/sh
# Copies the headers and the static library of the wgpu-native release unpacked in `$1` into vendor/. Blood refuses
# links and folders outside the package. A test cannot find the shared library, so the static one is linked.
set -eu
cd "$(dirname "$0")"
from=${1:?the folder of an unpacked wgpu-native release, v29.0.1.1}
rm -rf vendor
mkdir -p vendor/include vendor/lib
cp -RL "$from/include/webgpu" vendor/include/
cp -L "$from/lib/libwgpu_native.a" vendor/lib/
