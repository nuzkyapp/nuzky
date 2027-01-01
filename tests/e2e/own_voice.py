"""A voice of the creator's own from Read aloud, with a stand-in microphone that plays an artificial voice reading what
the panel shows (NUZKY_FAKE_MICROPHONE, debug builds): the microphone stays closed until the models are here, a recording
of another text makes no voice and leaves nothing behind. With the real model, Ming 3.0, in the fixtures' models
folder, which is too large for CI, the text read as shown becomes a voice that reads aloud, an agent reads with it, and
deleting it leaves nothing of it."""
import os, platform, shutil, subprocess, sys, time

import numpy as np

from e2e.harness import FIXTURES, MODELS, TARGET, Bridge, flow, link_models, wait
from e2e.layout import resize
from e2e.read_aloud import button, captions, click, panel, show_voices, speech, voices as listed, write

RATE = 48_000
MODEL, SIZE = 'ming-3.0-tts-0.5b-q8_0.gguf', 1_742_280_896
REAL = (MODELS / MODEL).is_file()
OTHER = 'We looked for this place all week. In the end our landlord showed it to us, and we stayed there until the evening.'
TEXT = 'We looked for this place all week. In the end our landlord showed it to us.'


def setup(r):
    link_models(r)
    (r.work / 'mic.f32').write_bytes(bytes(RATE * 4))
    r.env['NUZKY_FAKE_MICROPHONE'] = str(r.work / 'mic.f32')


def said(r, text):
    """The microphone hears an artificial voice say `text`; answers how long that takes."""
    home = r.work / 'reader'
    shutil.rmtree(home, ignore_errors=True)
    (home / 'data').mkdir(parents=True)
    (home / 'data/models').symlink_to(MODELS)
    env = {**os.environ, 'NUZKY_DATA_DIR': str(home / 'data'), 'HOME': str(home), 'XDG_CACHE_HOME': str(home / 'cache')}
    program = TARGET / 'debug/nuzky'
    subprocess.run([program, 'new', home / 'reader.json'], env=env, check=True, capture_output=True)
    subprocess.run([program, 'read-aloud', home / 'reader.json', text, '--voice', 'en-heart'], env=env, check=True, capture_output=True)
    [sound] = (home / 'data/recordings').glob('*.wav')
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(sound), '-f', 'f32le', '-ac', '1', '-ar', str(RATE), '-'], capture_output=True, check=True).stdout
    samples = np.concatenate([np.zeros(RATE // 2, np.float32), np.frombuffer(raw, np.float32), np.zeros(RATE * 5, np.float32)])
    (r.work / 'mic.next').write_bytes(samples.astype('<f4').tobytes())
    return len(samples) / RATE - 5


def record(r, length):
    # The stand-in plays in a loop: silence first, so the recording holds none of what it played before.
    (r.work / 'quiet').write_bytes(bytes(RATE * 4))
    os.replace(r.work / 'quiet', r.work / 'mic.f32')
    time.sleep(0.5)
    click(r, '[data-own-voice-record]')
    wait(lambda: 'I read it all' in panel(r)['text'], 5)
    os.replace(r.work / 'mic.next', r.work / 'mic.f32')
    time.sleep(3)
    r.shot('own-voice-recording')
    time.sleep(max(0, length - 2.5))
    # The second click of a double one falls on what took the button's place.
    r.s.run("document.querySelector('[data-own-voice-stop]').click(); requestAnimationFrame(() => document.querySelector('[data-own-voice] button:last-of-type')?.click())")


def voices(r):
    folder = r.work / 'data/nuzky/own-voices'
    return sorted(folder.glob('*.json')) if folder.is_dir() else []


def left_behind(r):
    """Files with the sample or the voice in them, wherever Nuzky writes."""
    return [str(p) for place in ('data', 'cache') for p in (r.work / place).rglob('*') if p.is_file() and ('own-' in p.name or p.name.startswith(('voiceover-', 'sound-preview')))]


def model_removed(r, models):
    """Removes the model in Settings under the open panel, which then has nothing to listen for."""
    r.s.call("window.__nuzky.openSettings('models')")
    remove = '[data-own-voice-model] button'
    there = 'return !!document.querySelector(arguments[0])'
    wait(lambda: r.s.run(there, remove), 10)
    r.s.run('document.querySelector(arguments[0]).click()', remove)
    r.check('Settings removes its model', wait(lambda: not (models / MODEL).exists(), 10) and wait(lambda: not r.s.run(there, remove), 5),
            r.s.run("return document.querySelector('[role=dialog][data-settings]').innerText"))
    heard = lambda: r.s.call('window.__nuzky.api.voiceoverState().then((s) => s.microphone)')['value']
    r.check('which closes the microphone', wait(lambda: heard() is None, 5), heard())


@flow('own-voice', "A voice of one's own: the microphone stays closed until the models are here, another text than the one shown makes no voice, "
      'and with the real models the text shown becomes one that reads aloud, also for an agent, and can be deleted', before=setup)
def own_voice(r):
    models = r.work / 'data/nuzky/models'
    r.import_media(FIXTURES / 'desk-talk.mp4')
    r.add_clip('desk-talk.mp4')
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(1_000_000)
    click(r, '[data-voiceover-button]')
    wait(lambda: panel(r), 5)
    r.s.run("[...document.querySelectorAll('[data-voiceover] [data-seg]')].find((b) => b.dataset.seg === 'read').click()")
    wait(lambda: listed(r), 10)
    show_voices(r, 'English')
    offered = wait(lambda: (own := listed(r)['text'].partition('Your own voice')[2]) and own, 10) or ''
    if 'A computer voice that sounds like you' not in offered:
        r.check('where it does not run, the list says why', 'A voice of your own needs' in offered or 'Install Nuzky again' in offered, offered)
        return
    entry = lambda: r.s.run("return !!document.querySelector('[data-own-voice-open]')")
    r.check('the list offers it with what it downloads', wait(entry, 10) and 'GB download' in listed(r)['text'].split('Your own voice')[1].split('Light voices')[0], listed(r))
    r.s.run("document.querySelector('[data-own-voice-open]').scrollIntoView({block: 'center'})")
    r.shot('own-voice-entry')
    click(r, '[data-own-voice-open]')
    voiceover = lambda: r.s.run('const v = window.__nuzky.voiceover.getState(); return [v.phase, v.mode, v.microphone]')
    r.check('it says what it downloads and the microphone stays closed', wait(lambda: 'needs a one-time download' in panel(r)['text'] and 'GB of memory' in panel(r)['text'], 10)
            and voiceover() == ['ready', 'own', None], [panel(r), voiceover()])
    r.shot('own-voice-download')
    r.s.run("document.querySelector('[data-voiceover] button[aria-label=\"Back to Read aloud\"]').click()")
    wait(lambda: voiceover()[1] == 'read', 5)
    if REAL:
        os.link(MODELS / MODEL, models / MODEL)
    else:
        with open(models / MODEL, 'wb') as file:
            file.truncate(SIZE)
    if not entry():
        show_voices(r, 'English')
        wait(entry, 10)
    click(r, '[data-own-voice-open]')
    r.check('with the models here the microphone opens', wait(lambda: voiceover() == ['ready', 'own', 'Test microphone'], 10), voiceover())
    shown = wait(lambda: (t := r.s.run("return document.querySelector('[data-own-voice-text]')?.innerText ?? ''")).startswith('I agree') and t, 5)
    r.shot('own-voice-ready')

    record(r, said(r, OTHER))
    error = wait(lambda: r.s.run("return document.querySelector('[data-own-voice-error]')?.textContent ?? ''"), 120)
    r.check('another text makes no voice, and the panel says why', error and 'in which you agree' in error and not voices(r), error)
    r.check('and nothing of the recording is left', not left_behind(r), left_behind(r))
    r.shot('own-voice-refused')
    if resize(r, 1024, 640):
        r.shot('own-voice-small')
    resize(r, 1440, 900)
    if not REAL:
        model_removed(r, models)
        return

    record(r, said(r, shown.replace('\n', ' ')))
    wait(lambda: r.s.run("return !!document.querySelector('[data-speech-job]')"), 5)
    time.sleep(1)
    r.shot('own-voice-making')
    made = wait(lambda: voices(r), 240)
    picked = wait(lambda: voiceover()[1] == 'read' and 'computer voice made from your recording' in panel(r)['text'], 120)
    r.check('the text shown becomes a voice, picked and named a computer voice', made and picked and voiceover()[2] is None, [panel(r), voiceover()])
    r.shot('own-voice-made')
    voice = made[0].stem
    r.check('the recording is in no file', all(voice in path for path in left_behind(r)), left_behind(r))

    click(r, '[data-voiceover] [data-voice-sample]')
    r.check('it is heard', wait(lambda: any('sound-preview' in path for path in left_behind(r)), 20), left_behind(r))
    write(r, '[data-voiceover-script]', TEXT)
    wait(lambda: panel(r)['add'] != 'true', 5)
    r.s.run("document.querySelector('[data-voiceover] input[type=checkbox]').click()")
    click(r, '[data-add-speech]')
    added = wait(lambda: speech(r), 240)
    r.check('it reads aloud with captions on its words', added and added[0]['voice'] == voice
            and ' '.join(c['text'].replace('\n', ' ') for c in captions(r)) == TEXT, [added, captions(r)])
    time.sleep(1)
    r.shot('own-voice-added')
    r.wait_saved()
    r.check('the project holds the name of the voice alone', made[0].read_text()[80:200] not in r.saved_project().read_text())

    bridge = Bridge(r, r.saved_project())
    run = bridge.call('begin_run', {'label': 'Add a commentary'})['run_id']
    job = bridge.call('add_speech', {'run_id': run, 'text': 'And now let us have a look inside.', 'voice': voice, 'start_us': 7_000_000})
    done = wait(lambda: (j := bridge.call('job', {'job_id': job['job_id'], 'action': 'wait'}))['status'] != 'running' and j, 240)
    r.check('an agent reads with it', done and done['status'] == 'done' and len(speech(r)) == 2, done)
    bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.close()

    r.s.call("window.__nuzky.openSettings('models')")
    wait(lambda: r.s.run("return !!document.querySelector('[data-own-voice-row]')"), 10)
    r.s.run("document.querySelector('[data-own-voice-row]').scrollIntoView({block: 'center'})")
    time.sleep(0.5)
    r.shot('own-voice-settings')
    button(r, '[data-own-voice-row]', 'Delete…')
    wait(lambda: 'for good' in r.s.run("return document.querySelector('[data-own-voice-row]').innerText"), 5)
    r.shot('own-voice-delete')
    r.s.run("document.querySelector('[data-own-voice-row] button[aria-label$=\"for good\"]').click()")
    r.check('deleted, nothing of the voice is left', wait(lambda: not voices(r), 10) and not [p for p in left_behind(r) if voice in p or 'sound-preview' in p], left_behind(r))
    r.check('and the speech on the timeline stays', len(speech(r)) == 2, speech(r))
    r.key('Escape')
    wait(lambda: not r.s.run("return !!document.querySelector('[data-settings]')"), 5)
    show_voices(r, 'English')
    click(r, '[data-own-voice-open]')
    wait(lambda: voiceover()[2], 10)
    model_removed(r, models)
