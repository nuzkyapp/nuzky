#!/usr/bin/env python3
"""Measures the caption models with Nuzky's own recognition, for docs/research/2026-12-23-caption-models.md.

  scripts/speech-models-bench.py fetch <folder> [languages]   the first test recordings of FLEURS, joined per language
  scripts/speech-models-bench.py words <folder> <models> [languages]   words each model gets wrong in a language
  scripts/speech-models-bench.py speed <folder> <models>      how long each model takes for about 2 minutes of speech

<models> is a folder with ggml-<model>.bin and the voice detector. It runs target/release/nuzky-analyze, which
`cargo build --release -p nuzky-analysis` makes; NUZKY_ANALYZE names another one, such as a build for the processor.
"""
import array, csv, io, json, math, os, re, statistics, subprocess, sys, tarfile, time, unicodedata, urllib.request, wave
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = os.environ.get('NUZKY_ANALYZE', ROOT / 'target/release/nuzky-analyze')
MODELS = ['base', 'small', 'large-v3-turbo-q5_0']
VAD = 'ggml-silero-v5.1.2.bin'
FLEURS = 'https://huggingface.co/datasets/google/fleurs/resolve/main/data'
LANGUAGES = dict(cs='cs_cz', sk='sk_sk', en='en_us', de='de_de', pl='pl_pl', es='es_419', fr='fr_fr', it='it_it', uk='uk_ua')
RECORDINGS, SPEED_RECORDINGS, RUNS, RATE, LEVEL_DB = 60, 8, 5, 16_000, -20
SPEED_LANGUAGES = ['cs', 'en', 'de']


def join(path, recordings):
    with wave.open(str(path), 'wb') as out:
        out.setparams((1, 2, RATE, 0, 'NONE', ''))
        for sound in recordings:
            out.writeframes(sound + bytes(RATE * 2))


def pcm(data):
    """16-bit samples of a recording at LEVEL_DB. Half of the English recordings of FLEURS are quieter than -61 dBFS, where
    the voice detector hears nobody and every model misses the same sentences; no video anyone captions is that quiet."""
    done = subprocess.run(['ffmpeg', '-v', 'error', '-i', '-', '-f', 'f32le', '-ac', '1', '-ar', str(RATE), '-'],
                          input=data, capture_output=True, check=True)
    samples = array.array('f', done.stdout)
    loud = math.sqrt(sum(s * s for s in samples) / len(samples))
    gain = min(10 ** (LEVEL_DB / 20) / loud, 0.95 / max(map(abs, samples)))
    return array.array('h', (round(s * gain * 32767) for s in samples)).tobytes()


def fetch(folder, language):
    code = LANGUAGES[language]
    with urllib.request.urlopen(f'{FLEURS}/{code}/test.tsv') as answer:
        rows = csv.reader(io.TextIOWrapper(answer, 'utf-8'), delimiter='\t', quoting=csv.QUOTE_NONE)
        said = {row[1]: row[2] for row in rows}
    sounds, texts = [], []
    with urllib.request.urlopen(f'{FLEURS}/{code}/audio/test.tar.gz') as answer:
        with tarfile.open(fileobj=answer, mode='r|gz') as archive:
            for member in archive:
                text = said.get(Path(member.name).name)
                if text:
                    sounds.append(pcm(archive.extractfile(member).read()))
                    texts.append(text)
                if len(sounds) == RECORDINGS:
                    break
    join(folder / f'{language}.wav', sounds)
    join(folder / f'{language}-speed.wav', sounds[:SPEED_RECORDINGS])
    (folder / f'{language}.txt').write_text('\n'.join(texts), 'utf-8')
    return f'{language}: {len(sounds)} recordings, {sum(map(len, sounds)) / RATE / 2 / 60:.1f} min'


def words(text):
    """Lower-case words without punctuation; the apostrophe and the hyphen split words on both sides alike."""
    text = unicodedata.normalize('NFKC', text).lower()
    return re.sub(r'[^\w\s]|_', ' ', text).split()


def wrong(said, heard):
    """Fewest words to replace, add or leave out to turn `heard` into `said`."""
    row = list(range(len(heard) + 1))
    for i, a in enumerate(said, 1):
        before, row[0] = row[0], i
        for j, b in enumerate(heard, 1):
            before, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, before + (a != b))
    return row[-1]


def recognise(folder, models, model, language, name):
    started = time.monotonic()
    done = subprocess.run([TOOL, folder / f'{name}.wav', 'words', '--lang', language, '--model', models / f'ggml-{model}.bin',
                           '--vad-model', models / VAD, '--cache', folder / 'cache'], capture_output=True, check=True)
    return json.loads(done.stdout), time.monotonic() - started


def measure_words(folder, models, languages):
    for language in languages or LANGUAGES:
        said = words((folder / f'{language}.txt').read_text('utf-8'))
        row = {}
        for model in MODELS:
            heard, _ = recognise(folder, models, model, language, language)
            row[model] = round(100 * wrong(said, words(' '.join(w['text'] for w in heard['words']))) / len(said), 1)
        print(language, len(said), 'words', row, flush=True)


def measure_speed(folder, models, languages):
    for language in languages or SPEED_LANGUAGES:
        name = f'{language}-speed'
        with wave.open(str(folder / f'{name}.wav')) as sound:
            length = sound.getnframes() / RATE
        # The first round prepares the sound and reads each model from the disk.
        for model in MODELS:
            recognise(folder, models, model, language, name)
        times = {model: [] for model in MODELS}
        for _ in range(RUNS):
            for model in MODELS:
                times[model].append(recognise(folder, models, model, language, name)[1])
        print(language, f'{length:.0f} s of speech', {m: [round(t, 1) for t in ts] for m, ts in times.items()},
              'quicker than the largest', {m: round(statistics.median(times[MODELS[-1]]) / statistics.median(ts), 1) for m, ts in times.items()}, flush=True)


if __name__ == '__main__':
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    folder = Path(sys.argv[2]).resolve()
    if sys.argv[1] == 'fetch':
        folder.mkdir(parents=True, exist_ok=True)
        with ThreadPoolExecutor(3) as pool:
            for line in pool.map(lambda language: fetch(folder, language), sys.argv[3:] or LANGUAGES):
                print(line, flush=True)
    else:
        {'words': measure_words, 'speed': measure_speed}[sys.argv[1]](folder, Path(sys.argv[3]).resolve(), sys.argv[4:])
