#!/bin/sh
# Writes tables/ and answers_tests.blood again from the Rust crates of Cargo.lock.
# Needs target/debug of a checkout where `cargo build` has run: reference/build.sh [path of that checkout]
set -e
here=$(cd "$(dirname "$0")" && pwd)
deps=$(cd "${1:-$here/../../..}" && pwd)/target/debug/deps
crates=$(dirname "$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/unicode-linebreak-0.1.5)")
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
rlib() {
  found=$(ls "$deps"/lib"$1"-*.rlib)
  [ "$(echo "$found" | wc -l)" -eq 1 ] || { echo "several builds of $1 in $deps" >&2; exit 1; }
  echo "$found"
}
CRATES=$crates rustc -O --edition 2024 "$here/reference.rs" -o "$out/reference" -L dependency="$deps" \
  --extern unicode_normalization="$(rlib unicode_normalization)" --extern unicode_linebreak="$(rlib unicode_linebreak)" \
  --extern unicode_bidi="$(rlib unicode_bidi)" --extern unicode_script="$(rlib unicode_script)" \
  --extern whatlang="$(rlib whatlang)"
"$out/reference" "$here/.."
