#!/usr/bin/env python3
"""Measures the caption models with Nuzky's own recognition, for docs/research/2026-12-23-caption-models.md and
2027-01-03-more-languages.md.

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
MODELS = ['small-q8_0', 'small', 'large-v3-turbo-q5_0']
VAD = 'ggml-silero-v5.1.2.bin'
FLEURS = 'https://huggingface.co/datasets/google/fleurs/resolve/main/data'
# Every language that both Whisper and FLEURS have.
LANGUAGES = dict(
    cs='cs_cz', sk='sk_sk', en='en_us', de='de_de', pl='pl_pl', es='es_419', fr='fr_fr', it='it_it', uk='uk_ua',
    af='af_za', am='am_et', ar='ar_eg', az='az_az', be='be_by', bg='bg_bg', bn='bn_in', bs='bs_ba', ca='ca_es', cy='cy_gb',
    da='da_dk', el='el_gr', et='et_ee', fa='fa_ir', fi='fi_fi', gl='gl_es', gu='gu_in', ha='ha_ng', he='he_il', hi='hi_in',
    hr='hr_hr', hu='hu_hu', hy='hy_am', id='id_id', ja='ja_jp', jw='jv_id', ka='ka_ge', kk='kk_kz', km='km_kh', kn='kn_in',
    ko='ko_kr', lb='lb_lu', ln='ln_cd', lo='lo_la', lt='lt_lt', lv='lv_lv', mi='mi_nz', mk='mk_mk', ml='ml_in', mn='mn_mn',
    mr='mr_in', ms='ms_my', mt='mt_mt', my='my_mm', ne='ne_np', nl='nl_nl', no='nb_no', oc='oc_fr', pa='pa_in', ps='ps_af',
    pt='pt_br', ro='ro_ro', ru='ru_ru', sd='sd_in', sl='sl_si', sn='sn_zw', so='so_so', sr='sr_rs', sv='sv_se', sw='sw_ke',
    ta='ta_in', te='te_in', tg='tg_tj', th='th_th', tl='fil_ph', tr='tr_tr', ur='ur_pk', uz='uz_uz', vi='vi_vn', yo='yo_ng',
    yue='yue_hant_hk', zh='cmn_hans_cn')
# Written without spaces between words, or as Korean with spaces people put differently, so their characters are compared.
SPACELESS = {'ja', 'km', 'ko', 'lo', 'my', 'th', 'yue', 'zh'}
# Whisper writes Serbian in the Latin alphabet, FLEURS in the Cyrillic one; the two match letter by letter.
SERBIAN = str.maketrans(dict(zip('абвгдђежзијклљмнњопрстћуфхцчџш', 'a b v g d đ e ž z i j k l lj m n nj o p r s t ć u f h c č dž š'.split())))
# Vowel points that Arabic and Hebrew leave out at will.
POINTS = re.compile('[\u0591-\u05bd\u05bf-\u05c7\u0640\u064b-\u0652\u0670\u200d]')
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


def words(text, language):
    """Lower-case words without punctuation, characters where no spaces part the words; the apostrophe and the hyphen split
    words on both sides alike. The vowel signs of Hindi, Thai and others belong to their letters, and a digit counts the
    same in every script."""
    if language == 'sr':
        text = text.lower().translate(SERBIAN)
    text = POINTS.sub('', unicodedata.normalize('NFKC', text).lower()).replace('\u200c', ' ' if language == 'fa' else '')
    plain = ''.join(str(unicodedata.digit(c)) if c.isdigit() else c if c.isalnum() or unicodedata.category(c)[0] == 'M' else ' '
                    for c in text)
    return list(''.join(plain.split())) if language in SPACELESS else plain.split()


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
        said = words((folder / f'{language}.txt').read_text('utf-8'), language)
        row = {}
        for model in os.environ.get('MODELS', ' '.join(MODELS)).split():
            heard, _ = recognise(folder, models, model, language, language)
            (folder / f'{language}-{model}.json').write_text(json.dumps(heard, ensure_ascii=False), 'utf-8')
            row[model] = round(100 * wrong(said, words(' '.join(w['text'] for w in heard['words']), language)) / len(said), 1)
        print(language, len(said), 'characters' if language in SPACELESS else 'words', row, flush=True)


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
