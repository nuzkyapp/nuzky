#!/bin/sh
# Writes the shader of hdr.blood again from `HDR_WGSL` in the Rust engine.
set -eu
cd "$(dirname "$0")"
python3 - ../../crates/engine/src/gpu.rs hdr.blood <<'PY'
import sys
rust, blood = (open(path, encoding="utf-8").read() for path in sys.argv[1:])
wgsl = rust.split('const HDR_WGSL: &str = r#"')[1].split('"#;')[0]
head, rest = blood.split('pub const WGSL: str = r#"')
tail = rest.split('"#', 1)[1]
open(sys.argv[2], "w", encoding="utf-8").write(head + 'pub const WGSL: str = r#"' + wgsl + '"#' + tail)
PY
