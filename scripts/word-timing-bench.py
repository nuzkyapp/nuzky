#!/usr/bin/env python3
"""Measures how far word times are from where the words are said, for docs/research/2027-01-02-word-timing.md.

  scripts/word-timing-bench.py split <folder> <corpus> [languages]       the recordings of speech-models-bench.py, one file a sentence with its text
  scripts/word-timing-bench.py score <folder> <reference> <times.json> <language>   how far the times are from the reference

The reference is what the Montreal Forced Aligner, which knows the exact text, says of the corpus: one CSV a sentence.
"""
import array, csv, difflib, importlib.util, json, statistics, sys, wave
from pathlib import Path

spec = importlib.util.spec_from_file_location('bench', Path(__file__).with_name('speech-models-bench.py'))
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)
RATE = bench.RATE


def sentences(folder, language):
    """The samples of each sentence with where it starts: the recordings are joined with a second of zeros."""
    with wave.open(str(folder / f'{language}.wav')) as sound:
        samples = array.array('h', sound.readframes(sound.getnframes()))
    texts = (folder / f'{language}.txt').read_text('utf-8').split('\n')
    found, start, zeros = [], 0, 0
    for i, sample in enumerate(samples):
        zeros = zeros + 1 if sample == 0 else 0
        if zeros == RATE:
            found.append((start, samples[start:i + 1 - RATE]))
            start = i + 1
            zeros = 0
    if len(found) != len(texts):
        sys.exit(f'{language}: {len(found)} sentences and {len(texts)} texts')
    return list(zip(found, texts))


def split(folder, corpus, languages):
    for language in languages:
        out = corpus / language
        out.mkdir(parents=True, exist_ok=True)
        offsets = []
        for i, ((start, samples), text) in enumerate(sentences(folder, language)):
            with wave.open(str(out / f'{i:03}.wav'), 'wb') as sound:
                sound.setparams((1, 2, RATE, 0, 'NONE', ''))
                sound.writeframes(samples.tobytes())
            (out / f'{i:03}.lab').write_text(text, 'utf-8')
            offsets.append(start / RATE)
        (corpus / f'{language}.json').write_text(json.dumps(offsets))
        print(language, len(offsets), 'sentences', flush=True)


def score(reference, times, language):
    offsets = json.loads((reference / f'{language}.json').read_text())
    said = []
    for i, offset in enumerate(offsets):
        file = reference / f'{language}-aligned' / f'{i:03}.csv'
        if not file.exists():
            continue
        for row in csv.DictReader(file.open(encoding='utf-8')):
            if row['Type'] == 'words' and (word := bench.words(row['Label'], language)):
                said.append((''.join(word), offset + float(row['Begin']), offset + float(row['End'])))
    heard = [(''.join(bench.words(w['text'], language)), w['start_us'] / 1e6, w['end_us'] / 1e6) for w in json.loads(Path(times).read_text())['words']]
    match = difflib.SequenceMatcher(None, [w[0] for w in said], [w[0] for w in heard], autojunk=False)
    off = [(abs(heard[b + k][1] - said[a + k][1]), abs(heard[b + k][2] - said[a + k][2])) for a, b, n in match.get_matching_blocks() for k in range(n)]
    off = [pair for pair in off if pair[0] < 5]
    row = {}
    for name, values in (('start', [p[0] for p in off]), ('end', [p[1] for p in off])):
        values.sort()
        row[name] = {'median_ms': round(statistics.median(values) * 1000), 'p90_ms': round(values[len(values) * 9 // 10] * 1000),
                     'over_100_ms_percent': round(100 * sum(v > .1 for v in values) / len(values), 1)}
    return {'words': len(off), 'of': len(said), **row}


if __name__ == '__main__':
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    if sys.argv[1] == 'split':
        split(Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4:] or ['sk', 'de', 'pl', 'es', 'fr', 'it', 'uk', 'pt', 'cs', 'en'])
    else:
        print(sys.argv[5], json.dumps(score(Path(sys.argv[3]), sys.argv[4], sys.argv[5])))
