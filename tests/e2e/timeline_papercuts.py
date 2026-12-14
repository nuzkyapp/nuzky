"""Manual timeline work without the small snags: the main track stays put when the first clip lands on an empty
timeline; music added with + while the playhead stands at the video's end starts at its start, on a track of its own
that scrolls into view; a sound dragged below the last track shows its ghost there and the timeline scrolls down to
make room; a clip dragged to the edge of the timeline scrolls it on; a trimmed edge stops at the clip beside it
instead of failing; a short clip moves from its middle; and Fit shows a two-hour video whole."""
import subprocess, time as clock

from PIL import Image

from e2e.harness import FIXTURES, flow, settled, wait

DRAG_TILE = """const tile = document.querySelector(`[aria-label='Add ${arguments[0]} at playhead']`).closest('.cursor-grab');
const b = tile.getBoundingClientRect();
const at = (type, x, y) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y});
const [x, y] = [b.left + b.width / 2, b.top + b.height / 3];
document.elementFromPoint(x, y).dispatchEvent(at('pointerdown', x, y));
window.dispatchEvent(at('pointermove', x + 20, y));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2]));"""
PRESS = """const [x, y, path] = arguments;
const at = (type, x, y) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y});
document.elementFromPoint(x, y).dispatchEvent(at('pointerdown', x, y));
for (const [px, py] of path) window.dispatchEvent(at('pointermove', px, py));"""
MOVE = "window.dispatchEvent(new PointerEvent('pointermove', {bubbles: true, button: 0, pointerId: 1, clientX: arguments[0], clientY: arguments[1]}))"
RELEASE = """window.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, button: 0, pointerId: 1,
  clientX: arguments[0], clientY: arguments[1]}))"""
BOX = "const b = document.querySelector(arguments[0])?.getBoundingClientRect(); return b ? [b.left, b.top, b.right, b.bottom] : null;"
SCROLL = "const el = document.querySelector('[data-timeline]'); return [el.scrollLeft, el.scrollTop];"
ADD = "document.querySelector(`[aria-label='Add ${arguments[0]} at playhead']`).click()"
PIP = """(() => { const st = window.__nuzky.store.getState();
  const asset = st.snap.project.assets.find((a) => a.name === arguments[0]);
  return st.edit({type: 'addPictureInPicture', assetId: asset.id, startUs: arguments[1], durationUs: 2000000}); })()"""
VIEW = "const el = document.querySelector('[data-timeline]'); el.scrollLeft = 0; el.scrollTop = 0;"


def clip_box(r, clip_id):
    return r.s.run(BOX, f"[data-clip-id='{clip_id}']")


def in_view(r, clip_id):
    """Whether the clip shows whole in the height of the timeline, below its ruler."""
    _, top, _, bottom = clip_box(r, clip_id)
    _, view_top, _, view_bottom = r.s.run(BOX, '[data-timeline]')
    return top >= view_top + 28 and bottom <= view_bottom


@flow('timeline-papercuts', 'The main track stays put when the first clip lands; music added at the video\'s end starts at '
      'its start on its own track, in view; a sound dragged below the last track shows its ghost there; dragging to the edge '
      'scrolls the timeline; a trim stops at its neighbour; a short clip moves from its middle; Fit shows a two-hour video')
def timeline_papercuts(r):
    whoosh_wav = r.work / 'whoosh.wav'
    long_mp4 = r.work / 'long.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-f', 'lavfi', '-i', 'sine=frequency=880:duration=1.5', str(whoosh_wav)], check=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=1:d=7200', '-c:v', 'libx264',
                    '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', str(long_mp4)], check=True)
    Image.new('RGB', (1280, 720), (230, 30, 30)).save(r.work / 'red.png')
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4', FIXTURES / 'music.mp3', whoosh_wav, r.work / 'red.png', long_mp4)
    clock.sleep(1)

    empty = r.s.run(BOX, "[data-track-id='main']")
    r.shot('1-empty')
    x, y = empty[0] + 200, (empty[1] + empty[3]) / 2
    r.s.run(DRAG_TILE, 'talk.mp4', x, y)
    clock.sleep(0.3)
    r.s.run(RELEASE, x, y)
    wait(lambda: len(r.track()) == 1, 10)
    settled(r)
    clock.sleep(0.3)
    landed = r.s.run(BOX, "[data-track-id='main']")
    r.shot('2-first-clip')
    r.check('the main track stays where it was when the first clip lands', abs(landed[1] - empty[1]) < 1, [empty, landed])

    r.s.run(ADD, 'wide.mp4')
    wait(lambda: len(r.track()) == 2, 10)
    r.seek(2_000_000)
    r.s.run("window.__nuzky.store.setState({panelTab: 'audio'})")
    clock.sleep(0.5)
    audio = lambda: [t for t in r.state()['tracks'] if t['kind'] == 'audio']
    r.s.run(ADD, 'whoosh.wav')
    wait(lambda: len(audio()) == 1, 10)
    whoosh = audio()[0]['clips'][0]
    r.seek(10**11)
    end = r.s.run('return window.__nuzky.store.getState().timeUs')
    r.s.run(ADD, 'music.mp3')
    wait(lambda: sum(len(t['clips']) for t in audio()) == 2, 10)
    settled(r)
    clock.sleep(0.3)
    music = next(c for t in audio() for c in t['clips'] if c['id'] != whoosh['id'])
    r.shot('3-music-added')
    r.check('music added with + while the playhead is at the video\'s end starts at its start', music['startUs'] == 0,
            {'playhead': end, 'music': music['startUs']})
    r.check('and goes on a track of its own beside the sound effect', len(audio()) == 2 and all(len(t['clips']) == 1 for t in audio()),
            [[c['startUs'] for c in t['clips']] for t in audio()])
    r.check('the music\'s new track scrolls into view', in_view(r, music['id']), [clip_box(r, music['id']), r.s.run(BOX, '[data-timeline]')])

    left, top, right, bottom = clip_box(r, whoosh['id'])
    view = r.s.run(BOX, '[data-timeline]')
    x0, y0 = (left + right) / 2, (top + bottom) / 2
    edge_y = view[3] - 4
    r.s.run(PRESS, x0, y0, [(x0, y0 + 10), (x0, edge_y)])
    clock.sleep(1.2)
    r.s.run(MOVE, x0, edge_y)
    clock.sleep(0.5)
    r.shot('4-drag-below-last-track')
    ghost = r.s.run(BOX, '[data-testid=new-audio-track]')
    last_row = r.s.run(BOX, f"[data-track-id='{audio()[-1]['id']}']")
    r.check('dragged below the last track, the sound\'s ghost shows under it', ghost is not None and ghost[1] >= last_row[3] - 1,
            {'ghost': ghost, 'last track': last_row})
    r.s.run(RELEASE, x0, edge_y)
    wait(lambda: len(audio()) == 3, 10)
    settled(r)
    clock.sleep(0.3)
    r.shot('5-on-a-new-track')
    moved = next(t for t in audio() if any(c['id'] == whoosh['id'] for c in t['clips']))
    r.check('dropped there, it goes on a new track under the others, in view', moved['id'] == audio()[-1]['id'] and in_view(r, whoosh['id']),
            [[c['id'] for c in t['clips']] for t in audio()])

    r.s.run('window.__nuzky.store.getState().select([]); window.__nuzky.store.getState().setZoom(200)')
    clock.sleep(0.5)
    r.s.run("const el = document.querySelector('[data-timeline]'); el.scrollLeft = 0;")
    clock.sleep(0.3)
    left, top, right, bottom = clip_box(r, music['id'])
    view = r.s.run(BOX, '[data-timeline]')
    x0, y0 = left + 60, (top + bottom) / 2
    edge_x = view[2] - 6
    end_left = r.s.run("const el = document.querySelector('[data-timeline]'); return el.scrollWidth - el.clientWidth;")
    r.s.run(PRESS, x0, y0, [(x0 + 10, y0), (edge_x, y0)])
    clock.sleep(1.5)
    scrolled = r.s.run(SCROLL)[0]
    r.shot('6-drag-to-the-edge')
    clock.sleep(6)
    held = r.s.run(SCROLL)[0]
    r.check('held at the edge, it scrolls no further than where the timeline ended', held <= end_left + 1, {'scrolled px': held, 'end': end_left})
    r.s.run(RELEASE, edge_x, y0)
    wait(lambda: next(c for t in audio() for c in t['clips'] if c['id'] == music['id'])['startUs'] > 0, 10)
    start = next(c for t in audio() for c in t['clips'] if c['id'] == music['id'])['startUs']
    reach = (edge_x - x0) / 200 * 1e6
    r.check('dragged to the right edge, the timeline scrolls on and the clip goes further than the pointer reached',
            scrolled > 200 and start > reach + 500_000, {'scrolled px': scrolled, 'start': start, 'pointer alone': round(reach)})

    r.s.call('window.__nuzky.store.getState().undo()')
    wait(lambda: next(c for t in audio() for c in t['clips'] if c['id'] == music['id'])['startUs'] == 0, 10)
    r.s.call(PIP, 'red.png', 0)
    r.s.call(PIP, 'red.png', 3_000_000)
    over = lambda: next((t for t in r.state()['tracks'] if t['kind'] == 'video' and t['id'] != 'main' and len(t['clips']) >= 1), None)
    wait(lambda: over() and len(over()['clips']) == 2, 10)
    r.s.run('window.__nuzky.store.getState().select([]); window.__nuzky.store.getState().setZoom(60)')
    clock.sleep(0.5)
    r.s.run(VIEW)
    clock.sleep(0.3)
    first = next(c for c in over()['clips'] if c['startUs'] == 0)
    left, top, right, bottom = clip_box(r, first['id'])
    y0 = (top + bottom) / 2
    r.s.run(PRESS, right - 3, y0, [(right + 10, y0), (right + 120, y0)])
    clock.sleep(0.4)
    r.shot('7-trim-stops-at-neighbour')
    r.s.run(RELEASE, right + 120, y0)
    wait(lambda: next(c for c in over()['clips'] if c['id'] == first['id'])['durationUs'] != 2_000_000, 5)
    trimmed = next(c for c in over()['clips'] if c['id'] == first['id'])
    r.check('a trim dragged past the clip beside it stops there, without an error', trimmed['durationUs'] == 3_000_000 and not r.errors(),
            {'duration': trimmed['durationUs'], 'errors': r.errors()})

    r.s.run('window.__nuzky.store.getState().select([]); window.__nuzky.store.getState().setZoom(8)')
    clock.sleep(0.6)
    r.s.run("const el = document.querySelector('[data-timeline]'); el.scrollLeft = 0; el.scrollTop = el.scrollHeight;")
    clock.sleep(0.3)
    left, top, right, bottom = clip_box(r, whoosh['id'])
    x0, y0 = (left + right) / 2, (top + bottom) / 2
    r.s.run(PRESS, x0, y0, [(x0 + 10, y0), (x0 + 40, y0)])
    clock.sleep(0.3)
    r.s.run(RELEASE, x0 + 40, y0)
    wait(lambda: next(c for t in audio() for c in t['clips'] if c['id'] == whoosh['id'])['startUs'] != whoosh['startUs'], 5)
    after = next(c for t in audio() for c in t['clips'] if c['id'] == whoosh['id'])
    r.shot('8-short-clip-moved')
    r.check(f'a {right - left:.0f} px wide sound clip dragged by its middle moves and keeps its length',
            after['durationUs'] == whoosh['durationUs'] and abs(after['startUs'] - whoosh['startUs'] - 5_000_000) < 300_000,
            {'before': whoosh, 'after': after})

    r.s.run("window.__nuzky.store.setState({panelTab: 'media'})")
    clock.sleep(0.3)
    r.seek(10**11)
    r.s.run(ADD, 'long.mp4')
    wait(lambda: len(r.track()) == 3, 10)
    r.s.run("document.querySelector('[aria-label=\"Fit timeline to view\"]').click()")
    clock.sleep(0.8)
    last = r.track()[-1]
    _, _, clip_right, _ = clip_box(r, last['id'])
    view = r.s.run(BOX, '[data-timeline]')
    zoom = r.s.run('return window.__nuzky.store.getState().zoom')
    r.shot('9-fit-long-video')
    r.check('Fit shows a two-hour video whole', clip_right <= view[2], {'zoom': zoom, 'clip end': clip_right, 'view end': view[2]})

    r.seek(10**11)
    r.s.run("window.__nuzky.store.setState({panelTab: 'audio'})")
    wait(lambda: r.s.run("return !!document.querySelector('#audio-tab-effects')"), 5)
    r.s.run("document.querySelector('#audio-tab-effects').click()")
    wait(lambda: r.s.run("return !!document.querySelector('[data-sound=\"nuzky:whoosh\"]')"), 5)
    known = {c['id'] for t in audio() for c in t['clips']}
    r.s.run("document.querySelector('[data-sound=\"nuzky:whoosh\"] button[aria-label^=\"Add\"]').click()")
    wait(lambda: len({c['id'] for t in audio() for c in t['clips']} - known) == 1, 10)
    added = [c for t in audio() for c in t['clips'] if c['id'] not in known]
    r.check('a sound effect from the library added at the video\'s end starts at its start too', added and added[0]['startUs'] == 0, added)
    r.check('no error toast', not r.errors(), r.errors())
