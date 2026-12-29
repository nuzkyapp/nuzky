#!/usr/bin/env bash
# `blood test` at a fraction of the processor time, for the run after every small change: scripts/blood-test.sh <files or
# names> [flags of blood test], such as scripts/blood-test.sh blood/ui/timeline_tests.blood -k zoom.
#
# Blood keeps what it worked out for a test program only when the checkout is as its store last recorded it. So this records
# the checkout, once and again after many files changed, and prepares one program for a whole file of tests, which any `-k`
# in that file then finds. The first run of another file costs about four times as much. In between check with
# `blood check blood`, as a bare `blood check` records anew.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.blood/bin:$PATH"
# Any test takes the whole file with it, so that `-k` with other words finds the same program.
export BLOOD_TEST_COHORT=1
# Blood's own code generator, which it tries first, finds in every run that it cannot build these programs.
export BLOOD_DEV_BACKEND=${BLOOD_DEV_BACKEND:-llvm}

recorded=target/blood/recorded
since=$(cat "$recorded" 2> /dev/null || true)
if ! changed=$(git diff --name-only "${since:-none}" -- blood 2> /dev/null | wc -l) || [ "$changed" -gt 40 ]; then
  if blood check; then
    mkdir -p target/blood
    git rev-parse HEAD > "$recorded"
  fi
fi
exec blood test "$@"
