#!/usr/bin/env python3
# /// script
# requires-python = ">=3.12,<3.13"
# dependencies = [
#   "torch==2.14.1",
#   "torchvision==0.29.1",
#   "transformers==5.19.0",
#   "timm==1.0.30",
#   "kornia==0.8.3",
#   "einops==0.8.2",
#   "safetensors==0.8.0",
#   "onnx==1.23.2",
#   "onnxscript==0.7.2",
#   "onnxruntime==1.28.0",
#   "numpy==2.5.3",
#   "pillow==12.3.0",
# ]
# [tool.uv]
# exclude-newer = "2026-10-09T00:00:00Z"
# [[tool.uv.index]]
# name = "pytorch-cpu"
# url = "https://download.pytorch.org/whl/cpu"
# explicit = true
# [tool.uv.sources]
# torch = { index = "pytorch-cpu" }
# torchvision = { index = "pytorch-cpu" }
# ///
"""Export BiRefNet_lite (MIT) to ONNX with native DeformConv nodes and prove it matches PyTorch.

The onnx-community export Nuzky used before decomposes the 20 deformable convolutions of the
decoder into gathers over [1, 64, 49, 256, 256] tensors: 5.5-9 s and 6-11 GB per frame on the CPU.
Here torch.onnx (dynamo) maps torchvision::deform_conv2d to the standard ONNX DeformConv op
through onnxscript's torchlib, and the model targets opset 22, the first opset ONNX Runtime 1.28
has a CPU DeformConv kernel for. The contract stays the same: input `input_image` float32
[1,3,1024,1024] (RGB, ImageNet mean/std, NCHW), output `output_image` float32 [1,1,1024,1024]
logits, fp32 weights.

The script downloads the version-pinned model code and weights from Hugging Face and checks their
SHA-256, loads them the way the model card does (transformers, trust_remote_code, here from the
verified local copy), exports, then compares PyTorch fp32, the new ONNX and the onnx-community ONNX
on ONNX Runtime 1.28.0 (the newest 1.28 wheel on PyPI) on real images and noise. It fails when the
new file differs from PyTorch by more than 1e-3 in probability.

The weights were uploaded on 2024-08-02 with code that stacked the image patches of the decoder's
input blocks column by column (get_patches_batch). Since 2024-11 the repo's image2patches stacks them
in another channel order, so the pinned code feeds four of those blocks permuted channels. Nuzky ships
the order the weights were trained with, which the onnx-community file also reproduces, so masks stay
as they were: out/birefnet-lite.onnx.

Run from the repository root (everything, including the uv cache, stays in the gitignored
tmp-test/birefnet-export/):

    UV_CACHE_DIR=tmp-test/birefnet-export/uv-cache uv run --python 3.12 --script scripts/convert-birefnet.py

Needs `ffmpeg` on PATH and `tmp-test/face-open.png` and `face-blink.png` from scripts/fixtures.sh.
Output: tmp-test/birefnet-export/out/birefnet-lite.onnx and report.json.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "tmp-test" / "birefnet-export"
DOWNLOADS = WORK / "downloads"
MODEL_DIR = DOWNLOADS / "BiRefNet_lite"
OUT = WORK / "out"
OUTPUT = OUT / "birefnet-lite.onnx"

os.environ["HF_HOME"] = str(WORK / "hf")  # transformers copies the remote code module here
os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"

import numpy as np  # noqa: E402

OPSET = 22
SIDE = 1024
MEAN = np.array([0.485, 0.456, 0.406], np.float32)
STD = np.array([0.229, 0.224, 0.225], np.float32)
MAX_PROB_DIFF = 1e-3

REPO_COMMIT = "aa62cd87eafb9cc43056d08ef3615a14628b831d"
HF = f"https://huggingface.co/ZhengPeng7/BiRefNet_lite/resolve/{REPO_COMMIT}/"
LICENSE_URL = "https://raw.githubusercontent.com/ZhengPeng7/BiRefNet/ebcc0bc8ec7fe919cec829f2dea656b3078acddc/LICENSE"
COMMUNITY_URL = (
    "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/"
    "de15b22ba131738a16dff04aab8bdf8dc32e3ac1/onnx/model.onnx"
)
COMMONS = "https://upload.wikimedia.org/wikipedia/commons/"

# name -> (url, sha256)
SOURCES = {
    "BiRefNet_lite/config.json": (HF + "config.json", "9dc8614fccddd40c601aeadc69b9db6dd820598179b2a2198492e6ffa016a824"),
    "BiRefNet_lite/BiRefNet_config.py": (HF + "BiRefNet_config.py", "e7b8c2a74f6cea6a59553d517f71d47f2c1d90e670a13416af17c25fe2f3dc52"),
    "BiRefNet_lite/birefnet.py": (HF + "birefnet.py", "af8568b5be406bf4d2a68a7ed6d72e40f73b37a1fb6fc9ebd71b5b3cbcd069c9"),
    "BiRefNet_lite/model.safetensors": (HF + "model.safetensors", "4417d89795250e698c3cb0ae8df15743810065f646f48a694fdfa7ca052d0815"),
    # The model card, `license: mit` in its front matter; the Hugging Face repo has no LICENSE file.
    "BiRefNet_lite/README.md": (HF + "README.md", "22fe432bdd706e8079ee1c53dcd6192962291d023c84d5416df3c983f6e665a2"),
    # The MIT licence of the upstream GitHub repo the model card links to.
    "LICENSE": (LICENSE_URL, "92a7089e0915fc32bc40067560b398f1e6a7a5958abd7d04eda393629a5acefb"),
    "onnx-community-model.onnx": (COMMUNITY_URL, "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333"),
    # Parity inputs, test data only, never shipped. CC0 photos from Wikimedia Commons:
    # commons.wikimedia.org/wiki/File:Tabby_cat_with_blue_eyes-3336579.jpg, ...Red_Smart_Car_Side_View_Driveway.jpg,
    # ...Coffee_Cup_on_Modern_Table.jpg, ...Bike_Rack_at_Bandar_Tropicana_Aman.jpg,
    # ...Landscape-wilderness-mountain-meadow-hill-lake-694751.jpg
    "parity/cat.jpg": (COMMONS + "c/c7/Tabby_cat_with_blue_eyes-3336579.jpg", "f91f1e37a23344251f40a7731b28b6612fef6cc37a2f1e7f97d5f6610063248c"),
    "parity/car.jpg": (COMMONS + "f/f8/Red_Smart_Car_Side_View_Driveway.jpg", "17718e32e4b30660d8c480ef39895ad293a9cb647ea79b3567f485b2f60d18ce"),
    "parity/coffee.jpg": (COMMONS + "a/a8/Coffee_Cup_on_Modern_Table.jpg", "c35248ded83965ae4c0ac4b76012c78acc529d94766123cbdea25dec6c3399ed"),
    "parity/bike-rack.jpg": (COMMONS + "4/42/Bike_Rack_at_Bandar_Tropicana_Aman.jpg", "3779085c82dea1f1c9474e6835b26287f1a6f48824d6ffc4e7e48b92c85cb035"),
    "parity/landscape.jpg": (COMMONS + "1/19/Landscape-wilderness-mountain-meadow-hill-lake-694751.jpg", "46a2347647fea2442544dfdad1cbc763b7924a48116c2754ed1877d40d5003e8"),
    # Public domain (NOAA/NASA), commons.wikimedia.org/wiki/File:NOAA_Interview_Opportunity-_Ready_to_GOES!_NOAA%E2%80%99s_Latest_GOES_Weather_Satellite_Ready_To_Launch_Next_Week!_(SVS14602_-_GOES-U_Canned_Side_Interview_Pam_Sullivan).webm
    "parity/pam_sullivan.webm": (
        COMMONS + "4/42/NOAA_Interview_Opportunity-_Ready_to_GOES%21_NOAA%E2%80%99s_Latest_GOES_Weather_Satellite_Ready_To_Launch_Next_Week%21_%28SVS14602_-_GOES-U_Canned_Side_Interview_Pam_Sullivan%29.webm",
        "8074c56d64204ad9b44c0cde54ab6ea0ac04792f8a79f1b2b9bc8eccedf6facf",
    ),
}
# Seconds into the video: a white text card on black, the interviewee, the interviewee gesturing.
VIDEO_TIMES = [15.0, 30.0, 195.0]


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def fetch(name):
    url, digest = SOURCES[name]
    path = DOWNLOADS / name
    if path.exists() and sha256(path) == digest:
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(path.name + ".part")
    req = urllib.request.Request(url, headers={"User-Agent": "nuzky-convert-birefnet/1 (https://nuzky.app)"})
    with urllib.request.urlopen(req, timeout=120) as r, open(part, "wb") as f:
        shutil.copyfileobj(r, f, 1 << 20)
    got = sha256(part)
    if got != digest:
        part.unlink()
        sys.exit(f"SHA-256 mismatch for {name}: expected {digest}, got {got}")
    part.rename(path)
    return path


def load_model():
    """The model card's way: AutoModelForImageSegmentation with the repo's own code."""
    import torch
    from safetensors.torch import load_file
    from transformers import AutoModelForImageSegmentation

    model, info = AutoModelForImageSegmentation.from_pretrained(
        str(MODEL_DIR), trust_remote_code=True, local_files_only=True, dtype=torch.float32, output_loading_info=True
    )
    if any(info[k] for k in ("missing_keys", "unexpected_keys", "mismatched_keys", "error_msgs")):
        sys.exit(f"Weights did not load cleanly: {info}")
    model.eval()
    # Every tensor of the checkpoint sits in the model unchanged, and nothing else does.
    checkpoint = load_file(MODEL_DIR / "model.safetensors")
    state = model.state_dict()
    if set(checkpoint) != set(state) or any(not torch.equal(checkpoint[k], state[k]) for k in checkpoint):
        sys.exit("The loaded model differs from model.safetensors")
    return model


def use_training_patch_order(model):
    """Stack the image patches in the order of get_patches_batch from the code the weights shipped with
    (huggingface.co/ZhengPeng7/BiRefNet_lite/blob/224e9022586d/birefnet.py): columns outer, rows inner,
    channels innermost. The pinned image2patches uses 'b (c hg wg) h w' instead."""
    from einops import rearrange

    def image2patches(image, grid_h=2, grid_w=2, patch_ref=None, transformation=None):
        grid_h, grid_w = image.shape[-2] // patch_ref.shape[-2], image.shape[-1] // patch_ref.shape[-1]
        return rearrange(image, "b c (hg h) (wg w) -> b (wg hg c) h w", hg=grid_h, wg=grid_w)

    sys.modules[type(model).__module__].image2patches = image2patches


def export(model):
    import onnx
    import torch

    class Logits(torch.nn.Module):
        """In eval mode BiRefNet returns a list whose last entry is the full-size logit map."""

        def __init__(self, inner):
            super().__init__()
            self.inner = inner

        def forward(self, x):
            return self.inner(x)[-1]

    example = torch.zeros(1, 3, SIDE, SIDE)
    program = torch.onnx.export(
        Logits(model).eval(),
        (example,),
        dynamo=True,
        opset_version=OPSET,
        input_names=["input_image"],
        output_names=["output_image"],
        external_data=False,
    )
    proto = program.model_proto
    props = {
        "title": "BiRefNet_lite subject mask",
        "license": "MIT, Copyright (c) 2024 ZhengPeng",
        "license_url": LICENSE_URL,
        "source": f"https://huggingface.co/ZhengPeng7/BiRefNet_lite/tree/{REPO_COMMIT}",
        "source_sha256": SOURCES["BiRefNet_lite/model.safetensors"][1],
        "converter": "scripts/convert-birefnet.py (torch 2.14.1 dynamo export, DeformConv at opset 22)",
        "patch_order": "get_patches_batch of 2024-08-02",
        "io": "input_image f32[1,3,1024,1024] RGB ImageNet-normalised NCHW -> output_image f32[1,1,1024,1024] logits",
    }
    del proto.metadata_props[:]
    for key, value in props.items():
        proto.metadata_props.add(key=key, value=value)
    onnx.checker.check_model(proto, full_check=True)
    check_graph(proto)
    OUT.mkdir(parents=True, exist_ok=True)
    part = OUTPUT.with_name(OUTPUT.name + ".part")
    onnx.save_model(proto, part)
    part.rename(OUTPUT)
    return proto


def check_graph(proto):
    import onnx

    def io(values):
        return [(v.name, v.type.tensor_type.elem_type, [d.dim_value for d in v.type.tensor_type.shape.dim]) for v in values]

    float32 = onnx.TensorProto.FLOAT
    if io(proto.graph.input) != [("input_image", float32, [1, 3, SIDE, SIDE])]:
        sys.exit(f"Unexpected inputs {io(proto.graph.input)}")
    if io(proto.graph.output) != [("output_image", float32, [1, 1, SIDE, SIDE])]:
        sys.exit(f"Unexpected outputs {io(proto.graph.output)}")
    if [(o.domain, o.version) for o in proto.opset_import] != [("", OPSET)] or len(proto.functions):
        sys.exit(f"Unexpected opsets {proto.opset_import} or local functions")
    ops = [n.op_type for n in proto.graph.node]
    if ops.count("DeformConv") != 20 or {"GatherND", "GatherElements"} & set(ops):
        sys.exit(f"Expected 20 DeformConv nodes and no gather-based sampling, got {ops.count('DeformConv')}")
    weights = {onnx.TensorProto.DataType.Name(t.data_type) for t in proto.graph.initializer}
    if not weights <= {"FLOAT", "INT64"}:
        sys.exit(f"Unexpected initializer types {weights}")


def normalise(image):
    """Squeeze the whole picture to 1024x1024 like crates/vision does, then ImageNet mean/std."""
    from PIL import Image

    rgb = np.asarray(image.convert("RGB").resize((SIDE, SIDE), Image.BILINEAR), np.float32) / 255.0
    return ((rgb - MEAN) / STD).transpose(2, 0, 1)[None].copy()


def parity_inputs():
    from PIL import Image, ImageOps

    inputs = {}
    for name in ("face-open", "face-blink"):
        path = ROOT / "tmp-test" / f"{name}.png"
        if not path.exists():
            sys.exit(f"{path} is missing; run scripts/fixtures.sh first")
        inputs[name] = normalise(Image.open(path))
    for name in ("cat", "car", "coffee", "bike-rack", "landscape"):
        inputs[name] = normalise(ImageOps.exif_transpose(Image.open(fetch(f"parity/{name}.jpg"))))
    video = fetch("parity/pam_sullivan.webm")
    for t in VIDEO_TIMES:
        raw = subprocess.run(
            ["ffmpeg", "-v", "error", "-ss", f"{t:.3f}", "-i", str(video), "-frames:v", "1", "-f", "rawvideo",
             "-pix_fmt", "rgb24", "-"],
            check=True, capture_output=True,
        ).stdout
        inputs[f"video-{t:g}s"] = normalise(Image.frombytes("RGB", (1920, 1080), raw))
    rng = np.random.default_rng(20261009)
    inputs["noise-normal"] = rng.standard_normal((1, 3, SIDE, SIDE), dtype=np.float32)
    pixels = rng.integers(0, 256, (SIDE, SIDE, 3), dtype=np.uint8)
    inputs["noise-pixels"] = normalise(Image.fromarray(pixels))
    return inputs


def sigmoid(logits):
    with np.errstate(over="ignore"):
        return 1.0 / (1.0 + np.exp(-logits.astype(np.float64)))


def compare(a, b):
    pa, pb = sigmoid(a), sigmoid(b)
    diff = np.abs(pa - pb)
    ma, mb = pa > 0.5, pb > 0.5
    union = int((ma | mb).sum())
    return {
        "max": float(diff.max()),
        "mean": float(diff.mean()),
        "iou": float((ma & mb).sum() / union) if union else 1.0,
        "flipped_pixels": int((ma ^ mb).sum()),
    }


def run_parity(model, inputs, masks):
    import onnxruntime as ort
    import torch
    from PIL import Image

    logits = {"torch": {}, "ours": {}, "community": {}}
    with torch.inference_mode():
        for name, x in inputs.items():
            logits["torch"][name] = model(torch.from_numpy(x))[-1].numpy()
    ours = ort.InferenceSession(str(OUTPUT), providers=["CPUExecutionProvider"])
    for name, x in inputs.items():
        logits["ours"][name] = ours.run(None, {"input_image": x})[0]
    del ours
    lean = ort.SessionOptions()  # same numbers, less memory for the gather-heavy graph
    lean.enable_cpu_mem_arena = False
    lean.enable_mem_pattern = False
    community = ort.InferenceSession(str(fetch("onnx-community-model.onnx")), lean, providers=["CPUExecutionProvider"])
    for name, x in inputs.items():
        logits["community"][name] = community.run(None, {"input_image": x})[0]
    del community

    masks.mkdir(parents=True, exist_ok=True)
    rows = {}
    for name in inputs:
        t, o, c = logits["torch"][name], logits["ours"][name], logits["community"][name]
        rows[name] = {
            "foreground_share": float((sigmoid(t) > 0.5).mean()),
            "ours_vs_torch": compare(o, t),
            "community_vs_torch": compare(c, t),
            "ours_vs_community": compare(o, c),
        }
        Image.fromarray((sigmoid(o)[0, 0] * 255).round().astype(np.uint8)).save(masks / f"{name}.png")
    return rows


def main():
    for name in SOURCES:
        if name.startswith("BiRefNet_lite/") or name == "LICENSE":
            fetch(name)
    started = time.time()
    model = load_model()
    use_training_patch_order(model)
    proto = export(model)
    print(f"Exported {OUTPUT.relative_to(ROOT)} in {time.time() - started:.0f} s: {len(proto.graph.node)} nodes, "
          f"{[n.op_type for n in proto.graph.node].count('DeformConv')} DeformConv, opset {OPSET}, IR {proto.ir_version}")
    shutil.copyfile(DOWNLOADS / "LICENSE", OUT / "LICENSE-BiRefNet.txt")

    inputs = parity_inputs()
    rows = run_parity(model, inputs, OUT / "masks")
    print(f"\n{'input':<14} {'fg':>5}  {'ours vs torch: max / mean / IoU':>34}  {'community vs torch':>30}  {'ours vs community':>30}")
    for name, row in rows.items():
        cells = [f"{r['max']:.2e} / {r['mean']:.1e} / {r['iou']:.5f}" for r in
                 (row["ours_vs_torch"], row["community_vs_torch"], row["ours_vs_community"])]
        print(f"{name:<14} {row['foreground_share']:5.3f}  {cells[0]:>34}  {cells[1]:>30}  {cells[2]:>30}")
    report = {
        "output": {"path": str(OUTPUT.relative_to(ROOT)), "bytes": OUTPUT.stat().st_size, "sha256": sha256(OUTPUT)},
        "sources": {name: {"url": url, "sha256": digest} for name, (url, digest) in SOURCES.items()},
        "graph": {"nodes": len(proto.graph.node), "opset": OPSET, "ir_version": proto.ir_version},
        "patch_order": "training",
        "parity": rows,
    }
    worst = max(row["ours_vs_torch"]["max"] for row in rows.values())
    (OUT / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"\n{OUTPUT.relative_to(ROOT)}  {report['output']['bytes']} bytes  sha256 {report['output']['sha256']}")
    if worst > MAX_PROB_DIFF:
        sys.exit(f"FAIL: the export differs from PyTorch by {worst:.2e} in probability (limit {MAX_PROB_DIFF})")


if __name__ == "__main__":
    main()
