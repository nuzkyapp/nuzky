#!/bin/sh
# Writes the shaders and the ready drawings again from the Rust engine.
set -eu
cd "$(dirname "$0")"
python3 - ../../crates/engine/src/graphics <<'PY'
import sys
rust = sys.argv[1]
read = lambda path: open(f"{rust}/{path}", encoding="utf-8").read()
def write(path, head, consts):
    body = "".join(f'\n/// {doc}\n{vis}const {name}: str = r#"{text}"#\n' for doc, vis, name, text in consts)
    for _, _, name, text in consts: assert '"#' not in text, name
    open(path, "w", encoding="utf-8").write(head + body)
inside = lambda path, name: read(path).split(f'const {name}: &str = r#"')[1].split('"#;')[0]
write("three/wgsl.blood", "namespace nz.graphics.three\n", [
    ("The shader of the bodies, without the function of their material.", "", "SCENE", read("three/three.wgsl")),
    ("The shader of what follows the bodies: glow, the footage around them and the picture a layer shows.", "", "POST", read("three/post.wgsl")),
    ("The shader of the shadow maps.", "", "SHADOW", inside("three/draw.rs", "SHADOW")),
    ("The shader that rounds a head the camera cut off.", "", "CROWN", inside("three/crown.rs", "WGSL")),
])
write("fields/wgsl.blood", "namespace nz.graphics.fields\n", [("The shader of the fields, after the engine's HDR conversions.", "", "FIELDS", read("fields/fields.wgsl"))])
write("fields/library.blood", "namespace nz.graphics.fields\n", [("The drawings an agent names instead of drawing them, written as it would write its own.", "priv ", "LIBRARY", read("fields/library.json"))])
PY
