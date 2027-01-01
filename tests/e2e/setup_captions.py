"""Get set up's Captions model step on an empty install: the spoken language starts as Detect automatically, two
models with their size, state and the recommended one for the system's language, and Download gets everything the first
transcript in that language needs, with the percentage, Stop and resuming, Try again after a network failure and a free space check. The choice
and the step stay after a restart, and the first captions download nothing more. On the processor, where the recommended
model depends on the language, a model picked stays when the language changes. Settings › Models removes the model in use:
Nuzky chooses again and the captions made with it stay. Who used the model Fast is told once that it is gone, and its file
can be deleted. Czech is only the test's system language here."""
import json, os, subprocess, time

from e2e.harness import CLI, FIXTURES, MODELS, flow, missing_locale, press, share_recognition_lock, system_locale, wait
from e2e.home import focus_card, make, resize, wait_library
from e2e.setup import BOX, CLICK, FOCUS_TEXT, relaunch
from e2e.speech_model import TIMING as CS_TIMING, TIMING_PATH as CS_TIMING_PATH, Models

SMALL, TURBO, VAD = 'ggml-small.bin', 'ggml-large-v3-turbo-q5_0.bin', 'ggml-silero-v5.1.2.bin'
EN_TIMING = 'wav2vec2-base-960h.gguf'
# The addresses the app asks Hugging Face for, as in src-tauri/src/jobs.rs and ALIGN_MODELS in crates/analysis/src/align.rs.
EN_TIMING_PATH = f'/cstr/wav2vec2-base-960h-GGUF/resolve/7c025ea07cffc65b211b360e5865dfe59df7e8af/{EN_TIMING}'
# The one for every language but Czech and English.
TIMING = 'omniasr-ctc-300m-v2-q8_0.gguf'
TIMING_PATH = f'/cstr/omniASR-CTC-300M-v2-GGUF/resolve/fc3e3765175be5aaf0c9e75ed25a7e8843ef04d5/{TIMING}'
SMALL_PATH = f'/ggerganov/whisper.cpp/resolve/main/{SMALL}'
PATHS = {SMALL_PATH: MODELS / SMALL,
         f'/ggerganov/whisper.cpp/resolve/main/{TURBO}': MODELS / TURBO,
         f'/ggml-org/whisper-vad/resolve/main/{VAD}': MODELS / VAD,
         CS_TIMING_PATH: MODELS / CS_TIMING,
         EN_TIMING_PATH: MODELS / EN_TIMING,
         TIMING_PATH: MODELS / TIMING}
FREE_MB = 100
STEP = """const d = document.querySelector('[aria-labelledby=setup-title]');
if (!d) return null;
const panel = d.querySelector('[role=tabpanel]'), f = document.activeElement;
const lines = (el) => el.innerText.split('\\n').map((l) => l.trim()).filter((l) => l && !/^\\d$/.test(l));
return {
  panel: panel.querySelector('h3')?.textContent ?? null,
  language: panel.querySelector('select')?.value ?? null,
  cards: [...panel.querySelectorAll('[role=radiogroup] label')].map((l) => ({id: l.querySelector('input').value,
    checked: l.querySelector('input').checked, lines: lines(l)})),
  text: panel.innerText, status: panel.querySelector('[role=status]')?.innerText ?? null,
  alert: panel.querySelector('[role=alert]')?.innerText ?? null,
  buttons: [...d.querySelectorAll('footer button')].map((b) => b.textContent.trim()),
  rail: [...d.querySelectorAll('[role=tablist] [role=tab]')].map(lines), count: d.querySelector('#setup-count').textContent,
  focus: f?.getAttribute('role') === 'tab' ? 'tab' : f?.tagName === 'INPUT' ? 'radio ' + f.value : f?.tagName === 'SELECT' ? 'select'
    : f?.textContent.trim() || f?.getAttribute('aria-label') || f?.tagName,
};"""
# The footer and the chosen model in view inside the dialog, and the dialog inside the window.
FITS = """const d = document.querySelector('[aria-labelledby=setup-title]'), b = d.getBoundingClientRect();
const inside = (el) => { const e = el.getBoundingClientRect(); return e.width > 0 && e.left >= b.left && e.right <= b.right && e.top >= b.top && e.bottom <= b.bottom; };
const out = [...d.querySelectorAll('footer button'), d.querySelector('[role=radiogroup] label:has(input:checked)')].filter((el) => !inside(el)).map((el) => el.innerText);
if (b.top < 0 || b.bottom > innerHeight || b.left < 0 || b.right > innerWidth) out.push('the dialog leaves the window');
return out;"""
SET_LANGUAGE = """const s = document.querySelector('[aria-labelledby=setup-title] select');
s.value = arguments[0]; s.dispatchEvent(new Event('change', {bubbles: true}));"""
SETUP = "window.__nuzky.api.speechSetup(arguments[0]).then((s) => JSON.stringify(s))"
CHOSEN = "return window.__nuzky.speech.getState().model"


def mb(*names):
    """What Download offers for these files: each rounded on its own as the step lists it, at least 1 MB."""
    return sum(max(1, round((MODELS / name).stat().st_size / 1048576)) for name in names)


def before(r):
    (r.work / 'data/nuzky/models').mkdir(parents=True)
    share_recognition_lock(r.work / 'data/nuzky/models')
    r.models = Models(PATHS)
    r.env.update(NUZKY_MODEL_URL=f'http://127.0.0.1:{r.models.http.server_port}', NUZKY_TEST_FREE_MB=str(FREE_MB))
    system_locale(r, 'cs_CZ')


def step(r):
    return r.s.run(STEP, retries=3)


def job(r):
    return r.s.run("return window.__nuzky.store.getState().jobs['speech-model:setup'] ?? null")


def files(r):
    """Every file in the models folder with its size and when it last changed."""
    folder = r.work / 'data/nuzky/models'
    found = {}
    for p in sorted(folder.iterdir()):
        if p.name.endswith('.lock'):
            continue
        try:
            stat = p.stat()
        except FileNotFoundError:
            continue
        found[p.name] = (stat.st_size, stat.st_mtime_ns)
    return found


def card(d, model):
    return next((c for c in (d or {}).get('cards', []) if c['id'] == model), None)


def marked(d):
    return [c['id'] for c in (d or {}).get('cards', []) if 'Recommended' in c['lines']]


def small_window(r, name):
    """Screenshots the step in the smallest window and returns what of it does not fit."""
    if not resize(r, 1024, 640):
        return ['the window did not resize']
    time.sleep(0.5)
    out = r.s.run(FITS)
    r.shot(name)
    resize(r, 1440, 900)
    time.sleep(0.3)
    return out


def open_setup(r, first_start):
    if first_start:
        r.s.run(FOCUS_TEXT, 'Get set up', 'main')
        press('Return')
    else:
        r.s.run(CLICK, 'Get set up', 'nav[aria-label=Collections]')
    return wait(lambda: (d := step(r)) and d['cards'] and d, 10)


@flow('setup_captions', "Get set up's Captions model step downloads what the first transcript needs, with Stop, resuming, "
      'Try again and a free space check, and keeps the choice after a restart; the first captions download nothing; '
      'Settings removes the model in use and the captions stay',
      before=before, home=True, needs=lambda: missing_locale('cs_CZ'))
def setup_captions(r):
    try:
        run(r)
    finally:
        r.models.http.shutdown()
        r.models.http.server_close()


def run(r):
    d = open_setup(r, first_start=True)
    if not r.check('Get set up opens on Captions model with two models', d and d['panel'] == 'Captions model'
                   and [c['lines'][0] for c in d['cards']] == ['Balanced', 'Most accurate', 'ElevenLabs'], d):
        return
    r.check('opening puts the focus on the step in the rail, not on Download or Skip', d['focus'] == 'tab', d['focus'])
    r.check('the spoken language starts as Detect automatically, which goes with Czech, the system language, when unsure',
            d['language'] == 'auto' and "goes with Czech when it can't tell" in d['text'], d)
    sizes = [next((l for l in c['lines'] if l.endswith(' MB')), None) for c in d['cards'] if c['id'] != 'elevenlabs']
    r.check('each model shows the size of its file and that it is not downloaded', sizes == [f'{mb(SMALL)} MB', f'{mb(TURBO)} MB']
            and all('Not downloaded' in c['lines'] for c in d['cards'] if c['id'] != 'elevenlabs'), d['cards'])
    gpu = json.loads(r.s.call(SETUP, 'cs')['value'])['gpu']
    recommended = 'large-v3-turbo-q5_0'
    marked = [c['id'] for c in d['cards'] if 'Recommended' in c['lines']]
    r.check(f'Recommended marks the model for recognition on the {"GPU" if gpu else "processor"}, and the step starts on it',
            marked == [recommended] and card(d, recommended)['checked']
            and r.s.run("return window.__nuzky.speech.getState().model") == recommended, {'gpu': gpu, 'cards': d['cards']})
    lines = {c['id']: ' '.join(c['lines']) for c in d['cards']}
    facts = {m['id']: m for m in json.loads(r.s.call(SETUP, 'cs')['value'])['models']}
    r.check('each model says how many words it gets wrong in Czech, and Balanced how much quicker it is',
            all(f"{int(m['wordsWrong'] + 0.5)}% of words wrong" in lines[id] for id, m in facts.items())
            and f"{facts['small']['quicker']}× quicker" in lines['small'], lines)
    r.check('opening the step picks no model', json.loads(r.s.call(SETUP, 'cs')['value'])['picked'] is None)
    file, label = TURBO, 'Most accurate'
    full = mb(file, VAD, CS_TIMING)
    r.check(f'for Czech Download gets the word timing model too, {full} MB, and the line above it adds up to that size',
            d['buttons'] == [f'Download {full} MB', 'Skip']
            and f'Download gets the {label} model ({mb(file)} MB), the Czech word timing model ({mb(CS_TIMING)} MB), and the voice detector (1 MB).' in d['text'], d)
    r.shot('captions-step')
    out = small_window(r, 'captions-step-1024')
    r.check('in a 1024 x 640 window the chosen model and the footer stay in the dialog', out == [], out)

    r.s.run(SET_LANGUAGE, 'de')
    d = wait(lambda: (d := step(r)) and d['language'] == 'de' and d['buttons'][0] != f'Download {full} MB' and d, 5)
    r.check('in German Download gets the word timing model of the other languages',
            d and 'slightly off' not in d['text'] and d['buttons'][0] == f'Download {mb(file, VAD, TIMING)} MB'
            and f'Download gets the {label} model ({mb(file)} MB), the German word timing model ({mb(TIMING)} MB), and the voice detector (1 MB).' in d['text'], d)
    r.shot('captions-step-german')
    r.s.run(SET_LANGUAGE, 'cs')
    r.check('Czech is picked again', wait(lambda: (step(r) or {}).get('language') == 'cs', 5))
    r.s.run(f"document.querySelector('{BOX} [role=tab][aria-selected=true]').focus()")

    press('Tab')
    r.check('Tab goes from the rail to the spoken language', wait(lambda: step(r)['focus'] == 'select', 3), step(r)['focus'])
    press('Tab')
    r.check('then to the chosen model', wait(lambda: step(r)['focus'] == f'radio {recommended}', 3), step(r)['focus'])
    for _ in range(3):
        if step(r)['focus'] == 'radio small':
            break
        press('Up')
        time.sleep(0.2)
    d = step(r)
    balanced = mb(SMALL, VAD, CS_TIMING)
    r.check('the arrow keys pick Balanced, which Captions and Transcript now use', card(d, 'small')['checked']
            and r.s.run("return window.__nuzky.speech.getState().model") == 'small' and d['buttons'][0] == f'Download {balanced} MB', d)
    press('Tab')
    r.check('Tab goes on to Download', wait(lambda: step(r)['focus'] == f'Download {balanced} MB', 3), step(r)['focus'])
    press('Return')
    d = wait(lambda: (d := step(r)) and d['alert'] and d, 5)
    r.check(f'with {FREE_MB} MB free, Enter on Download says how much more space it needs and downloads nothing',
            d and f'Free up {balanced - FREE_MB} MB more' in d['alert'] and not job(r) and not r.models.requests and files(r) == {},
            {'step': d, 'requests': r.models.requests, 'files': files(r)})
    r.shot('no-space')

    r.env.pop('NUZKY_TEST_FREE_MB')
    relaunch(r)
    d = open_setup(r, first_start=True)
    r.check('after a restart the step is still to do, in Czech and on Balanced', d and d['language'] == 'cs'
            and card(d, 'small')['checked'] and d['rail'][0] == ['Captions model'] and d['buttons'] == [f'Download {balanced} MB', 'Skip'], d)

    r.models.fail.add(SMALL_PATH)
    r.s.run(FOCUS_TEXT, 'Download', f'{BOX} footer')
    press('Return')
    r.check('when the network fails, the download fails', wait(lambda: (job(r) or {}).get('status') == 'failed', 30), job(r))
    d = wait(lambda: (d := step(r)) and d['alert'] and d['focus'] == 'Try again' and d, 5)
    r.check('the step says the speech model could not be downloaded and offers Try again, which takes the focus',
            d and 'speech model could not be downloaded' in d['alert'] and d['buttons'] == ['Try again', 'Skip'], step(r))
    r.check('no toast repeats the error over Get set up', not r.errors(), r.errors())
    r.shot('failed')

    r.models.rate = 40 * 1024 * 1024
    press('Return')
    r.check('Enter on Try again downloads, with the percentage', wait(lambda: (j := job(r)) and j['status'] == 'running' and j['progress'] >= 0.01, 15), job(r))
    d = wait(lambda: (d := step(r)) and d['focus'] == 'Stop' and d, 3)
    r.check('the step shows the file being downloaded, the percentage and Stop, which takes the focus',
            d and 'Downloading speech model' in (d['status'] or '') and '%' in d['status'], step(r))
    r.check('the top bar shows the same download with its Stop', r.s.run("""const h = document.querySelector('header');
        return h.innerText.includes('Downloading speech model') && !!h.querySelector('button[aria-label="Stop downloading the speech model"]');"""))
    r.shot('downloading')
    out = small_window(r, 'downloading-1024')
    r.check('in a 1024 x 640 window the download fits too', out == [], out)
    started = time.monotonic()
    press('Return')
    r.check('Enter on Stop ends the download within three seconds', wait(lambda: (job(r) or {}).get('status') == 'cancelled', 3, 0.1)
            and time.monotonic() - started <= 3, job(r))
    part = r.work / 'data/nuzky/models' / (SMALL + '.part')
    r.check('a partial file stays to resume', part.exists() and 0 < part.stat().st_size < (MODELS / SMALL).stat().st_size)
    d = wait(lambda: (d := step(r)) and d['buttons'][0] == 'Resume download' and d['focus'] == 'Resume download' and d, 5)
    r.check('the step says it stopped and offers Resume download, which takes the focus', d and 'Stopped' in (d['status'] or ''), step(r))
    r.s.run(SET_LANGUAGE, 'de')
    left = round((MODELS / SMALL).stat().st_size / 1048576 - part.stat().st_size / 1048576)
    rest = f'Download gets the rest of the Balanced model ({left} MB), the German word timing model ({mb(TIMING)} MB), and the voice detector (1 MB).'
    d = wait(lambda: (d := step(r)) and rest in d['text'] and d, 5)
    r.check('in another language the line says only the rest of Balanced is left, and adds up to Download',
            d and d['buttons'][0] == f'Download {left + mb(TIMING) + 1} MB', step(r))
    r.s.run(SET_LANGUAGE, 'cs')
    r.check('back in Czech it offers Resume download again', wait(lambda: (d := step(r)) and d['buttons'][0] == 'Resume download', 5), step(r))
    r.s.run(FOCUS_TEXT, 'Resume download', f'{BOX} footer')

    r.models.rate = 60 * 1024 * 1024
    press('Return')
    r.check('Enter on Resume download goes on', wait(lambda: (job(r) or {}).get('status') == 'running', 10), job(r))
    resumed = wait(lambda: [q for q in r.models.requests if q['path'] == SMALL_PATH and q['range']], 10)
    r.check('the speech model goes on with a Range request from where it stopped', resumed and int(resumed[-1]['range'][6:-1]) > 0, r.models.requests)
    r.s.run(FOCUS_TEXT, 'Skip', f'{BOX} footer')
    press('Return')
    d = wait(lambda: (d := step(r)) and d['panel'] == 'Face and person models' and d, 5)
    r.check('Skip during the download marks the step Skipped and shows the next one', d and d['rail'][0] == ['Captions model', 'Skipped']
            and (job(r) or {}).get('status') == 'running', {'step': d, 'job': job(r)})
    r.check('the download goes on, and once it is done Captions model is done', wait(lambda: (job(r) or {}).get('status') == 'done', 120)
            and wait(lambda: ((step(r) or {}).get('rail') or [[]])[0] == ['Captions model', 'Done'], 5), {'step': step(r), 'job': job(r)})
    got = files(r)
    r.check('the speech model, the voice detector and the Czech word timing model are complete, with no partial file',
            {name: size for name, (size, _) in got.items()} == {n: (MODELS / n).stat().st_size for n in (SMALL, VAD, CS_TIMING)}, got)
    r.s.run(f"document.querySelector('{BOX} #setup-tab-captions').click()")
    d = wait(lambda: (d := step(r)) and d['panel'] == 'Captions model' and d['cards'] and d, 5)
    r.check('Captions model shows Balanced downloaded, nothing left to download, the header counts it and Next follows',
            d and d['count'] == '1 of 4 done' and d['buttons'] == ['Next'] and 'Downloaded' in card(d, 'small')['lines'], d)
    r.shot('done')

    r.s.run(SET_LANGUAGE, 'en')
    d = wait(lambda: (d := step(r)) and d['buttons'][0] == f'Download {mb(EN_TIMING)} MB' and d, 5)
    r.check('in English only its word timing model is left to download, and the line says so',
            d and f'Download gets the English word timing model ({mb(EN_TIMING)} MB).' in d['text'], step(r))
    r.models.fail.add(EN_TIMING_PATH)
    r.models.fail_delay = 3
    r.s.run(CLICK, 'Download', f'{BOX} footer')
    r.check('it starts', wait(lambda: (job(r) or {}).get('status') == 'running', 5), job(r))
    r.s.run(CLICK, 'Next', f'{BOX} footer')
    r.check('Next shows Face and person models while it downloads', wait(lambda: (step(r) or {}).get('panel') == 'Face and person models', 3), step(r))
    r.check('it fails there', wait(lambda: (job(r) or {}).get('status') == 'failed', 15), job(r))
    errors = wait(lambda: r.errors(), 3)
    r.check('with Captions model off screen, a toast says the word timing model could not be downloaded',
            errors and 'word timing model could not be downloaded' in errors[-1], errors)
    r.models.fail_delay = 0
    r.s.run("window.__nuzky.store.setState({toasts: []})")
    r.s.run(f"document.querySelector('{BOX} #setup-tab-captions').click()")
    r.check('Captions model shows the failure with Try again', wait(lambda: (d := step(r)) and d['cards'] and d['alert']
            and 'word timing model could not be downloaded' in d['alert'] and d['buttons'][0] == 'Try again', 5), step(r))
    r.s.run(SET_LANGUAGE, 'cs')
    r.check('Czech has nothing left to download', wait(lambda: (d := step(r)) and d['language'] == 'cs' and d['buttons'] == ['Next'], 5), step(r))

    make(r, 'reel.nuzky', 'First reel', [FIXTURES / 'first-reel.mov'], 0)
    downloaded, requests = files(r), len(r.models.requests)
    relaunch(r)
    wait_library(r)
    d = open_setup(r, first_start=False)
    r.check('after a restart Captions model is still done, on Balanced, with nothing to download', d and d['rail'][0] == ['Captions model', 'Done']
            and card(d, 'small')['checked'] and d['buttons'] == ['Next'] and r.s.run("return window.__nuzky.speech.getState().model") == 'small', d)
    press('Escape')
    r.check('Esc closes Get set up', wait(lambda: not step(r), 3))

    focus_card(r, 'First reel')
    press('Return')
    r.check('the project opens', wait(lambda: r.s.run("return window.__nuzky.store.getState().view") == 'editor', 20))
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    picked = wait(lambda: r.s.run("""const f = [...document.querySelectorAll('label')].find((l) => l.textContent.startsWith('Accuracy'));
        return f?.querySelector('select')?.value;"""), 5)
    r.check('the Captions panel uses Balanced', picked == 'small', picked)
    r.s.run("[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Generate captions')).click()")
    done = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'captions' and j['status'] != 'running'), None), 300, 1)
    r.check('the first captions finish', done and done['status'] == 'done', done)
    texts = [c['text'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']]
    r.check('and are on the timeline', len(texts) > 0, texts[:8])
    r.check('they downloaded nothing: no request reached the model server and no model file changed',
            len(r.models.requests) == requests and files(r) == downloaded, {'requests': r.models.requests[requests:], 'files': files(r)})
    r.shot('first-captions')
    r.check('no error toast', not r.errors(), r.errors())
    on_processor(r)


def on_processor(r):
    """Recognition on the processor, as on a computer without a graphics card Nuzky can use: Recommended moves with the
    language. Balanced, which writes nonsense in Czech, is used there only when picked, and a picked model stays."""
    r.env['NUZKY_TEST_SPEECH_CPU'] = '1'
    relaunch(r)
    wait_library(r)
    d = open_setup(r, first_start=False)
    r.check('on the processor, in Czech, Recommended marks Most accurate and the step says that it takes longer there',
            d and 'Most accurate takes longer on this computer.' in d['text']
            and marked(d) == ['large-v3-turbo-q5_0'], d)
    r.shot('processor-czech')
    pick = lambda model: r.s.run(f"document.querySelector('{BOX} input[value=\"{model}\"]').closest('label').click()")
    pick('large-v3-turbo-q5_0')
    r.check('a click picks Most accurate', wait(lambda: r.s.run(CHOSEN) == 'large-v3-turbo-q5_0', 3), r.s.run(CHOSEN))
    r.s.run(SET_LANGUAGE, 'en')
    d = wait(lambda: (d := step(r)) and d['language'] == 'en' and marked(d) == ['small'] and d, 5)
    time.sleep(0.4)
    r.check('in English Recommended moves to Balanced, which is much quicker there',
            d and 'Balanced is much quicker on this computer.' in d['text'], step(r))
    pick('small')
    r.check('a click picks Balanced', wait(lambda: r.s.run(CHOSEN) == 'small', 3), r.s.run(CHOSEN))

    relaunch(r)
    wait_library(r)
    d = open_setup(r, first_start=False)
    r.check('after a restart the step starts in English on Balanced, which Recommended marks', d and d['language'] == 'en'
            and marked(d) == ['small'] and card(d, 'small')['checked'], d)
    r.shot('processor-english')
    r.s.run(SET_LANGUAGE, 'cs')
    d = wait(lambda: (d := step(r)) and d['language'] == 'cs' and marked(d) == ['large-v3-turbo-q5_0'] and d, 5)
    r.check('in Czech Recommended moves to Most accurate', d, step(r))
    in_settings(r)
    fast_is_gone(r)


FAST = 'ggml-base.bin'
GONE = 'The captions model Fast is gone'


def fast_is_gone(r):
    """Who picked Fast and has its file, as an older Nuzky left them: one toast names the model captions use now, the next
    start says nothing, and Settings deletes the file."""
    data = r.work / 'data/nuzky'
    choice = json.loads((data / 'speech-model.json').read_text())
    (data / 'speech-model.json').write_text(json.dumps({**choice, 'model': 'base', 'told_retired': False}))
    (data / 'models' / FAST).write_bytes(bytes(147_951_465))
    told = lambda: [t['text'] for t in r.state()['toasts'] if GONE in t['text']]
    relaunch(r)
    wait_library(r)
    text = wait(told, 15)
    r.check('a toast says once that Fast is gone and that captions now use Most accurate', text and 'Captions now use Most accurate.' in text[0], text)
    r.check('which is what captions use', r.s.run(CHOSEN) == 'large-v3-turbo-q5_0', r.s.run(CHOSEN))
    r.shot('fast-gone')
    relaunch(r)
    wait_library(r)
    time.sleep(2)
    r.check('the next start says nothing', not told(), told())
    r.s.run("document.querySelector('header button[aria-label^=\"Settings\"]').click()")
    wait(lambda: r.s.run("return !!document.querySelector('#settings-tab-models')"), 5)
    r.s.run("document.querySelector('#settings-tab-models').click()")
    row = wait(lambda: r.s.run("return document.querySelector('[data-retired-model]')?.innerText"), 10)
    r.check('Settings offers to delete the file of Fast with its size', row and '141 MB' in row, row)
    r.shot('fast-file')
    r.s.run("document.querySelector('[data-retired-model] button').click()")
    r.check('which deletes it and the row with it', wait(lambda: FAST not in files(r) and not r.s.run("return !!document.querySelector('[data-retired-model]')"), 5), files(r))


PANE = "return document.querySelector('[data-setting=speech]')?.innerText ?? ''"
REMOVE = """const b = document.querySelector(`[data-setting=speech] button[aria-label^="Remove the ${arguments[0]} model"]`);
if (!b) return false; b.focus(); return true;"""
CAPTIONS = """return window.__nuzky.store.getState().snap.project.tracks.filter((t) => t.kind === 'text')
    .flatMap((t) => t.clips.map((c) => [c.startUs, c.durationUs, c.content.text]));"""


def listed(r):
    """The models as the command line lists them for the same data folder."""
    done = subprocess.run([str(CLI), 'speech-models', 'cs'], env={**os.environ, **r.env}, capture_output=True, text=True)
    return json.loads(done.stdout) if done.returncode == 0 else {'error': done.stderr}


def in_settings(r):
    """Most accurate and Balanced are downloaded, Balanced is picked and made the captions of First reel; removing it
    from Settings leaves the captions and gives the choice back to Nuzky."""
    os.link(MODELS / TURBO, r.work / 'data/nuzky/models' / TURBO)
    relaunch(r)
    wait_library(r)
    focus_card(r, 'First reel')
    press('Return')
    r.check('the project opens again', wait(lambda: r.s.run("return window.__nuzky.store.getState().view") == 'editor', 20))
    made = r.s.run(CAPTIONS)
    r.s.run("document.querySelector('header button[aria-label^=\"Settings\"]').click()")
    wait(lambda: r.s.run("return !!document.querySelector('#settings-tab-models')"), 5)
    r.s.run("document.querySelector('#settings-tab-models').click()")
    wait(lambda: 'Most accurate' in r.s.run(PANE), 10)
    pick = lambda model: r.s.run(f"document.querySelector('[data-setting=speech] input[value=\"{model}\"]').closest('label').click()")
    pick('small')
    text = wait(lambda: (t := r.s.run(PANE)) and 'You picked this model. Pick Most accurate to let Nuzky choose again.' in t and t, 5)
    r.check('Settings says for Czech how the models compare and where each is good',
            all(x in r.s.run(PANE) for x in ('words wrong in Czech · 3× quicker than Most accurate', 'Good in every language here')), r.s.run(PANE))
    r.check('Settings says that Balanced was picked and how to let Nuzky choose again', text, r.s.run(PANE))
    r.shot('settings-picked')
    seen = listed(r)
    r.check('the command line sees the same: Balanced picked, both downloaded', seen.get('picked_by_user') == 'small' and seen['used_without_model'] == 'small'
            and [m['downloaded'] for m in seen['models']] == [True, True], seen)
    r.check('Remove is offered on the model in use', r.s.run(REMOVE, 'Balanced'))
    press('Return')
    text = wait(lambda: (t := r.s.run(PANE)) and 'Balanced is removed. Captions now use Most accurate.' in t and t, 10)
    r.check('Enter removes it, and Captions use the other downloaded model', text and r.s.run(CHOSEN) == 'large-v3-turbo-q5_0', r.s.run(PANE))
    r.check('the keyboard goes to the row it was on', r.s.run("return document.activeElement?.value") == 'small', r.s.run("return document.activeElement?.outerHTML"))
    r.shot('settings-removed')
    seen = listed(r)
    r.check('its file is gone, and Nuzky chooses again', SMALL not in files(r) and seen.get('picked_by_user') is None and seen['used_without_model'] == 'large-v3-turbo-q5_0', seen)
    r.check('the captions made with it are the same', made and r.s.run(CAPTIONS) == made, r.s.run(CAPTIONS))
    press('Escape')
    r.check('no error toast at the end', not r.errors(), r.errors())
