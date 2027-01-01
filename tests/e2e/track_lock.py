import json, subprocess, time

from PIL import Image, ImageChops

from e2e.harness import CLI, FIXTURES, Bridge, flow, wait
from e2e.screens import resize

PRESS = """const el = document.querySelector(`[data-clip-id='${arguments[0]}']`);
const b = el.getBoundingClientRect();
const at = (type, x, dx) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1,
  clientX: b.left + x * b.width + dx, clientY: b.top + b.height / 2});
el.dispatchEvent(at('pointerdown', arguments[1], 0));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2] / 2));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2]));
window.dispatchEvent(at('pointerup', arguments[1], arguments[2]));"""
PIP = """(() => { const st = window.__nuzky.store.getState();
  const asset = st.snap.project.assets.find((a) => a.name === arguments[0]);
  return st.edit({type: 'addPictureInPicture', assetId: asset.id, startUs: arguments[1], durationUs: 2000000}); })()"""
TITLE = """window.__nuzky.store.getState().edit({type: 'addText', startUs: arguments[0], text: 'Title',
  style: {fontSize: 80, color: '#ffffff'}})"""
BUTTON = "const b = document.querySelector(`[aria-label^='${arguments[0]}']`); return b && [b.getAttribute('aria-label'), b.getAttribute('aria-pressed'), b.getAttribute('aria-disabled')]"
CLICK = "document.querySelector(`[aria-label^='${arguments[0]}']`).click()"
TRACKS = """return window.__nuzky.store.getState().snap.project.tracks.map((t) =>
  ({id: t.id, kind: t.kind, locked: !!t.locked, clips: t.clips.map((c) => [c.id, c.startUs, c.durationUs])}))"""
SELECTION = 'return window.__nuzky.store.getState().selection'
HEADERS = """const rows = [...document.querySelectorAll('[aria-label^="Lock "], [aria-label^="Unlock "]')].map((b) => b.closest('.sticky').getBoundingClientRect());
return {dpr: window.devicePixelRatio, left: Math.min(...rows.map((r) => r.left)), top: Math.min(...rows.map((r) => r.top)),
  right: Math.max(...rows.map((r) => r.right)), bottom: Math.max(...rows.map((r) => r.bottom))}"""
FIT = "document.querySelector('[aria-label=\"Fit timeline to view\"]').click()"
CUT_NAMES = """return [...document.querySelectorAll('[aria-label^="Lock "], [aria-label^="Unlock "]')].map((b) => b.closest('.sticky').querySelector('.truncate'))
  .filter((s) => s.scrollWidth > s.clientWidth).map((s) => s.textContent)"""


def tracks(r):
    return r.s.run(TRACKS, retries=3)


def clip(r, clip_id):
    return next(c for t in tracks(r) for c in t['clips'] if c[0] == clip_id)


def track_of(r, clip_id):
    return next(t for t in tracks(r) if any(c[0] == clip_id for c in t['clips']))


@flow('track-lock', 'The padlock in a track header locks it as one undo step: its clips do not select or trim, a main-track '
      'trim leaves them in place, an agent reads the lock and its edit is refused naming the track, a locked main track '
      'disables Split with the reason, the file says format 20 and the rendered frame is the same as unlocked')
def track_lock(r):
    Image.new('RGB', (640, 360), (230, 30, 30)).save(r.work / 'red.png')
    r.import_media(FIXTURES / 'talk.mp4', r.work / 'red.png')
    r.add_clip('talk.mp4')
    r.add_clip('talk.mp4')
    first, second = r.track()
    r.s.call(PIP, 'red.png', second['startUs'] + 500_000)
    r.s.call(TITLE, second['startUs'] + 500_000)
    if not r.check('a title and a picture sit over the second clip', wait(lambda: len(tracks(r)) == 3, 10), tracks(r)):
        return
    title = next(c[0] for t in tracks(r) if t['kind'] == 'text' for c in t['clips'])
    pip = next(c[0] for t in tracks(r) if t['kind'] == 'video' and t['id'] != 'main' for c in t['clips'])
    r.s.run("document.querySelector('[aria-label=\"Resize timeline\"]').focus()")
    for _ in range(8):
        r.key('ArrowUp')
    r.s.run(FIT)
    time.sleep(1)
    r.check('every track header has an open padlock', all(r.s.run(BUTTON, f'Lock {name}') for name in ('Text', 'Overlay', 'Main')),
            [r.s.run(BUTTON, f'Lock {name}') for name in ('Text', 'Overlay', 'Main')])
    r.shot('unlocked')

    r.s.run(CLICK, 'Lock Text')
    locked = wait(lambda: track_of(r, title)['locked'], 5)
    r.check('the padlock locks the title track and shows closed', locked and r.s.run(BUTTON, 'Unlock Text')[1] == 'true',
            r.s.run(BUTTON, 'Unlock Text'))
    time.sleep(0.5)
    r.shot('locked')
    (r.work / 'headers.json').write_text(json.dumps(r.s.run(HEADERS)))
    r.check('every track name shows whole beside its padlock', r.s.run(CUT_NAMES) == [], r.s.run(CUT_NAMES))
    size = r.s.run('return [window.innerWidth, window.innerHeight]')
    resize(r, 1024, 640)
    r.check('at 1024 x 640 too, the main track\'s name included', r.s.run(CUT_NAMES) == [], r.s.run(CUT_NAMES))
    r.shot('locked-1024x640')
    resize(r, *size)
    kept = clip(r, title)

    r.s.run(PRESS, pip, 0.5, 0)
    r.check('a click selects a clip of an unlocked track', wait(lambda: r.s.run(SELECTION) == [pip], 5), r.s.run(SELECTION))
    r.s.run(PRESS, title, 0.5, 0)
    r.check('a click on the locked title clears the selection instead of selecting it', wait(lambda: r.s.run(SELECTION) == [], 5),
            r.s.run(SELECTION))
    r.s.run(PRESS, title, 0.99, -60)
    time.sleep(0.5)
    r.check('dragging the locked title\'s edge trims nothing', clip(r, title) == kept, clip(r, title))
    r.s.run("document.querySelector(`[data-clip-id='${arguments[0]}']`).focus()", title)
    r.key('ArrowRight', altKey=True)
    said = wait(lambda: next((t for t in r.errors() if 'is locked' in t), None), 5)
    r.check('a nudge of the focused locked title says which track is locked', said and '“Text” is locked' in said, r.errors())
    r.check('and the title stays where it was', clip(r, title) == kept, clip(r, title))

    pip_at = clip(r, pip)
    r.s.run(PRESS, first['id'], 0.99, -80)
    trimmed = wait(lambda: r.track()[0]['durationUs'] < first['durationUs'] and r.track(), 5)
    cut = first['durationUs'] - trimmed[0]['durationUs'] if trimmed else 0
    r.check('trimming the first clip moves the unlocked picture over the second clip with it',
            trimmed and clip(r, pip)[1] == pip_at[1] - cut, [pip_at, clip(r, pip), cut])
    r.check('and leaves the locked title where it was', clip(r, title) == kept, [kept, clip(r, title)])
    time.sleep(0.5)
    r.shot('locked-after-trim')
    r.key('z', ctrlKey=True)
    r.check('Undo brings the trim back', wait(lambda: r.track()[0]['durationUs'] == first['durationUs'], 5), r.track())

    bridge = Bridge(r, r.saved_project())
    try:
        state = bridge.call('get_state', {})
        said = [t['id'] for t in state['tracks'] if t.get('locked')]
        r.check('get_state says the title track is locked', said == [track_of(r, title)['id']], said)
        run = bridge.call('begin_run', {'label': 'Remove the title'})['run_id']
        busy = wait(lambda: (b := r.s.run(BUTTON, 'Unlock Text')) and b[2] == 'true' and b, 10)
        r.check('while the AI edits the padlock is disabled with the reason', busy and busy[0] == 'Unlock Text: the AI is editing', busy)
        time.sleep(0.5)
        r.shot('ai-editing')
        answer = bridge.rpc('tools/call', {'name': 'apply_edits', 'arguments': {
            'run_id': run, 'request_id': 'delete', 'edits': [{'type': 'deleteClips', 'clipIds': [title]}]}})
        text = json.dumps(answer, ensure_ascii=False)
        r.check('the agent\'s delete of the locked title is refused, naming its track', '“Text” is locked' in text, text[:400])
        r.check('and the title is still there', clip(r, title) == kept, clip(r, title))
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'unlock',
                                    'edits': [{'type': 'updateTrack', 'trackId': track_of(r, title)['id'], 'locked': False}]})
        r.check('the agent unlocks the track with updateTrack', wait(lambda: not track_of(r, title)['locked'], 5), track_of(r, title))
        bridge.call('end_run', {'run_id': run, 'action': 'discard'})
    finally:
        bridge.close()
    r.check('discarding the run locks it again', wait(lambda: track_of(r, title)['locked'], 10), track_of(r, title))

    r.s.run(CLICK, 'Lock Main')
    wait(lambda: track_of(r, first['id'])['locked'], 5)
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(first['durationUs'] // 2)
    split = wait(lambda: (b := r.s.run(BUTTON, 'Split: unlock the Main track')) and b[2] == 'true' and b, 5)
    r.check('over a locked main track Split is disabled and says to unlock it', split, r.s.run(BUTTON, 'Split'))
    r.key('s')
    toast = wait(lambda: next((t['text'] for t in r.state()['toasts'] if 'Unlock the Main track' in t['text']), None), 5)
    r.check('and S says so', toast == 'Unlock the Main track to split it.', r.state()['toasts'])
    r.check('the main track is unchanged', r.track() == [first, second], r.track())
    time.sleep(0.5)
    r.shot('main-locked')

    r.key('z', ctrlKey=True)
    r.check('one Undo unlocks the main track', wait(lambda: not track_of(r, first['id'])['locked'], 5), track_of(r, first['id']))
    r.check('and keeps the title locked', track_of(r, title)['locked'], track_of(r, title))
    r.key('z', ctrlKey=True, shiftKey=True)
    r.check('Redo locks it again', wait(lambda: track_of(r, first['id'])['locked'], 5), track_of(r, first['id']))

    saved = lambda: json.loads(r.saved_project().read_text())
    locks = lambda: {t['id']: t.get('locked', False) for t in saved()['tracks']}
    r.check('the project file says format 20 and which tracks are locked',
            wait(lambda: saved().get('version') == 20 and any(a.get('addedMs', 0) > 0 for a in saved().get('assets', []))
                 and sum(locks().values()) == 2, 10),
            {'version': saved().get('version'), 'locked': locks()})

    file = saved()
    for t in file['tracks']:
        t.pop('locked', None)
    unlocked = r.work / 'unlocked.nuzky'
    unlocked.write_text(json.dumps(file))
    at = f"{(second['startUs'] + 1_000_000) / 1e6:.6f}"
    frames = {}
    for name, path in (('locked', r.saved_project()), ('unlocked', unlocked)):
        frames[name] = r.work / f'frame-{name}.png'
        done = subprocess.run([str(CLI), 'frame', str(path), at, str(frames[name]), '540'], env=r.env, capture_output=True, text=True)
        r.check(f'nuzky frame draws the {name} project without a warning', done.returncode == 0 and 'left out' not in done.stderr,
                done.stderr[-400:])
    a, b = (Image.open(frames[n]).convert('RGB') for n in ('locked', 'unlocked'))
    r.check('the locked project renders the same frame as unlocked, title and picture included',
            a.size == b.size and ImageChops.difference(a, b).getbbox() is None, [a.size, b.size])
