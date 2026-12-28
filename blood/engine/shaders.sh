#!/bin/sh
# Writes the shaders of the compositor, the key and the effects again from the Rust engine and assets/effects.
set -eu
cd "$(dirname "$0")"
python3 - <<'PY'
from pathlib import Path

rust = Path("../../crates/engine/src")
assets = Path("../../assets/effects")

def constants(source, names):
    text = (rust / source).read_text(encoding="utf-8")
    return [(name, text.split(f'const {name}: &str = r#"')[1].split('"#;')[0]) for name in names]

def write(file, namespace, about, found, mark):
    out = [f"/// {about}\nnamespace {namespace}\n"]
    out += [f'{mark}const {name}: str = r##"{text}"##\n' for name, text in found]
    Path(file).write_text("\n".join(out), encoding="utf-8")

write("gpu_wgsl.blood", "nz.engine.gpu", "The shaders of `crates/engine/src/gpu.rs`, which `shaders.sh` copies.",
      constants("gpu.rs", ["SHRINK", "EVERY_SIDE", "NEAR_SIDES", "SHADER"]), "priv ")
write("key_wgsl.blood", "nz.engine.key", "The shader of `crates/engine/src/key.rs`, which `shaders.sh` copies.",
      constants("key.rs", ["KEY_WGSL"]), "")
write("plugin_effects_wgsl.blood", "nz.engine.plugin_effects",
      "What `crates/engine/src/plugin_effects.rs` puts around an effect, which `shaders.sh` copies.",
      constants("plugin_effects.rs", ["COMMON", "EFFECT", "EFFECT_PIXEL", "READ", "SHOWN", "LIGHT_READ", "LIGHT_SHOWN", "TRANSITION", "SHARED"]), "priv ")
files = sorted(assets.glob("*.wgsl"))
write("plugin_effects_files.blood", "nz.engine.plugin_effects", "The effects of `assets/effects`, which `shaders.sh` copies.",
      [("BUILT_IN_MANIFEST", (assets / "effects.json").read_text(encoding="utf-8"))]
      + [(f.stem.upper().replace("-", "_"), f.read_text(encoding="utf-8")) for f in files], "priv ")
PY
