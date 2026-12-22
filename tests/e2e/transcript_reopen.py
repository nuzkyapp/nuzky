"""Reopening a project keeps its transcript and the words the user corrected (#591). A Czech talk and the user's own
voice-over from Downloads are transcribed and one word is corrected; after a restart the panel reads as before. Then
the voice-over is gone from Downloads while Nuzky is closed: on the next start the talk's words and the correction
still show, a note says which file is missing with Relink…, and relinking it brings its words back."""
import json, shutil, subprocess, time

from e2e.harness import FIXTURES, Bridge, Session, close_window, flow, leave_editor, link_models, wait
from e2e.reel import MODEL, poll

TALK = FIXTURES / 'reel-2.mp4'
APPLY = '(done) => window.__nuzky.store.getState().setSnap(done.snapshot)'
WORDS = """return [...document.querySelectorAll('[role=listbox][aria-label=Transcript] [role=option][data-t]')]
    .filter((e) => !e.hasAttribute('aria-label')).map((e) => ({text: e.textContent.trim(), title: e.title || e.getAttribute('aria-description') || null}))"""
NOTE = """return [...document.querySelectorAll('[role=status], [role=alert]')].map((e) => e.textContent.trim()).filter(Boolean)"""
INTRO = "return !!document.querySelector('[data-transcribe]') && document.body.textContent.includes('Transcribe the timeline, then cut')"


def setup(r):
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))
    downloads = r.work / 'home/Downloads'
    downloads.mkdir(parents=True, exist_ok=True)
    # The user's own sound, as a voice-over saved from a phone: its speech is transcribed like the video's.
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(FIXTURES / 'reel-1.mp4'), '-vn', '-c:a', 'aac',
                    str(downloads / 'voice.m4a')], check=True)


def words(r):
    return r.s.run(WORDS, retries=3) or []


def view(r):
    return json.loads(r.s.call('window.__nuzky.api.transcriptView(3).then(JSON.stringify)')['value'])


def alive(r):
    try:
        r.s.run('return 1')
        return True
    except Exception:
        return False


def restart(r):
    leave_editor(r)
    close_window()
    r.check('the window closes', wait(lambda: not alive(r), 15))


def start(r):
    r.s.close()
    r.s = Session()
    wait(lambda: r.s.run('return !!window.__nuzky?.store.getState().snap', retries=3), 60)
    r.s.run("window.__nuzky.store.setState({view: 'editor', panelTab: 'transcript'})")


@flow('transcript-reopen', 'A transcript and its corrected word stay after reopening the project, also once a file whose '
      'sound plays is gone: the other words and the correction show, a note names the missing file with Relink…, and '
      'relinking brings its words back', before=setup)
def transcript_reopen(r):
    voice = r.work / 'home/Downloads/voice.m4a'
    r.import_media(TALK, voice)
    r.add_clip('reel-2.mp4')
    end = r.track()[-1]['startUs'] + r.track()[-1]['durationUs']
    added = r.s.call("""(() => { const st = window.__nuzky.store.getState();
        const asset = st.snap.project.assets.find((a) => a.name === 'voice.m4a');
        return st.edit({type: 'addClip', trackId: null, assetId: asset.id, startUs: arguments[0]}); })()""", end)
    r.check('the voice-over plays after the talk', added['ok'], added)
    r.s.run("localStorage.setItem('nuzky.speechLanguage', 'cs'); localStorage.setItem('nuzky.speechModel', arguments[0]);"
            "window.__nuzky.speech.setState({model: arguments[0], language: 'cs'})", MODEL)
    r.s.run("window.__nuzky.store.setState({panelTab: 'transcript'})")
    wait(lambda: r.s.run("return !!document.querySelector('[data-transcribe]')"), 20)
    r.s.run("document.querySelector('[data-transcribe]').click()")
    r.check('Transcribe timeline recognises both files', wait(lambda: len(words(r)) > 20 and not view(r)['untranscribed'], 600, 1),
            {'words': len(words(r)), 'jobs': r.state()['jobs']})

    first = view(r)
    word = first['words'][1]
    fixed = r.s.call(f'window.__nuzky.api.correctWords(arguments[0], arguments[1], arguments[2]).then({APPLY})', first['key'],
                     [{'i': 1, 'text': 'Opraveno', 'expected': word['text']}], r.state()['epoch'])
    r.check(f'the user corrects "{word["text"].strip()}" to "Opraveno"', fixed['ok'], fixed)
    corrected = wait(lambda: (lambda w: w if len(w) > 1 and w[1]['text'] == 'Opraveno' else None)(words(r)), 10)
    r.check('the panel shows the correction', corrected, words(r)[:3])
    before = words(r)
    r.shot('corrected')

    restart(r)
    start(r)
    r.check('after reopening, the transcript reads as before, the correction included',
            wait(lambda: words(r) == before, 30), {'before': before[:3], 'after': words(r)[:3], 'count': len(words(r))})
    r.shot('reopened')

    # Days later the voice-over is gone from Downloads, as a clean-up of the folder leaves it.
    restart(r)
    moved = r.work / 'home/Music/voice.m4a'
    moved.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(voice, moved)
    start(r)
    shown = wait(lambda: (lambda w: w if len(w) > 1 and w[1]['text'] == 'Opraveno' else None)(words(r)), 30)
    r.check('with the voice-over gone, the talk keeps its words and the correction', shown and len(words(r)) < len(before),
            {'shown': words(r)[:3], 'count': len(words(r)), 'intro': r.s.run(INTRO), 'notes': r.s.run(NOTE)})
    r.check('the panel does not ask to transcribe the timeline again', not r.s.run(INTRO), r.s.run(NOTE))
    notes = r.s.run(NOTE)
    r.check('a note says the voice-over is missing and offers Relink…',
            any('voice.m4a' in n and 'missing' in n for n in notes)
            and r.s.run("return [...document.querySelectorAll('button')].some((b) => b.textContent.trim() === 'Relink…')"),
            notes)
    r.shot('file-missing')

    bridge = Bridge(r, r.saved_project())
    try:
        unavailable = bridge.call('get_transcript', {}).get('unavailable')
        r.check('an agent reads that the voice-over is missing', [u['kind'] for u in unavailable or []] == ['missing'], unavailable)
        job = poll(bridge, bridge.call('transcribe', {'language': 'cs', 'model': MODEL}), 600)
        skipped = (job.get('result') or {}).get('skipped') or []
        r.check("an agent's transcribe leaves the missing file out instead of failing, and says so",
                job['status'] == 'done' and [s['error'].split(':')[0] for s in skipped] == ['MEDIA_MISSING'], job)
    finally:
        bridge.close()
    jobs = lambda: [j for j in r.state()['jobs'] if j['kind'] == 'transcript']
    done = len([j for j in jobs() if j['status'] != 'running'])
    r.s.run("document.querySelector('[aria-label=\"Transcribe again\"]').click()")
    job = wait(lambda: (lambda finished: finished[done] if len(finished) > done else None)([j for j in jobs() if j['status'] != 'running']), 600, 1)
    toasts = lambda: [t['text'] for t in r.state()['toasts']]
    toast = wait(lambda: next((t for t in toasts() if t.startswith('Transcript ready')), None), 10)
    r.check('Transcribe again recognises the talk and its toast says the voice-over is missing',
            job and job['status'] == 'done' and toast and 'voice.m4a is missing' in toast, {'job': job, 'toasts': toasts()})
    r.shot('transcribed-again')
    r.check('and the correction stays', wait(lambda: len(words(r)) > 1 and words(r)[1]['text'] == 'Opraveno', 20), words(r)[:3])

    asset = next(a for a in r.state()['assets'] if a['name'] == 'voice.m4a')
    relinked = r.s.call(f'window.__nuzky.api.relinkMedia(arguments[0], arguments[1], arguments[2]).then({APPLY})', asset['id'],
                        str(moved), r.state()['epoch'])
    r.check('relinking the voice-over where it is now works', relinked['ok'], relinked)
    r.check('and brings its words back beside the corrected talk', wait(lambda: words(r) == before, 30),
            {'count': len(words(r)), 'notes': r.s.run(NOTE)})
    r.shot('relinked')
    r.check('no error toast', not r.errors(), r.errors())
