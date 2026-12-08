#!/usr/bin/env python3
"""Compares a phone export with FFmpeg's own reading of the source: length, orientation, sound offset and which
source frame each exported frame matches. iPhone footage is HLG HDR, which FFmpeg here reads without tone mapping, so
frames are matched by normalised correlation, which ignores brightness and contrast; with a third file, an export of
the same project by the desktop app, it also gives the PSNR between the two exports.

compare-export.py <source> <export> [seconds compared, default 30] [desktop export]
"""
import json
import subprocess
import sys

import numpy as np


def probe(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", path],
        check=True, capture_output=True, text=True,
    ).stdout
    data = json.loads(out)
    video = next(s for s in data["streams"] if s["codec_type"] == "video")
    rotation = next((int(d.get("rotation", 0)) for d in video.get("side_data_list", []) if "rotation" in d), 0)
    w, h = video["width"], video["height"]
    upright = (h, w) if rotation % 180 else (w, h)
    return {"duration": float(data["format"]["duration"]), "upright": upright, "codec": video["codec_name"],
            "fps": video["avg_frame_rate"], "rotation": rotation}


def pcm(path, seconds):
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", path, "-t", str(seconds), "-ac", "1", "-ar", "8000", "-f", "f32le", "-"],
        check=True, capture_output=True,
    ).stdout
    return np.frombuffer(raw, dtype=np.float32)


def frame(path, t, size):
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-ss", str(t), "-i", path, "-frames:v", "1",
         "-vf", f"scale={size[0]}:{size[1]}:flags=area,format=gray", "-f", "rawvideo", "-"],
        check=True, capture_output=True,
    ).stdout
    return np.frombuffer(raw, dtype=np.uint8).astype(np.float32)


def frame_times(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0", path],
        check=True, capture_output=True, text=True,
    ).stdout
    return sorted(float(line.split(",")[0]) for line in out.split() if line.strip() and line != "N/A")


def shown_at(times, t, k):
    """The time of the source frame k frames after the one on screen at t."""
    i = max(0, int(np.searchsorted(times, t + 1e-6, side="right")) - 1)
    return max(0.0, times[min(len(times) - 1, max(0, i + k))] - 1e-4)


def ncc(a, b):
    a, b = a - a.mean(), b - b.mean()
    return float(np.dot(a, b) / (np.linalg.norm(a) * np.linalg.norm(b) + 1e-9))


def lag_ms(a, b, limit=4000):
    n = 1 << int(np.ceil(np.log2(len(a) + len(b))))
    corr = np.fft.irfft(np.fft.rfft(b, n) * np.conj(np.fft.rfft(a, n)), n)
    lags = np.concatenate([corr[: limit + 1], corr[-limit:]])
    shift = int(np.argmax(lags))
    return (shift if shift <= limit else shift - len(lags)) / 8.0


def psnr(a, b):
    mse = float(np.mean((a - b) ** 2))
    return 99.0 if mse == 0 else 10 * np.log10(255.0 ** 2 / mse)


def main():
    source, export = sys.argv[1], sys.argv[2]
    seconds = float(sys.argv[3]) if len(sys.argv) > 3 else 30.0
    src, out = probe(source), probe(export)
    desktop = sys.argv[4] if len(sys.argv) > 4 else None
    a, b = pcm(source, seconds), pcm(export, seconds)
    n = min(len(a), len(b))
    small = (180, 320) if out["upright"][0] < out["upright"][1] else (320, 180)
    times = frame_times(source)
    frames = {}
    for t in np.arange(2.0, seconds - 1.5, 3.0):
        exported = frame(export, t, small)
        scores = {k: ncc(frame(source, shown_at(times, t, k), small), exported) for k in (-2, -1, 0, 1, 2)}
        spread = max(scores.values()) - min(scores.values())
        frames[f"{t:.1f}s"] = {"bestFrameOffset": max(scores, key=scores.get), "ncc": round(scores[0], 4),
                               "moving": spread > 0.002}
        if desktop:
            frames[f"{t:.1f}s"]["psnrToDesktopDb"] = round(psnr(frame(desktop, t, small), exported), 1)
    moving = [f for f in frames.values() if f["moving"]]
    result = {
        "source": src, "export": out,
        "durationExpected": min(src["duration"], seconds), "durationExport": out["duration"],
        "uprightMatches": (src["upright"][0] > src["upright"][1]) == (out["upright"][0] > out["upright"][1]),
        "soundLagMs": lag_ms(a[:n], b[:n]),
        "movingFrames": len(moving),
        "movingFramesOnTheSourceFrame": sum(f["bestFrameOffset"] == 0 for f in moving),
        "minPsnrToDesktopDb": min((f["psnrToDesktopDb"] for f in frames.values()), default=None) if desktop else None,
        "frames": frames,
    }
    print(json.dumps(result, indent=2))


main()
