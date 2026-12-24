#!/usr/bin/env bash
# Downloads a pinned archive unless it is already there and checks it: fetch-archive.sh <url> <sha256> <file>
set -euo pipefail
if [ ! -f "$3" ]; then
  curl --fail --location --connect-timeout 15 --max-time 120 --retry 2 \
    "$1" --output "$3.part"
  echo "$2  $3.part" | shasum -a 256 --check
  mv "$3.part" "$3"
fi
echo "$2  $3" | shasum -a 256 --check
