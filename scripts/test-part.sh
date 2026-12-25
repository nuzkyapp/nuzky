#!/usr/bin/env bash
# Runs one part of the Rust tests: `scripts/test-part.sh <part>`. checks.yml runs the parts on machines of their own;
# together they are `cargo test --workspace`. The last part runs whatever no other part names, so a new test is never
# left out.
set -euo pipefail
cd "$(dirname "$0")/.."

# About half of the time of the engine's tests.
heavy=(qa_three:: qa_recap:: qa_video:: qa_export::)

targets=$(cargo metadata --format-version 1 --no-deps --locked |
  jq -r '.packages[] | .name as $package | .targets[] | select(.kind == ["test"]) | "\($package) \(.name)"' | tr -d '\r')

# Runs the test programs the pattern selects among the lines `<package> <program>` with the arguments after it.
run() {
  local tests=()
  while read -r _ name; do tests+=(--test "$name"); done < <(grep -E "$1" <<< "$targets")
  [[ ${#tests[@]} -gt 0 ]] || { echo "No test program matches $1" >&2; return 1; }
  shift
  cargo test --workspace --locked --no-fail-fast "${tests[@]}" "$@"
}

case ${1:-} in
  engine-1) run '^nuzky-engine qa$' -- "${heavy[@]}" ;;
  engine-2)
    skip=()
    for tests in "${heavy[@]}"; do skip+=(--skip "$tests"); done
    failed=0
    run '^nuzky-engine qa$' -- "${skip[@]}" || failed=1
    run '^nuzky-engine qa_' || failed=1
    exit "$failed"
    ;;
  cli) run '^nuzky-cli cli$' ;;
  rest)
    targets=$(grep -Ev '^(nuzky-engine |nuzky-cli cli$)' <<< "$targets")
    # Compiling takes most of this part and its tests draw little, so Nuzky's own crates are not optimised here.
    CARGO_PROFILE_DEV_OPT_LEVEL=0 run . --lib --bins --examples
    ;;
  *)
    echo "usage: scripts/test-part.sh engine-1|engine-2|cli|rest" >&2
    exit 2
    ;;
esac
