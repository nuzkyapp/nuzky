#!/usr/bin/env bash
# Runs one part of the Rust tests: `scripts/test-part.sh <part>`. checks.yml and ci.yml run the parts on machines of
# their own. `engine`, `cli` and `rest` are together `cargo test --workspace`, and so are `engine-1`, `engine-2`,
# `programs` and `rest`. `rest` runs whatever no other part names, so a new test is never left out.
set -euo pipefail
cd "$(dirname "$0")/.."

targets=$(cargo metadata --format-version 1 --no-deps --locked |
  jq -r '.packages[] | .name as $package | .targets[] | select(.kind == ["test"]) | "\($package) \(.name)"' | tr -d '\r')

# On Windows a program keeps the names of its functions only in the file `strip` leaves out, and without them the stack
# of a stuck test (scripts/watch-tests.mjs) is only numbers. Set here, it builds no dependency again.
names=()
if [[ ${OS:-} == Windows_NT ]]; then
  for package in nuzky-engine nuzky-cli; do names+=(--config "profile.dev.package.$package.strip='none'"); done
fi

# Runs the test programs the pattern selects among the lines `<package> <program>` with the arguments after it.
run() {
  local tests=()
  while read -r _ name; do tests+=(--test "$name"); done < <(grep -E "$1" <<< "$targets")
  [[ ${#tests[@]} -gt 0 ]] || { echo "No test program matches $1" >&2; return 1; }
  shift
  node scripts/watch-tests.mjs cargo test ${names[@]+"${names[@]}"} --workspace --locked --no-fail-fast "${tests[@]}" "$@"
}

# On Windows without a graphics card the engine's `qa` tests take 13 minutes, so two machines share them.
heavy=(qa_three:: qa_recap:: qa_video:: qa_export::)

case ${1:-} in
  engine) run '^nuzky-engine ' ;;
  engine-1) run '^nuzky-engine qa$' -- "${heavy[@]}" ;;
  engine-2)
    skip=()
    for tests in "${heavy[@]}"; do skip+=(--skip "$tests"); done
    run '^nuzky-engine qa$' -- "${skip[@]}"
    ;;
  cli) run '^nuzky-cli cli$' ;;
  programs)
    targets=$(grep -v '^nuzky-engine qa$' <<< "$targets")
    run '^nuzky-(cli cli$|engine )'
    ;;
  rest)
    targets=$(grep -Ev '^(nuzky-engine |nuzky-cli cli$)' <<< "$targets")
    # Compiling takes most of this part and its tests draw little, so Nuzky's own crates are not optimised here.
    CARGO_PROFILE_DEV_OPT_LEVEL=0 run . --lib --bins --examples
    ;;
  *)
    echo "usage: scripts/test-part.sh engine|engine-1|engine-2|cli|programs|rest" >&2
    exit 2
    ;;
esac
