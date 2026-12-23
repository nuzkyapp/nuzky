#!/usr/bin/env bash
# Checks that the `nuzky` command of an installed or unpacked package runs, is the version of this checkout, keeps the
# folder it was started in and reads media:
#
#     scripts/check-command.sh nuzky
#     scripts/check-command.sh /path/to/Nuzky.AppImage cli
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)"
folder="$(mktemp -d)"
trap 'rm -rf "$folder"' EXIT
cp "$root/src-tauri/icons/icon.png" "$folder/a picture.png"
cd "$folder"
fail() {
  echo "$1" >&2
  exit 1
}

said="$("$@" version | tr -d '\r')"
[ "$said" = "nuzky $version" ] || fail "\`$* version\` says \"$said\" instead of \"nuzky $version\""
"$@" new made.nuzky "a picture.png"
[ -f made.nuzky ] || fail "\`$* new\` did not write the project in the folder it was started in"
"$@" probe "a picture.png" | grep -q '"kind": "image"' || fail "\`$* probe\` does not read a picture"
if "$@" new made.nuzky 2>said.txt; then fail "\`$* new\` replaced a project"; fi
grep -q '^Error: Project already exists' said.txt || fail "\`$*\` does not say why it failed: $(cat said.txt)"
echo "$* works: nuzky $version"
