"""Split voice and background on a talking head with music recorded under it, whose voice and music are known. The first
time the app asks before downloading the model; Not now and Stop leave the project as it was. Then the clip's sound is two
clips on audio tracks that together play as before, hold the voice and the music apart, follow a cut and a new speed of
the picture, and go with one Undo. An agent does the same over MCP."""
import array, json, math, subprocess

from e2e.graphics import Models
from e2e.harness import CLI, MODELS, ROOT, Bridge, flow, press, wait

DIALOG = 'dialog[aria-labelledby="split-sound-model-title"]'
BUTTON = '[data-split-sound]'
SOURCE = ('/musetric/mel-band-roformer-duality-student-onnx/resolve/741b477ba585290d0a5ca6310ad44230be544c62/'
          'duality_student_core_t1100.onnx')
RATE = 48_000
SOUNDS = """const p = window.__nuzky.store.getState().snap.project;
    return p.tracks.filter((t) => t.kind === 'audio').flatMap((t) => t.clips.map((c) => ({id: c.id, stem: c.content.stem ?? 'full',
        startUs: c.startUs, durationUs: c.durationUs, sourceInUs: c.content.sourceInUs, speed: c.content.speed, volume: c.content.volume})))"""
CHIP = """return [...document.querySelectorAll('section[aria-label=Preview] [role=status]')].map((e) => e.innerText).join(' | ')"""


def setup(r):
    (r.work / 'data/nuzky/models').mkdir(parents=True, exist_ok=True)
    names = {SOURCE: 'duality_student_core_t1100.onnx', f'{SOURCE}.data': 'duality_student_core_t1100.onnx.data'}
    r.models = Models({url: MODELS / name for url, name in names.items()})
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


def samples(path):
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(path), '-vn', '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'],
                         capture_output=True, check=True).stdout
    return array.array('f', raw)


def closeness(wanted, heard):
    """How many dB the wanted sound is over everything else in `heard`."""
    n = min(len(wanted), len(heard))
    dot = sum(a * b for a, b in zip(wanted[:n:7], heard[:n:7]))
    power = sum(a * a for a in wanted[:n:7])
    gain = dot / power
    rest = sum((b - gain * a) ** 2 for a, b in zip(wanted[:n:7], heard[:n:7]))
    return 10 * math.log10(gain * gain * power / max(rest, 1e-12))


def render(r, name, change=None):
    """The timeline's sound as the export writes it, with `change` made to a copy of the project first."""
    r.wait_saved()
    project = json.loads(r.saved_project().read_text())
    if change:
        change(project)
    copy, out = r.work / f'{name}.json', r.work / f'{name}.mp4'
    copy.write_text(json.dumps(project))
    subprocess.run([str(CLI), 'render', str(copy), str(out), '360'], env=r.env, check=True, capture_output=True)
    return samples(out)


def only(stem):
    def change(project):
        for track in project['tracks']:
            track['clips'] = [c for c in track['clips'] if track['kind'] != 'audio' or c['content'].get('stem') == stem]
    return change


@flow('split-sound', 'Split voice and background: the app asks before the download, Not now and Stop change nothing, the two '
      'parts add up to the recording and hold the voice and the music apart, follow a cut and a speed of the picture, one Undo '
      'takes them back, and an agent splits over MCP', before=setup)
def split_sound(r):
    voice, music, talk = r.work / 'voice.wav', r.work / 'music.wav', r.work / 'talk-over-music.mov'
    ff = lambda *args: subprocess.run(['ffmpeg', '-v', 'error', '-y', *map(str, args)], check=True)
    sample = ROOT / 'assets/sample/spotlight-effect.mp4'
    ff('-ss', 5, '-t', 12, '-i', sample, '-vn', '-ac', 2, '-ar', RATE, '-c:a', 'pcm_f32le', voice)
    ff('-ss', 20, '-t', 12, '-i', ROOT / 'assets/sounds/dancing.ogg', '-af', 'volume=0.25', '-ac', 2, '-ar', RATE, '-c:a', 'pcm_f32le', music)
    ff('-ss', 5, '-t', 12, '-i', sample, '-i', voice, '-i', music, '-filter_complex', '[1][2]amix=inputs=2:normalize=0[a]',
       '-map', '0:v', '-map', '[a]', '-c:v', 'libx264', '-preset', 'veryfast', '-c:a', 'pcm_f32le', talk)
    r.import_media(talk)
    r.add_clip(talk.name)
    clip = r.track()[0]['id']
    r.focus_clip(clip)
    tab = "[...document.querySelectorAll('aside[aria-label=Inspector] [role=tab]')].find((t) => t.textContent === 'Audio')"
    r.s.run(f'{tab}.click()')
    wait(lambda: r.s.run(f"return !!document.querySelector('{BUTTON}')"), 5)
    whole = render(r, 'whole')
    r.shot('split-before')

    asked = lambda: r.s.run("const d = document.querySelector(arguments[0]); return d?.open ? d.innerText : ''", DIALOG)
    click = lambda selector: r.s.run(f"document.querySelector('{selector}').focus(); document.querySelector('{selector}').click()")
    click(BUTTON)
    text = wait(asked, 10)
    r.check('the first split asks before downloading and says the size', text and '219 MB' in text, text)
    r.shot('split-question')
    press('Escape')
    r.check('Escape closes the question', wait(lambda: not asked(), 5), asked())
    r.check('Not now leaves the sound whole and gets nothing', not r.s.run(SOUNDS) and not r.models.requests, r.models.requests)

    running = lambda: next((j for j in r.s.run('return Object.values(window.__nuzky.store.getState().jobs)')
                            if j['kind'] == 'split-sound' and j['status'] == 'running'), None)
    click(BUTTON)
    wait(asked, 10)
    press('Return')
    splitting = wait(lambda: (j := running()) and j['phase'] == 'Splitting voice and background' and j['progress'] > 0.1 and j, 90)
    r.check('Download gets the model and the split goes on by itself', splitting and not asked(), [r.s.run(CHIP), asked()])
    r.shot('split-running')
    r.s.run("""[...document.querySelectorAll('aside[aria-label=Inspector] button')].find((b) => b.textContent.trim() === 'Stop').click()""")
    r.check('Stop ends it within seconds', wait(lambda: not running(), 5))
    r.check('and leaves the sound whole', not r.s.run(SOUNDS), r.s.run(SOUNDS))

    click(BUTTON)
    parts = wait(lambda: (s := r.s.run(SOUNDS)) and len(s) == 2 and s, 90)
    r.check('the voice and the background are two clips on audio tracks', parts and [p['stem'] for p in parts] == ['voice', 'background'], parts)
    wait(lambda: 'own tracks' in r.s.run(CHIP), 5)
    r.shot('split-after')
    r.s.run("window.__nuzky.store.getState().select([arguments[0]])", parts[1]['id'])
    r.shot('split-background')
    both, spoken, played = render(r, 'both'), render(r, 'voice-only', only('voice')), render(r, 'music-only', only('background'))
    r.check('together they play as the recording did', closeness(whole, both) > 25, round(closeness(whole, both), 1))
    r.check('the voice is 12 dB clear of the music', closeness(samples(voice), spoken) > 12, round(closeness(samples(voice), spoken), 1))
    r.check('the music is 8 dB clear of the voice', closeness(samples(music), played) > 8, round(closeness(samples(music), played), 1))

    r.s.call("window.__nuzky.store.getState().edit({type: 'rippleDeleteRanges', ranges: [{startUs: 3000000, endUs: 5000000}], keepTrackIds: null})")
    first = r.track()[0]['id']
    r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], speed: 1.5})", first)
    picture = r.s.run("""return window.__nuzky.store.getState().snap.project.tracks[0].clips
        .map((c) => [c.startUs, c.durationUs, c.content.sourceInUs, c.content.speed])""")
    sounds = r.s.run(SOUNDS)
    follow = [[[s['startUs'], s['durationUs'], s['sourceInUs'], s['speed']] for s in sounds if s['stem'] == stem] for stem in ('voice', 'background')]
    r.check('both parts follow a cut and a new speed of the picture', len(picture) == 2 and follow == [picture, picture], [picture, follow])
    r.shot('split-cut')
    for _ in range(2):
        r.s.call('window.__nuzky.store.getState().undo()')
    r.s.call('window.__nuzky.store.getState().undo()')
    r.check('one Undo takes the split back', not r.s.run(SOUNDS) and r.s.run('return window.__nuzky.store.getState().snap.project.tracks[0].clips.map((c) => c.content.volume)') == [1], r.s.run(SOUNDS))

    bridge = Bridge(r, r.saved_project())
    run = bridge.call('begin_run', {'label': 'Turn the music down'})['run_id']
    job = bridge.call('split_voice', {'run_id': run, 'clip_ids': [clip]})['job_id']
    done = wait(lambda: (j := bridge.call('job', {'job_id': job, 'action': 'wait'}))['status'] != 'running' and j, 60)
    made = done and done['status'] == 'done' and done['result']['clips'][0]
    r.check('an agent splits the clip', made, done)
    bridge.call('apply_edits', {'run_id': run, 'request_id': 'quiet', 'edits': [{'type': 'updateClip', 'clipId': made['background'], 'volume': 0.2}]})
    bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.close()
    volumes = {s['stem']: round(s['volume'], 2) for s in r.s.run(SOUNDS)}
    r.check('and turns the background down alone', volumes == {'voice': 1, 'background': 0.2}, volumes)
    r.check('no error toast', not r.errors(), r.errors())
