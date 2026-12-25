#!/usr/bin/env bash
# Prints whether the Rust checks of checks.yml can come out differently than on the commit in BASE: `false` when nothing
# changed that Rust code or its tests read, otherwise `true`, also when BASE is empty or cannot be fetched. Only pull
# requests set BASE. On main everything runs, so a file missing from the second list shows there right after the merge.
# It fetches BASE without its history, which leaves the whole repository shallow: elsewhere than on GitHub, set BASE only
# in a copy.
set -euo pipefail
cd "$(dirname "$0")/.."

elsewhere=(src mobile site account tests packaging docs '*.md' LICENSE)
read_by_rust=(crates src-tauri skills assets src/lib/types.ts site/public/media/ugc.jpg docs/MCP.md docs/CLI.md docs/reference docs/examples)

unchanged() { git diff --quiet "$BASE" HEAD -- "$@"; }

if [[ -n ${BASE:-} ]] && git fetch --quiet --no-tags --depth=1 origin "$BASE" &&
  unchanged . "${elsewhere[@]/#/:(exclude)}" && unchanged "${read_by_rust[@]}"; then
  echo false
else
  echo true
fi
