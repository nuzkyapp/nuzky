#!/usr/bin/env bash
# Runs one part of the Rust tests: `scripts/test-part.sh <part>`. checks.yml runs the parts on machines of their own;
# together they are `cargo test --workspace`. The last part runs whatever no other part names, so a new test is never
# left out.
set -euo pipefail
cd "$(dirname "$0")/.."

# The engine's tests that draw and export the most, about half of the time of its `qa` tests.
heavy=(qa_video:: qa_export::)

run() { cargo test --workspace --locked --no-fail-fast "$@"; }

case ${1:-} in
  engine-1) run --test qa -- "${heavy[@]}" ;;
  engine-2)
    skip=()
    for tests in "${heavy[@]}"; do skip+=(--skip "$tests"); done
    run --test qa -- "${skip[@]}"
    ;;
  cli) run --test cli ;;
  rest)
    named='["qa", "cli"]'
    others=$(cargo metadata --format-version 1 --no-deps --locked |
      jq -r --argjson named "$named" '.packages[].targets[] | select(.kind == ["test"]) | .name | select(IN($named[]) | not)' | tr -d '\r')
    args=()
    for test in $others; do args+=(--test "$test"); done
    run --lib --bins --examples "${args[@]}"
    ;;
  *)
    echo "usage: scripts/test-part.sh engine-1|engine-2|cli|rest" >&2
    exit 2
    ;;
esac
