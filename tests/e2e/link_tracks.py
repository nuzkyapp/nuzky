"""Link tracks in the timeline toolbar. Linked, as every project starts, trimming or deleting a main-track clip cuts its
time from the sound detached under it and moves the title and picture over the clip after it; unlinked, they all stay
where they are, with Q too. Undo and Redo bring back both the cut and the switch."""
import json, time

from PIL import Image

from e2e.harness import FIXTURES, flow, wait

# Presses a clip just inside its right edge and drags that edge `arguments[1]` px along the timeline, then lets go.
TRIM_RIGHT = """const el = document.querySelector(`[data-clip-id='${arguments[0]}']`);
const b = el.getBoundingClientRect();
const at = (type, dx) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1,
  clientX: b.right - 3 + dx, clientY: b.top + b.height / 2});
el.dispatchEvent(at('pointerdown', 0));
window.dispatchEvent(at('pointermove', arguments[1] / 2));
window.dispatchEvent(at('pointermove', arguments[1]));
window.dispatchEvent(at('pointerup', arguments[1]));"""
PIP = """(() => { const st = window.__nuzky.store.getState();
  const asset = st.snap.project.assets.find((a) => a.name === arguments[0]);
  return st.edit({type: 'addPictureInPicture', assetId: asset.id, startUs: arguments[1], durationUs: 2000000}); })()"""
TITLE = """window.__nuzky.store.getState().edit({type: 'addText', startUs: arguments[0], text: 'Title',
  style: {fontSize: 80, color: '#ffffff'}})"""
LINK = "document.querySelector('[data-track-link]').click()"
PRESSED = "return document.querySelector('[data-track-link]').getAttribute('aria-pressed')"
UNLINKED = 'return !!window.__nuzky.store.getState().snap.project.unlinked'
FIT = "document.querySelector('[aria-label=\"Fit timeline to view\"]').click()"


def others(r):
    """Every clip off the main track, as its track, start and length."""
    return sorted((t['id'], c['startUs'], c['durationUs']) for t in r.state()['tracks'] if t['id'] != 'main' for c in t['clips'])


@flow('link-tracks', 'Linked tracks follow a trimmed or deleted main-track clip; unlinked, the detached sound, the title and '
      'the picture over it stay in place, with Q too, and Undo and Redo bring back the cut and the switch')
def link_tracks(r):
    Image.new('RGB', (640, 360), (230, 30, 30)).save(r.work / 'red.png')
    r.import_media(FIXTURES / 'talk.mp4', r.work / 'red.png')
    r.add_clip('talk.mp4')
    r.add_clip('talk.mp4')
    first, second = r.track()
    r.s.call("window.__nuzky.store.getState().edit({type: 'detachAudio', clipId: arguments[0]})", first['id'])
    r.s.call(PIP, 'red.png', second['startUs'] + 500_000)
    r.s.call(TITLE, second['startUs'] + 500_000)
    built = wait(lambda: len(others(r)) == 3, 10)
    if not r.check('the detached sound, a picture and a title sit beside the main track', built, others(r)):
        return
    r.s.run("document.querySelector('[aria-label=\"Resize timeline\"]').focus()")
    for _ in range(8):
        r.key('ArrowUp')
    r.s.run(FIT)
    time.sleep(1)
    r.check('a new project starts linked', r.s.run(PRESSED) == 'true' and not r.s.run(UNLINKED), r.s.run(PRESSED))
    r.shot('linked')
    start = others(r)

    # Linked: the trim cuts the end of the detached sound and moves the picture and the title with the second clip.
    over = lambda: sorted(s for _, s, _ in others(r) if s > 0)
    sound = lambda: next(d for _, s, d in others(r) if s == 0)
    r.s.run(TRIM_RIGHT, first['id'], -80)
    trimmed = wait(lambda: r.track()[0]['durationUs'] < first['durationUs'] and r.track(), 5)
    cut = first['durationUs'] - trimmed[0]['durationUs'] if trimmed else 0
    r.check('linked, the picture and the title move with the clip after the trim', trimmed and over() == [s - cut for s in [second['startUs'] + 500_000] * 2], over())
    r.check('and the detached sound loses the trimmed end', sound() == trimmed[0]['durationUs'] if trimmed else False, sound())
    r.key('z', ctrlKey=True)
    r.check('Undo brings the trim back', wait(lambda: others(r) == start, 5), others(r))

    r.s.run(LINK)
    unlinked = wait(lambda: r.s.run(UNLINKED), 5)
    toast = next((t['text'] for t in r.state()['toasts'] if t['text'].startswith('Tracks unlinked')), None)
    r.check('the chain button unlinks the tracks and a toast says what that does', unlinked and toast, toast)
    r.check('the button shows it is off', r.s.run(PRESSED) == 'false', r.s.run(PRESSED))
    time.sleep(0.5)
    r.shot('unlinked')

    r.s.run(TRIM_RIGHT, first['id'], -80)
    trimmed = wait(lambda: r.track()[0]['durationUs'] < first['durationUs'] and r.track(), 5)
    r.check('unlinked, trimming the first clip moves the second clip along', trimmed and trimmed[1]['startUs'] < second['startUs'], r.track())
    r.check('and leaves the detached sound, the picture and the title where they were', others(r) == start, others(r))
    time.sleep(0.5)
    r.shot('unlinked-trimmed')

    r.focus_clip(first['id'])
    r.key('Delete')
    deleted = wait(lambda: len(r.track()) == 1 and r.track(), 5)
    r.check('unlinked, deleting the first clip puts the second one at the start', deleted and deleted[0]['startUs'] == 0, r.track())
    r.check('and the other tracks stay as they were', others(r) == start, others(r))
    time.sleep(0.5)
    r.shot('unlinked-deleted')

    r.key('z', ctrlKey=True)
    r.check('Undo brings the deleted clip back', wait(lambda: len(r.track()) == 2, 5), r.track())
    r.key('z', ctrlKey=True)
    r.check('Undo again brings the trim back', wait(lambda: r.track()[0]['durationUs'] == first['durationUs'], 5), r.track())

    r.seek(first['durationUs'] // 2)
    r.focus_clip(first['id'])
    r.key('q')
    cut_q = wait(lambda: r.track()[0]['durationUs'] < first['durationUs'] and r.track(), 5)
    r.check('unlinked, Q cuts the main-track clip alone', cut_q and others(r) == start, others(r))
    r.key('z', ctrlKey=True)
    wait(lambda: r.track()[0]['durationUs'] == first['durationUs'], 5)

    r.key('z', ctrlKey=True)
    r.check('Undo links the tracks again', wait(lambda: not r.s.run(UNLINKED), 5) and r.s.run(PRESSED) == 'true', r.s.run(PRESSED))
    r.key('z', ctrlKey=True, shiftKey=True)
    r.check('Redo unlinks them', wait(lambda: r.s.run(UNLINKED), 5), r.s.run(UNLINKED))
    saved = lambda: json.loads(r.saved_project().read_text())
    r.check('the project file says format 2 while unlinked', wait(lambda: saved().get('version') == 2 and saved().get('unlinked'), 10),
            {k: saved().get(k) for k in ('version', 'unlinked')})
