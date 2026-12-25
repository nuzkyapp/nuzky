"""The level of a tone in an exported file, and what the flows that listen to one share."""
import array, math, subprocess

from e2e.harness import FIXTURES

SOURCE = FIXTURES / 'reel-1.mp4'
RATE = 48_000
WINDOW = RATE // 20  # 50 ms, 250 whole cycles of the tone
TONE = 5000
CHECKBOX = ("[...document.querySelectorAll('aside[aria-label=Inspector] label')]"
            ".find((l) => l.textContent === 'Lower under speech')?.querySelector('input')")


def decode(path, filters):
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(path), '-vn', '-af', filters, '-ac', '1', '-ar', str(RATE),
                          '-f', 'f32le', '-'], capture_output=True, check=True).stdout
    return array.array('f', raw)


def tone_levels(samples):
    """Level of the music's tone in each 50 ms window, in dBFS (Goertzel)."""
    coeff, out = 2 * math.cos(2 * math.pi * TONE / RATE), []
    for start in range(0, len(samples) - WINDOW + 1, WINDOW):
        s1 = s2 = 0.0
        for x in samples[start:start + WINDOW]:
            s1, s2 = x + coeff * s1 - s2, s1
        out.append(10 * math.log10(4 * (s1 * s1 + s2 * s2 - coeff * s1 * s2) / WINDOW ** 2 + 1e-12))
    return out
