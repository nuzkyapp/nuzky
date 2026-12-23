"""Read aloud in the voiceover panel, for a creator who does not want to speak: the microphone stays closed, Stop during the download changes nothing, then the text goes on the timeline at the
playhead with captions of its words as one undo step. Changed, it is read again at the same place and its captions follow; one
Undo takes that back. An agent has a commentary read aloud over MCP and undoing its run removes it."""
import time

from e2e.graphics import Models
from e2e.harness import MODELS, ROOT, Bridge, flow, wait
from e2e.layout import resize

SOURCE = ('/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/cs/cs_CZ/jirka/medium/'
          'cs_CZ-jirka-medium.onnx')
QUESTION = 'dialog[aria-labelledby="voice-model-title"]'
PANEL = "document.querySelector('[data-voiceover]')"
TEXT = 'Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí.'
CHANGED = 'Tohle místo jsme našli hned první den. Ukázala nám ho paní z pekárny na rohu.'
START_US = 1_000_000


def setup(r):
    r.models = Models({SOURCE: MODELS / 'voice-cs-jirka.onnx'})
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


@flow('read-aloud', 'Read aloud: Stop during the download, a Czech text on the timeline with captions on its words as one '
      'undo step, the text changed and read again at the same place, and an agent does the same over MCP', before=setup)
def read_aloud(r):
    r.import_media(ROOT / 'assets/sample/spotlight-effect.mp4')
    r.add_clip('spotlight-effect.mp4')
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(START_US)
    click(r, '[data-voiceover-button]')
    wait(lambda: panel(r), 5)
    r.s.run("[...document.querySelectorAll('[data-voiceover] [data-seg]')].find((b) => b.dataset.seg === 'read').click()")
    shown = wait(lambda: (p := panel(r)) and 'Voice' in p['text'] and p, 10)
    voiceover = lambda: r.s.run('const v = window.__nuzky.voiceover.getState(); return [v.phase, v.mode, v.microphone]')
    r.check('Read aloud keeps the microphone closed', shown and wait(lambda: voiceover() == ['ready', 'read', None], 5), voiceover())
    r.s.run("""const s = document.querySelector('[data-read-aloud-voice]');
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(s, 'cs-jirka');
        s.dispatchEvent(new Event('change', {bubbles: true}))""")
    r.check('the panel says what the first use downloads', wait(lambda: '64 MB' in panel(r)['text'], 5), panel(r))
    r.shot('read-aloud-empty')
    write(r, '[data-voiceover-script]', TEXT)
    wait(lambda: store(r, 's.snap.project.script') == TEXT, 5)
    wait(lambda: panel(r)['add'] != 'true', 5)
    r.shot('read-aloud-text')
    before = store(r, 's.snap.revision')
    r.models.rate = 12_000_000
    click(r, '[data-add-speech]')
    r.check('the download shows how far it is, with Stop', wait(lambda: 'Downloading the voice Jirka' in panel(r)['text'], 10), panel(r))
    r.shot('read-aloud-download')
    r.s.run("[...document.querySelectorAll('[data-speech-job] button')].find((b) => b.textContent.trim() === 'Stop').click()")
    r.check('Stop ends it and changes nothing', wait(lambda: not r.s.run("return !!document.querySelector('[data-speech-job]')"), 10)
            and store(r, 's.snap.revision') == before and not speech(r), [panel(r), speech(r)])
    r.models.rate = 0

    r.s.run("document.querySelector('[data-voiceover] input[type=checkbox]').click()")
    click(r, '[data-add-speech]')
    added = wait(lambda: speech(r), 60)
    r.check('the speech is on an audio track at the playhead', added and [added[0][k] for k in ('track', 'startUs', 'text', 'voice')]
            == ['audio', START_US, TEXT, 'cs-jirka'], added)
    said = captions(r)
    words = ' '.join(c['text'].replace('\n', ' ') for c in said)
    inside = said and all(added[0]['startUs'] <= c['startUs'] < added[0]['startUs'] + added[0]['durationUs'] for c in said)
    r.check('its captions say the text as it is written, while it is said', words == TEXT and inside, said)
    r.check('no speech model was needed for them', len(r.models.requests) <= 2, r.models.requests)
    wait(lambda: 'Read again' in panel(r)['text'], 5)
    r.shot('read-aloud-added')
    if resize(r, 1024, 640):
        r.shot('read-aloud-small')
    resize(r, 1440, 900)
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
    write(r, '[data-speech-text]', CHANGED + ' A ještě něco.')
    wait(lambda: speech(r)[0]['text'] == CHANGED, 30)
    time.sleep(0.5)
    kept = r.s.run("return document.querySelector('[data-speech-text]').value")
    r.check('what is typed while the voice reads stays', kept == CHANGED + ' A ještě něco.' and panel(r)['add'] != 'true', kept)
    undo(r)
    wait(lambda: speech(r)[0]['text'] == TEXT, 5)

    revision = store(r, 's.snap.revision')
    click(r, '[data-listen]')
    playing = lambda: r.s.run("return [...document.querySelectorAll('[data-voiceover] button')].some((b) => b.textContent.trim() === 'Stop')")
    r.check('Listen plays the speech and changes nothing', wait(playing, 20) and wait(lambda: not playing(), 30)
            and store(r, 's.snap.revision') == revision, revision)
    # With the voice here, it says a sentence of its own.
    sample = lambda: r.s.run("return document.querySelector('[data-voice-sample]').getAttribute('aria-label')")
    click(r, '[data-voice-sample]')
    r.check('the voice says its sample and nothing changes', wait(lambda: sample() == 'Stop the sample', 20)
            and wait(lambda: sample().startswith('Play a sample'), 20) and store(r, 's.snap.revision') == revision, sample())

    r.wait_saved()
    # The agent needs the voice again, as on a computer where nobody used it yet.
    (r.work / 'data/nuzky/models/voice-cs-jirka.onnx').unlink()
    bridge = Bridge(r, r.saved_project())
    run = bridge.call('begin_run', {'label': 'Add a commentary'})['run_id']
    job = bridge.call('add_speech', {'run_id': run, 'text': 'A teď se podíváme dovnitř.', 'voice': 'cs-jirka', 'start_us': 7_000_000, 'captions': True})
    asked = wait(lambda: r.s.run("const d = document.querySelector(arguments[0]); return d?.open ? d.innerText : ''", QUESTION), 10)
    r.check('the app asks before the agent gets a voice, with its size', asked and 'Download a voice?' in asked and '64 MB' in asked, asked)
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
    r.check('undoing its run removes it with its captions', wait(lambda: len(speech(r)) == 1, 5)
            and ' '.join(c['text'].replace('\n', ' ') for c in captions(r)) == TEXT, [speech(r), captions(r)])
    r.check('no error toast', not r.errors(), r.errors())
