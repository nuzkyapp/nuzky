"""Read aloud in the voiceover panel, for a creator who does not want to speak: the voices stand open by language until one
is picked, each heard without a download, and what a natural one needs is said before it is downloaded, where the computer
can run it, or why it cannot; with the real model in the fixtures' models folder, too large for CI, one reads a Czech text
with a number, whole and with its captions, and Stop ends it. The microphone stays closed, Stop during the download changes nothing, then the text goes on the timeline at the
playhead with captions of its words as one undo step. A Czech text is not read by an English voice: the panel offers a Czech one, which is heard before it is downloaded and downloaded only once its terms are
agreed to; stopped, it goes on where it was. Changed, it is read again at the same place and its captions follow; one
Undo takes that back. An agent has a commentary read aloud over MCP and undoing its run removes it."""
import time

from e2e.graphics import Models
from e2e.harness import FIXTURES, MACOS, MODELS, WINDOW, Bridge, flow, wait
from e2e.layout import resize

SOURCE = '/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29'
VOICE = 'voice-en-heart.bin'
QUESTION = 'dialog[aria-labelledby="voice-model-title"]'
PANEL = "document.querySelector('[data-voiceover]')"
CZECH_SOURCE = '/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/duration_predictor.onnx'
TERMS = 'dialog[aria-labelledby="choose-voice-model-title"]'
CZECH = 'Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí.'
NATURAL = ('moss-tts-local-v1.5-q8_0.gguf', 'wav2vec2-xls-r-300m-cs-250-q8_0.gguf')
NATURAL_NEEDS = '7 GB of memory' if MACOS else "7 GB of the graphics card's memory"
NATURAL_TEXT = 'Stříhat tohle video trvalo 3 týdny. A upřímně? Málem skončilo v koši.'
TEXT = 'We looked for this place all week. In the end our landlord showed it to us.'
CHANGED = 'We found this place on the very first day. The lady from the bakery on the corner showed it to us.'
START_US = 1_000_000


def setup(r):
    # Captions left their word timing model here, which a natural voice needs too: that is no download of the voice.
    (r.work / 'data/nuzky/models').mkdir(parents=True, exist_ok=True)
    (r.work / 'data/nuzky/models' / NATURAL[1]).symlink_to(MODELS / NATURAL[1])
    # Any bytes do, as the flow stops this download before it ends.
    half = r.work / 'czech-voice'
    half.write_bytes(bytes(3_700_147))
    r.models = Models({f'{SOURCE}/onnx/model_uint8f16.onnx': MODELS / 'kokoro-82m-v1.0-uint8f16.onnx',
                       f'{SOURCE}/voices/af_heart.bin': MODELS / VOICE,
                       CZECH_SOURCE: half})
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


def store(r, expression):
    return r.s.run(f'const s = window.__nuzky.store.getState(); return {expression}', retries=3)


def speech(r):
    """The clips read aloud: where they are and what they say."""
    return store(r, """s.snap.project.tracks.flatMap((t) => t.clips.map((c) => {
        const a = s.snap.project.assets.find((a) => a.id === c.content.assetId);
        return a?.speech ? {id: c.id, track: t.kind, startUs: c.startUs, durationUs: c.durationUs, name: a.name, ...a.speech} : null;
    })).filter(Boolean)""")


def captions(r):
    return store(r, """s.snap.project.tracks.filter((t) => t.name === 'Captions')
        .flatMap((t) => t.clips.map((c) => ({startUs: c.startUs, durationUs: c.durationUs, text: c.content.text, words: c.content.words})))""")


def panel(r):
    return r.s.run(f"""const p = {PANEL}; return p && {{mode: p.dataset.voiceover, text: p.innerText,
        add: p.querySelector('[data-add-speech]')?.getAttribute('aria-disabled') ?? null}}""", retries=3)


def click(r, selector):
    r.s.run('const b = document.querySelector(arguments[0]); b.focus(); b.click()', selector)


def write(r, selector, text):
    r.s.run("""const t = document.querySelector(arguments[0]); t.focus();
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(t, arguments[1]);
        t.dispatchEvent(new Event('input', {bubbles: true}))""", selector, text)


def undo(r):
    r.s.call('window.__nuzky.store.getState().undo()')


def voices(r):
    """The list of voices as it stands open, or None."""
    return r.s.run("""const l = document.querySelector('#read-aloud-voices'); return l && {text: l.innerText,
        ids: [...l.querySelectorAll('[data-pick-voice]')].map((b) => b.dataset.pickVoice)}""", retries=3)


def choose_language(r, root, language):
    r.s.run("""const s = document.querySelector(arguments[0] + ' [data-language]');
        s.value = [...s.options].find((o) => o.textContent === arguments[1]).value; s.dispatchEvent(new Event('change', {bubbles: true}))""", root, language)


def show_voices(r, language):
    if not voices(r):
        # Listed once Nuzky knows what this computer can run.
        wait(lambda: r.s.run("return !!document.querySelector('[data-voices-toggle], #read-aloud-voices')"), 30)
        if not voices(r):
            click(r, '[data-voices-toggle]')
        wait(lambda: voices(r), 5)
    choose_language(r, '#read-aloud-voices', language)


def pick(r, language, voice):
    show_voices(r, language)
    wait(lambda: voice in voices(r)['ids'], 5)
    click(r, f'[data-pick-voice="{voice}"]')
    wait(lambda: not voices(r), 5)


def natural_voices(r):
    """Those that sound like a person: listed with what they need where they run, and downloaded only on Download."""
    show_voices(r, 'Czech')
    list_ = wait(lambda: (v := voices(r)) and 'cs-klara' in v['ids'] and v, 5)
    natural = [v for v in ('cs-jakub', 'cs-eliska', 'cs-ondrej', 'cs-tereza') if v in list_['ids']]
    if not natural:
        r.check('where the natural voices do not run, the list says why', 'need a Mac with 16 GB' in list_['text'] or 'need a graphics card with 8 GB' in list_['text'] or 'Install Nuzky again' in list_['text'], list_)
        return
    r.check('the natural voices say what they need before anything is downloaded', len(natural) == 4 and '7.5 GB download' in list_['text']
            and NATURAL_NEEDS in list_['text'] and 'work on this' in list_['text'], list_)
    r.shot('read-aloud-voices-czech')
    label = lambda: r.s.run("return document.querySelector('#read-aloud-voices [data-voice-sample]').getAttribute('aria-label')")
    click(r, '#read-aloud-voices [data-voice-sample]')
    wait(lambda: label() == 'Stop the sample of Jakub', 10)
    r.shot('read-aloud-sample-playing')
    r.check('and are heard without a download', wait(lambda: label() == 'Stop the sample of Jakub', 10)
            and wait(lambda: label() == 'Play a sample of Jakub', 30) and not r.models.requests, [label(), r.models.requests])
    pick(r, 'Czech', 'cs-eliska')
    r.check('picking one downloads nothing', 'Download natural voices' in panel(r)['text'] and '7.5 GB' in panel(r)['text'] and not r.models.requests, panel(r))
    r.shot('read-aloud-natural-picked')
    click(r, '[data-get-voice]')
    asked = wait(lambda: r.s.run("const d = document.querySelector(arguments[0]); return d?.open ? d.innerText : ''", TERMS), 5)
    r.check('Download asks with its size and memory', asked and '7.5 GB' in asked and NATURAL_NEEDS in asked, asked)
    r.shot('read-aloud-natural-download')
    button(r, TERMS, 'Not now')
    r.check('Not now downloads nothing', not r.models.requests, r.models.requests)


def reads_naturally(r):
    (r.work / 'data/nuzky/models' / NATURAL[0]).symlink_to(MODELS / NATURAL[0])
    r.s.run('window.__nuzky.store.getState().select([])')
    click(r, '[data-voiceover-button]')
    wait(lambda: not panel(r), 5)
    click(r, '[data-voiceover-button]')
    wait(lambda: panel(r), 5)
    pick(r, 'Czech', 'cs-eliska')
    write(r, '[data-voiceover-script]', NATURAL_TEXT)
    wait(lambda: panel(r)['add'] != 'true', 10)
    before = len(speech(r))
    click(r, '[data-add-speech]')
    wait(lambda: r.s.run("return !!document.querySelector('[data-speech-job]')"), 5)
    time.sleep(3)
    r.shot('read-aloud-natural-reading')
    button(r, '[data-speech-job]', 'Stop')
    r.check('Stop ends a natural voice at once', wait(lambda: not r.s.run("return !!document.querySelector('[data-speech-job]')"), 3) and len(speech(r)) == before, speech(r))
    click(r, '[data-add-speech]')
    added = wait(lambda: len(s := speech(r)) == before + 1 and s, 240)
    mine = next((s for s in added or [] if s['voice'] == 'cs-eliska'), None)
    said = [c for c in captions(r) if mine and mine['startUs'] <= c['startUs'] < mine['startUs'] + mine['durationUs']]
    r.check('a natural voice reads the text whole, with captions as it is written', mine and 4_000_000 < mine['durationUs'] < 9_000_000
            and ' '.join(c['text'].replace('\n', ' ') for c in said) == NATURAL_TEXT, [mine, said])
    r.shot('read-aloud-natural-added')


def button(r, root, text):
    r.s.run("""[...document.querySelector(arguments[0]).querySelectorAll('button')]
        .find((b) => b.textContent.trim().startsWith(arguments[1])).click()""", root, text)


def czech_voice(r):
    sample = lambda: r.s.run("return document.querySelector('[data-voiceover] [data-voice-sample]').getAttribute('aria-label')")
    asked = lambda: r.s.run("const d = document.querySelector(arguments[0]); return d?.open ? d.innerText : ''", TERMS)
    download = lambda: r.s.run("""return [...document.querySelector(arguments[0]).querySelectorAll('button')]
        .find((b) => b.textContent.trim() === 'Download').getAttribute('aria-disabled')""", TERMS)
    if r.s.run("return !!document.querySelector('[data-other-voices]')"):
        click(r, '[data-other-voices]')
        r.check('a Czech text leads to the Czech voices', wait(lambda: (v := voices(r)) and 'cs-marek' in v['ids'], 5), voices(r))
    pick(r, 'Czech', 'cs-marek')
    picked = wait(lambda: 'Czech is not perfect' in (p := panel(r))['text'] and 'Download Marek' in p['text'] and p, 5)
    r.check('a Czech voice says what to expect of it and its size', picked and '399 MB' in picked['text'] and 'speaks only' not in picked['text'], panel(r))
    r.shot('read-aloud-marek')
    click(r, '[data-voiceover] [data-voice-sample]')
    r.check('it is heard without a download', wait(lambda: sample() == 'Stop the sample of Marek', 10)
            and wait(lambda: sample() == 'Play a sample of Marek', 20) and not r.models.requests, [sample(), r.models.requests])
    click(r, '[data-get-voice]')
    terms = wait(asked, 5)
    r.check('its terms come before the download', terms and 'a computer made the voice' in terms and 'posing as someone' in terms and download() == 'true', terms)
    r.shot('read-aloud-terms')
    r.models.rate = 500_000
    r.s.run("document.querySelector(arguments[0]).querySelector('input[type=checkbox]').click()", TERMS)
    wait(lambda: download() != 'true', 5)
    button(r, TERMS, 'Download')
    r.check('agreed to, it downloads with Stop', wait(lambda: 'Downloading the voice Marek' in panel(r)['text'], 10) and wait(lambda: r.models.requests, 10), panel(r))
    time.sleep(2)
    r.shot('read-aloud-marek-download')
    button(r, '[data-speech-job]', 'Stop')
    r.check('stopped, it can go on where it was', wait(lambda: 'Continue download' in panel(r)['text'] and 'of 399 MB downloaded' in panel(r)['text'], 10), panel(r))
    r.shot('read-aloud-marek-stopped')
    click(r, '[data-get-voice]')
    r.check('and goes on without asking again', wait(lambda: r.models.requests[-1]['range'], 10) and not asked(), r.models.requests)
    button(r, '[data-speech-job]', 'Stop')
    wait(lambda: 'Continue download' in panel(r)['text'], 10)
    r.models.rate, r.models.requests = 0, []
    pick(r, 'English', 'en-heart')


@flow('read-aloud', 'Read aloud: Stop during the download, a Czech voice offered for a Czech text and downloaded only after its terms, an English one on the timeline with captions on its words as one '
      'undo step, the text changed and read again at the same place, and an agent does the same over MCP', before=setup)
def read_aloud(r):
    r.import_media(FIXTURES / 'desk-talk.mp4')
    r.add_clip('desk-talk.mp4')
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(START_US)
    click(r, '[data-voiceover-button]')
    wait(lambda: panel(r), 5)
    r.s.run("[...document.querySelectorAll('[data-voiceover] [data-seg]')].find((b) => b.dataset.seg === 'read').click()")
    shown = wait(lambda: (p := panel(r)) and 'Voice' in p['text'] and p, 10)
    voiceover = lambda: r.s.run('const v = window.__nuzky.voiceover.getState(); return [v.phase, v.mode, v.microphone]')
    r.check('Read aloud keeps the microphone closed', shown and wait(lambda: voiceover() == ['ready', 'read', None], 5), voiceover())
    show_voices(r, 'English')
    r.check('the voices stand open until one is picked', voices(r) and 'en-heart' in voices(r)['ids'] and panel(r)['add'] == 'true', voices(r))
    r.shot('read-aloud-voices')
    natural_voices(r)
    pick(r, 'English', 'en-heart')
    r.check('the panel says what the first use downloads', wait(lambda: '115 MB' in panel(r)['text'], 5), panel(r))
    r.shot('read-aloud-empty')
    write(r, '[data-voiceover-script]', CZECH)
    refused = wait(lambda: 'This text is in Czech, and Heart speaks only English.' in panel(r)['text'], 5)
    listens = r.s.run("return document.querySelector('[data-listen]').getAttribute('aria-disabled')")
    r.check('a Czech text is not offered to an English voice', refused and panel(r)['add'] == listens == 'true' and not r.models.requests, panel(r))
    r.shot('read-aloud-czech')
    czech_voice(r)
    write(r, '[data-voiceover-script]', TEXT)
    wait(lambda: store(r, 's.snap.project.script') == TEXT, 5)
    wait(lambda: panel(r)['add'] != 'true', 5)
    r.shot('read-aloud-text')
    before = store(r, 's.snap.revision')
    r.models.rate = 12_000_000
    click(r, '[data-add-speech]')
    r.check('the download shows how far it is, with Stop', wait(lambda: 'Downloading the voice Heart' in panel(r)['text'], 10), panel(r))
    r.shot('read-aloud-download')
    r.s.run("[...document.querySelectorAll('[data-speech-job] button')].find((b) => b.textContent.trim() === 'Stop').click()")
    r.check('Stop ends it and changes nothing', wait(lambda: not r.s.run("return !!document.querySelector('[data-speech-job]')"), 10)
            and store(r, 's.snap.revision') == before and not speech(r), [panel(r), speech(r)])
    r.models.rate = 0

    r.s.run("document.querySelector('[data-voiceover] input[type=checkbox]').click()")
    click(r, '[data-add-speech]')
    added = wait(lambda: speech(r), 60)
    r.check('the speech is on an audio track at the playhead', added and [added[0][k] for k in ('track', 'startUs', 'text', 'voice')]
            == ['audio', START_US, TEXT, 'en-heart'], added)
    said = captions(r)
    words = ' '.join(c['text'].replace('\n', ' ') for c in said)
    inside = said and all(added[0]['startUs'] <= c['startUs'] < added[0]['startUs'] + added[0]['durationUs'] for c in said)
    r.check('the voices stay closed to the picked one', not voices(r), voices(r))
    r.check('its captions say the text as it is written, while it is said', words == TEXT and inside, said)
    r.check('no speech model was needed for them', all(SOURCE in q['path'] for q in r.models.requests), r.models.requests)
    wait(lambda: 'Read again' in panel(r)['text'], 5)
    r.shot('read-aloud-added')
    if resize(r, 1024, 640):
        r.shot('read-aloud-small')
    resize(r, *WINDOW)
    undo(r)
    r.check('one Undo takes the speech and its captions back, and the text is in the panel again',
            wait(lambda: not speech(r) and not captions(r) and store(r, 's.snap.project.script') == TEXT, 5), [speech(r), captions(r)])
    r.s.call('window.__nuzky.store.getState().redo()')

    r.s.run('window.__nuzky.store.getState().select([arguments[0]])', added[0]['id'])
    wait(lambda: r.s.run("return !!document.querySelector('[data-speech-text]')"), 5)
    write(r, '[data-speech-text]', CHANGED)
    wait(lambda: panel(r)['add'] != 'true', 5)
    r.shot('read-aloud-changed')
    click(r, '[data-add-speech]')
    again = wait(lambda: (s := speech(r)) and s[0]['text'] == CHANGED and s, 60)
    words = ' '.join(c['text'].replace('\n', ' ') for c in captions(r))
    r.check('changed text is read again in the same clip at the same place', again and len(again) == 1
            and [again[0]['id'], again[0]['startUs']] == [added[0]['id'], START_US], again)
    r.check('and its captions follow', words == CHANGED, words)
    r.shot('read-aloud-again')
    undo(r)
    r.check('one Undo brings back the words from before', wait(lambda: speech(r)[0]['text'] == TEXT, 5)
            and ' '.join(c['text'].replace('\n', ' ') for c in captions(r)) == TEXT, [speech(r), captions(r)])

    # Typed while the voice reads, the words wait for the next time.
    write(r, '[data-speech-text]', CHANGED)
    wait(lambda: panel(r)['add'] != 'true', 5)
    click(r, '[data-add-speech]')
    write(r, '[data-speech-text]', CHANGED + ' And one more thing.')
    wait(lambda: speech(r)[0]['text'] == CHANGED, 30)
    time.sleep(0.5)
    kept = r.s.run("return document.querySelector('[data-speech-text]').value")
    r.check('what is typed while the voice reads stays', kept == CHANGED + ' And one more thing.' and panel(r)['add'] != 'true', kept)
    undo(r)
    wait(lambda: speech(r)[0]['text'] == TEXT, 5)

    revision = store(r, 's.snap.revision')
    click(r, '[data-listen]')
    playing = lambda: r.s.run("return [...document.querySelectorAll('[data-voiceover] button')].some((b) => b.textContent.trim() === 'Stop')")
    r.check('Listen plays the speech and changes nothing', wait(playing, 20) and wait(lambda: not playing(), 30)
            and store(r, 's.snap.revision') == revision, revision)
    sample = lambda: r.s.run("return document.querySelector('[data-voice-sample]').getAttribute('aria-label')")
    click(r, '[data-voice-sample]')
    r.check('the voice says its sample and nothing changes', wait(lambda: sample() == 'Stop the sample of Heart', 20)
            and wait(lambda: sample().startswith('Play a sample'), 20) and store(r, 's.snap.revision') == revision, sample())

    r.wait_saved()
    # The agent needs the voice again, as on a computer where nobody used it yet.
    r.s.call("window.__nuzky.openSettings('models')")
    remove = "[data-settings] button[aria-label^='Remove Heart']"
    wait(lambda: r.s.run('return !!document.querySelector(arguments[0])', remove), 10)
    click(r, remove)
    models = r.work / 'data/nuzky/models'
    r.check('Settings removes the voices that share a model', wait(lambda: not any((models / name).exists() for name in ('kokoro-82m-v1.0-uint8f16.onnx', VOICE)), 5),
            r.s.run("return document.querySelector('[data-settings]').innerText"))
    r.key('Escape')
    wait(lambda: not r.s.run("return !!document.querySelector('[data-settings]')"), 5)
    bridge = Bridge(r, r.saved_project())
    run = bridge.call('begin_run', {'label': 'Add a commentary'})['run_id']
    job = bridge.call('add_speech', {'run_id': run, 'text': 'And now let us have a look inside.', 'voice': 'en-heart', 'start_us': 7_000_000, 'captions': True})
    asked = wait(lambda: r.s.run("const d = document.querySelector(arguments[0]); return d?.open ? d.innerText : ''", QUESTION), 10)
    r.check('the app asks before the agent gets a voice, with its size', asked and 'Download the voice Heart?' in asked and '115 MB' in asked, asked)
    r.shot('read-aloud-question')
    r.s.run("[...document.querySelector(arguments[0]).querySelectorAll('button')].find((b) => b.textContent.startsWith('Download')).click()", QUESTION)
    done = wait(lambda: (j := bridge.call('job', {'job_id': job['job_id'], 'action': 'wait'}))['status'] != 'running' and j, 60)
    r.check('an agent has a commentary read aloud', done and done['status'] == 'done' and done['result']['start_us'] == 7_000_000
            and done['result']['captions'] > 0 and len(speech(r)) == 2, done)
    r.shot('read-aloud-agent')
    r.check('the text waits while the AI edits', r.s.run("return document.querySelector('[data-voiceover] textarea').disabled") and panel(r)['add'] == 'true', panel(r))
    bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.call('undo_run', {'run_id': run})
    bridge.close()
    if all((MODELS / name).is_file() for name in NATURAL):
        undone = wait(lambda: len(speech(r)) == 1, 5)
        reads_naturally(r)
        undo(r)
        wait(lambda: undone and len(speech(r)) == 1, 5)
    r.check('undoing its run removes it with its captions', wait(lambda: len(speech(r)) == 1, 5)
            and ' '.join(c['text'].replace('\n', ' ') for c in captions(r)) == TEXT, [speech(r), captions(r)])
    r.check('no error toast', not r.errors(), r.errors())
