"""Media dropped on the cut between two clips of the main track goes in there and pushes the captions and titles after it
along, and one undo takes it back."""
import time as clock

from PIL import Image

from e2e.harness import FIXTURES, flow, wait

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
RECT = "const b = document.querySelector(`[data-clip-id='${arguments[0]}']`).getBoundingClientRect(); return [b.left, b.top, b.right, b.bottom];"


@flow('insert', 'Media dropped on the cut between two clips of the main track goes in there and pushes the captions and '
      'titles after it along, so they stay over their picture; the captions before it stay, one undo takes it back, and a '
      'text duplicated with the clip it ends on stays right after itself')
def insert_flow(r):
    Image.new('RGB', (1280, 720), (230, 30, 30)).save(r.work / 'red.png')
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4', r.work / 'red.png')
    r.add_clip('talk.mp4')
    r.add_clip('wide.mp4')
    talk, wide = r.track()
    segment = lambda clip, text: {'startUs': clip['startUs'] + 200_000, 'endUs': clip['startUs'] + 900_000, 'text': text, 'words': []}
    r.s.call("window.__nuzky.store.getState().edit({type: 'addCaptions', segments: arguments[0],"
             " style: {fontSize: 60, color: '#ffffff'}})", [segment(talk, 'Talk'), segment(wide, 'Wide')])
    r.s.call("window.__nuzky.store.getState().edit({type: 'addText', startUs: arguments[0], text: 'Title',"
             " style: {fontSize: 80, color: '#ffffff'}})", wide['startUs'] + 500_000)
    texts = lambda: {c['text']: c['startUs'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']}
    r.check('a caption over each clip and a title over the second',
            wait(lambda: texts() == {'Talk': talk['startUs'] + 200_000, 'Wide': wide['startUs'] + 200_000,
                                     'Title': wide['startUs'] + 500_000}, 5), texts())
    before = texts()
    r.s.run('const st = window.__nuzky.store.getState(); st.select([]); st.seek(0); st.setZoom(arguments[0])', ZOOM)
    clock.sleep(0.5)

    _, top, right, bottom = r.s.run(RECT, talk['id'])
    r.s.run(DRAG_TILE, 'red.png', right, (top + bottom) / 2)
    clock.sleep(0.5)
    r.shot('over-cut')
    r.s.run(RELEASE, right, (top + bottom) / 2)
    wait(lambda: len(r.track()) == 3, 10)
    main = r.track()
    names = {a['id']: a['name'] for a in r.state()['assets']}
    r.check('the picture goes in between the two clips', [names[c['assetId']] for c in main] == ['talk.mp4', 'red.png', 'wide.mp4'],
            main)
    pushed = main[1]['durationUs']
    r.check('the caption and the title over the second clip move with it, the caption over the first stays',
            texts() == {'Talk': before['Talk'], 'Wide': main[2]['startUs'] + 200_000, 'Title': main[2]['startUs'] + 500_000}
            and main[2]['startUs'] == wide['startUs'] + pushed, (texts(), main))
    r.shot('inserted')
    r.s.call('window.__nuzky.store.getState().undo()')
    r.check('one undo takes the picture out and puts the texts back', wait(lambda: len(r.track()) == 2 and texts() == before, 10), texts())

    # Duplicating a text that ends where the first clip ends, selected before that clip: the copy of the text goes right
    # after it, over the copy of the clip, and the clip's copy does not push it on past itself.
    r.s.call("window.__nuzky.store.getState().edit({type: 'addText', startUs: arguments[0], text: 'Outro',"
             " style: {fontSize: 80, color: '#ffffff'}})", talk['durationUs'] - 3_000_000)
    outro = wait(lambda: next((c['id'] for t in r.state()['tracks'] for c in t['clips'] if c['text'] == 'Outro'), None), 5)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [outro, talk['id']])
    r.key('d', ctrlKey=True)
    wait(lambda: len(r.track()) == 3, 10)
    outros = lambda: sorted(c['startUs'] for t in r.state()['tracks'] for c in t['clips'] if c['text'] == 'Outro')
    r.check('a text duplicated with the clip it ends on stays right after itself, over the copy of the clip',
            wait(lambda: outros() == [talk['durationUs'] - 3_000_000, talk['durationUs']], 5)
            and r.track()[1]['startUs'] == talk['durationUs'], (outros(), r.track()))
    r.check('no error toast', not r.errors(), r.errors())
