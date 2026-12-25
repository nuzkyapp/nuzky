#!/usr/bin/env bash
# Puts the pinned cargo-deny into cargo's folder on a Linux runner, for checks.yml and advisories.yml.
set -euo pipefail
archive=$(mktemp)
curl --fail --location --silent --show-error --retry 5 --retry-all-errors --output "$archive" \
  https://github.com/EmbarkStudios/cargo-deny/releases/download/0.20.2/cargo-deny-0.20.2-x86_64-unknown-linux-musl.tar.gz
echo "9f12ed4c49936e09b48bf862b595cde2fe64fcbd9d74dfacac6131ca824c8d5f  $archive" | sha256sum --check
mkdir -p "$HOME/.cargo/bin"
tar -xzf "$archive" -C "$HOME/.cargo/bin" --strip-components=1
rm "$archive"
