"""Size shows the size a text is drawn at. Dragging a corner of one of two texts of Size 78 scales it up, and its Size
follows in the same ratio as the drawn letters; typing 78 into it draws it as big as the other again, in the engine's
frame and in the export."""
import json, subprocess, time

from PIL import Image

from e2e.adjust import type_value
from e2e.harness import CLI, FIXTURES, export, flow, preview_crop, preview_rect, wait

# One line at every size here, so the drawn height is the letters' and not how the text wraps.
TEXT = 'POV: night walk'
ADD = """return window.__nuzky.store.getState().edit({type: 'addText', startUs: 0, text: arguments[0],
  style: {fontSize: 78, fontFamily: null, color: '#ffffff', bold: true, strokeWidth: 0, strokeColor: '#000000', background: null}})"""
TEXTS = """return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)
  .filter((c) => c.content.type === 'text').map((c) => ({id: c.id, style: c.content.style, transform: c.content.transform}));"""
MOVE = """const st = window.__nuzky.store.getState();
const c = st.snap.project.tracks.flatMap((t) => t.clips).find((c) => c.id === arguments[0]);
return st.edit({type: 'updateClip', clipId: c.id, transform: {...c.content.transform, y: arguments[1]}});"""
SELECT = "window.__nuzky.store.getState().select(arguments[0])"
SIZE = """const i = document.querySelector('aside[aria-label=Inspector] input[aria-label="Size value"]'); return i ? i.value : null;"""
# The bottom right corner of the selection box, dragged out and down.
DRAG = """const hs = [...document.querySelectorAll('[data-handle="scale"]')]; if (hs.length < 4) return false;
const h = hs[2]; const b = h.getBoundingClientRect(); const x = b.left + b.width / 2, y = b.top + b.height / 2;
const at = (type, d) => new PointerEvent(type, {bubbles: true, button: 0, clientX: x + d, clientY: y + d, pointerId: 1});
h.dispatchEvent(at('pointerdown', 0));
for (const d of [4, 20, 40, arguments[0]]) window.dispatchEvent(at('pointermove', d));
window.dispatchEvent(at('pointerup', arguments[0]));
return true;"""
BOUNDS = "window.__nuzky.api.layerBounds(arguments[0]).then((b) => JSON.stringify(b))"
AT_US = 1_000_000


def ink_height(image, box):
    """Rows of white letters inside `box` (left, top, right, bottom) of an image."""
    crop = image.convert('RGB').crop(box)
    rows = [y for y in range(crop.height) if any(min(crop.getpixel((x, y))) > 235 for x in range(0, crop.width, 2))]
    return (rows[-1] - rows[0] + 1) if rows else 0


def heights(r, name, ids):
    """The drawn height of each text in the preview, the engine's frame and an export, in pixels."""
    found = r.s.call(BOUNDS, AT_US)
    boxes = {b['clipId']: b['corners'] for b in json.loads(found['value'])}
    r.s.run(SELECT, [])
    time.sleep(1.5)  # `nuzky frame` reads the saved file, written about a second after an edit.
    r.shot(f'{name}-preview')
    preview = r.work / f'{name}-preview-crop.png'
    preview_crop(r.work / f'{name}-preview.png', preview_rect(r)).save(preview)
    frame = r.work / f'{name}-engine.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), f'{AT_US / 1e6}', str(frame), '1280'], env=r.env, check=True, capture_output=True)
    exported = r.work / f'{name}-export.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', f'{AT_US / 1e6}', '-i', str(export(r, f'{name}.mp4')), '-frames:v', '1', '-update', '1',
                    str(exported)], check=True)
    canvas = r.s.run('return window.__nuzky.store.getState().snap.project.canvas')
    out = {}
    for label, path in (('preview', preview), ('engine', frame), ('export', exported)):
        image = Image.open(path)
        k = image.width / canvas['width']
        out[label] = [ink_height(image, tuple(int(f(p[i] for p in boxes[id]) * k) for f, i in ((min, 0), (min, 1), (max, 0), (max, 1)))) for id in ids]
    return out


def sizes(r, ids, name):
    """What Size shows for each text, selected in turn."""
    shown = []
    for i, id in enumerate(ids):
        r.s.run(SELECT, [id])
        wait(lambda: r.s.run(SIZE) is not None, 5)
        time.sleep(0.5)
        shown.append(float(r.s.run(SIZE)))
        r.shot(f'{name}-{i + 1}')
    return shown


@flow('text_frame', 'Size shows the size a text is drawn at: after a corner drag it follows the drawn letters, and a Size '
      'typed in draws at that size, in the engine\'s frame and the export')
def text_frame(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    for _ in range(2):
        r.s.run(ADD, TEXT)
    wait(lambda: len(r.s.run(TEXTS)) == 2, 10)
    ids = [t['id'] for t in r.s.run(TEXTS)]
    r.s.run(MOVE, ids[0], -0.22)
    r.s.run(MOVE, ids[1], 0.22)
    r.seek(AT_US)
    r.s.run(SELECT, [ids[0]])
    wait(lambda: r.s.run("return document.querySelectorAll('[data-handle=\"scale\"]').length === 4"), 10)
    time.sleep(0.5)
    r.check('a corner of the first text can be dragged', r.s.run(DRAG, 60))
    scale = wait(lambda: (s := r.s.run(TEXTS)[0]['transform']['scale']) != 1 and s, 5)
    r.check('the drag scales the first text up', scale and scale > 1.3, scale)

    shown = sizes(r, ids, 'dragged')
    drawn = heights(r, 'dragged', ids)
    r.check('Size of the dragged text grows by its scale, the other stays 78',
            abs(shown[0] - round(78 * scale)) <= 1 and shown[1] == 78, {'sizes': shown, 'scale': scale})
    r.check('the Sizes shown are in the ratio of the drawn letters, in the preview, the frame and the export',
            all(abs(h[0] / max(h[1], 1) - shown[0] / shown[1]) < 0.05 * shown[0] / shown[1] for h in drawn.values()), {'sizes': shown, 'heights': drawn})

    r.s.run(SELECT, [ids[0]])
    type_value(r, 'Size', 78)
    typed = wait(lambda: abs((t := r.s.run(TEXTS)[0])['style']['fontSize'] * t['transform']['scale'] - 78) < 0.5 and t, 5)
    r.check('typing Size 78 keeps the scale and sets the font so that it draws at 78', typed and typed['transform']['scale'] == scale,
            typed and {'fontSize': typed['style']['fontSize'], 'scale': typed['transform']['scale']})
    shown = sizes(r, ids, 'typed')
    r.check('both texts show Size 78', shown == [78, 78], shown)
    drawn = heights(r, 'typed', ids)
    r.check('both draw equally tall in the preview, the frame and the export', all(abs(h[0] - h[1]) <= max(2, 0.03 * h[1]) for h in drawn.values()), drawn)
