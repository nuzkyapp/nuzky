"""Putting a picture over the video: the empty lane above the main track says where a picture goes once one is dragged,
and takes it."""
import time

from PIL import Image

from e2e.harness import FIXTURES, Bridge, flow, wait


def project(r):
    return r.s.run('return window.__nuzky.store.getState().snap.project', retries=3)


def placed(r, asset_id):
    """(track index, clip) of every clip of the asset off the main track."""
    return [(i, c) for i, t in enumerate(project(r)['tracks']) if i > 0 for c in t['clips'] if c['content'].get('assetId') == asset_id]


ZOOM = 60
# Presses the middle of a media tile and drags it to `arguments[1]`, `arguments[2]`, without letting go.
DRAG_TILE = """const tile = document.querySelector(`[aria-label='Add ${arguments[0]} at playhead']`).closest('.cursor-grab');
const b = tile.getBoundingClientRect();
const at = (type, x, y) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y});
const [x, y] = [b.left + b.width / 2, b.top + b.height / 3];
document.elementFromPoint(x, y).dispatchEvent(at('pointerdown', x, y));
window.dispatchEvent(at('pointermove', x + 20, y));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2]));"""
RELEASE = """window.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, button: 0, pointerId: 1,
  clientX: arguments[0], clientY: arguments[1]}))"""
PRESS = """const [x, y, path] = arguments;
const at = (type, x, y) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y});
document.elementFromPoint(x, y).dispatchEvent(at('pointerdown', x, y));
for (const [px, py] of path) window.dispatchEvent(at('pointermove', px, py));"""
RECT = """const el = document.querySelector(`[data-clip-id='${arguments[0]}']`); const b = el.getBoundingClientRect();
return [b.left, b.top, b.right, b.bottom, el.closest('[role=listbox]').getBoundingClientRect().bottom];"""
LANE = "const l = document.querySelector('[data-testid=overlay-lane]'); return l && [l.getBoundingClientRect().top, l.getBoundingClientRect().bottom, l.textContent]"


@flow('overlay-lane', 'Over a talking head on the main track, an empty lane says where a picture over the video goes once one is dragged; a '
      'picture dragged there lights it up and lands over the video at the drop line on a track above the main one')
def overlay_lane(r):
    Image.new('RGB', (1280, 720), (230, 30, 30)).save(r.work / 'red.png')
    r.import_media(FIXTURES / 'talk.mp4', r.work / 'red.png')
    r.add_clip('talk.mp4')
    red = next(a['id'] for a in r.state()['assets'] if a['name'] == 'red.png')
    main = r.track()
    r.s.run('const st = window.__nuzky.store.getState(); st.select([]); st.seek(0); st.setZoom(arguments[0])', ZOOM)
    lane = wait(lambda: r.s.run(LANE), 5)
    if not r.check('an empty lane above the main track keeps room but says nothing while nothing is dragged', lane and lane[2] == '', lane):
        return
    main_top = r.s.run("return document.querySelector(`[data-clip-id='${arguments[0]}']`).getBoundingClientRect().top", main[0]['id'])
    r.check('the lane sits right above the main track', lane[1] <= main_top, [lane, main_top])
    time.sleep(0.5)
    r.shot('lane-idle')
    for kind, text in (('audio', ''), ('video', 'Drag a video or picture here to put it over the video')):
        r.s.run("window.__nuzky.store.setState({fileDrag: {x: 5, y: 5, kind: arguments[0], several: false}})", kind)
        said = wait(lambda: (l := r.s.run(LANE)) and l[2] == text and l, 3)
        r.check(f'{"sound" if kind == "audio" else "a video"} dragged in from the desktop {"leaves the lane blank" if kind == "audio" else "makes the lane say what goes there"}',
                said and abs(said[0] - lane[0]) < 1, [r.s.run(LANE), lane])
        if kind == 'video':
            time.sleep(0.3)
            r.shot('lane')
    r.s.run('window.__nuzky.store.setState({fileDrag: null})')
    r.check('once the drag ends the lane goes blank again', wait(lambda: r.s.run(LANE)[2] == '', 3), r.s.run(LANE))

    left = r.s.run("return document.querySelector(`[data-clip-id='${arguments[0]}']`).getBoundingClientRect().left", main[0]['id'])
    x, y = left + 2 * ZOOM, (lane[0] + lane[1]) / 2
    r.s.run(DRAG_TILE, 'red.png', x, y)
    hot = wait(lambda: (l := r.s.run(LANE)) and l[2] == 'Drop to put it over the video', 5)
    r.check('dragged over it, the lane says the picture will go over the video', hot, r.s.run(LANE))
    line = r.s.run("return document.querySelector('[data-testid=drop-line]')?.getBoundingClientRect().left ?? null")
    r.check('the drop line shows where it will start', line is not None and abs(line - x) < 2, [line, x])
    time.sleep(0.3)
    r.shot('lane-drag')
    r.s.run(RELEASE, x, y)

    found = wait(lambda: placed(r, red) or None, 10)
    if not r.check('the picture lands on a track right above the main track', found and found[0][0] == 1, found):
        return
    clip = found[0][1]
    r.check('it starts at the drop line and lasts 3 s', abs(clip['startUs'] - 2_000_000) < 2e6 / ZOOM and clip['durationUs'] == 3_000_000,
            (clip['startUs'], clip['durationUs']))
    t = clip['content']['transform']
    r.check('it covers the picture as Overlay does', (t['x'], t['y'], t['scale']) == (0, 0, 1) and not clip['content'].get('shape'), t)
    r.check('the talking head\'s clip stays as it was', r.track() == main)
    r.check('the new track takes the lane\'s place', wait(lambda: r.s.run(LANE) is None, 5))
    r.s.run('window.__nuzky.store.getState().select([])')
    time.sleep(0.5)
    r.shot('lane-dropped')

    r.key('z', ctrlKey=True)
    r.check('one undo removes the picture and brings the lane back', wait(lambda: not placed(r, red) and r.s.run(LANE) is not None, 5))

    # Files from the desktop over the middle of the talking head: one video offers to replace it, several never do,
    # as several dropped there go in one after another.
    talk_left, talk_top, talk_right, talk_bottom, _ = r.s.run(RECT, main[0]['id'])
    mid = ((talk_left + talk_right) / 2, (talk_top + talk_bottom) / 2)
    chip = lambda: r.s.run("return document.querySelector(`[data-clip-id='${arguments[0]}']`).textContent.includes('Replace')", main[0]['id'])
    for several, expect in ((False, True), (True, False)):
        r.s.run("window.__nuzky.store.setState({fileDrag: {x: arguments[0], y: arguments[1], kind: 'video', several: arguments[2]}})", *mid, several)
        shown = wait(lambda: chip() == expect or None, 3)
        r.check(f'{"several videos" if several else "one video"} from the desktop over a clip {"never offer" if several else "offers"} to replace it', shown, chip())
    r.s.run('window.__nuzky.store.setState({fileDrag: null})')

    # Under the AI lock the lane says why and takes nothing.
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Edit'})['run_id']
        r.check('the app shows the AI lock', wait(lambda: r.state()['aiRun'], 5))
        lane = wait(lambda: r.s.run(LANE), 5)
        if lane:
            y = (lane[0] + lane[1]) / 2
            r.s.run(DRAG_TILE, 'red.png', x, y)
            said = wait(lambda: (l := r.s.run(LANE)) and l[2].startswith('AI is editing'), 5)
            r.check('dragged over under the lock, the lane says why it takes nothing and does not light up', said, r.s.run(LANE))
            r.shot('lane-locked')
            r.s.run(RELEASE, x, y)
            time.sleep(1)
            r.check('and dropping there adds nothing', not placed(r, red))
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    wait(lambda: not r.state()['aiRun'], 5)

    # A picture put on the main track by mistake goes up onto the lane, under a title above the main track.
    r.s.call("window.__nuzky.store.getState().edit({type: 'addText', startUs: 0, text: 'Hook', style: {fontSize: 80, color: '#ffffff'}})")
    r.add_clip('red.png')
    title = next(i for i, t in enumerate(project(r)['tracks']) if t['kind'] == 'text')
    shot = next(c for c in project(r)['tracks'][0]['clips'] if c['content'].get('assetId') == red)
    lane = wait(lambda: r.s.run(LANE), 5)
    if not r.check('with a title above the main track the lane still shows, between them', lane, r.s.run(LANE)):
        return
    clip_left, clip_top, _, clip_bottom, _ = r.s.run(RECT, shot['id'])
    sx, sy = clip_left + 20, (clip_top + clip_bottom) / 2
    ly = (lane[0] + lane[1]) / 2
    r.s.run(PRESS, sx, sy, [[sx + 2, sy - 10], [sx, ly]])
    lit = wait(lambda: (l := r.s.run(LANE)) and l[2] == 'Drop to put it over the video', 5)
    r.check('a picture dragged up from the main track lights the lane up', lit, r.s.run(LANE))
    time.sleep(0.3)
    r.shot('lane-clip-drag')
    r.s.run(RELEASE, sx, ly)
    moved = wait(lambda: placed(r, red) or None, 10)
    tracks = project(r)['tracks']
    r.check('it goes onto a new track right above the main track', moved and tracks[moved[0][0]]['kind'] == 'video' and moved[0][0] == 1, moved)
    r.check('it keeps its time and the main track closes the gap', moved and moved[0][1]['startUs'] == shot['startUs'] and r.track() == main,
            [moved and moved[0][1]['startUs'], shot['startUs']])
    r.check('the title stays on its own track', any(t['kind'] == 'text' and t['clips'] for t in tracks), title)
    r.check('no error toast', not r.errors(), r.errors())
