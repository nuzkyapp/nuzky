#!/usr/bin/env bash
# Builds a package that exports nuzky_main and nuzky_trapped as a library with the small C program of blood/app/program
# around it: scripts/blood-app.sh <package> <folder> [flags of blood build]. The folder gets libnuzky.dylib and nuzky.
set -euo pipefail
cd "$(dirname "$0")/.."
package=$1 out=$2
shift 2
mkdir -p "$out"
PATH="$HOME/.blood/bin:$PATH" blood build "$package" --emit cdylib "$@" -o "$out/libnuzky.dylib"
install_name_tool -id @rpath/libnuzky.dylib "$out/libnuzky.dylib" 2> /dev/null
codesign --force --sign - "$out/libnuzky.dylib" 2> /dev/null
cc -std=c23 -Wall -Wextra blood/app/program/main.c -L"$out" -lnuzky -Wl,-rpath,@loader_path -o "$out/nuzky"
