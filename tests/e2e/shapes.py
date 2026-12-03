"""Shapes in the Text panel, for issue #469. The Shapes tab lists a rectangle, a rounded rectangle, an ellipse, an
arrow and a line; a click puts the shape at the playhead on a track of its own over the video, centred and selected,
as one undo step. On a white picture the red arrow turns another colour from the inspector's Shape tab, an ellipse
as wide as the picture keeps a thin outline, the side bar of the selection box stretches a shape without thickening
its outline, the AI lock stops adding while an agent adds one with apply_edits, and a 4K export draws the shapes as
the renderer does for the preview."""
import json, subprocess, time

import numpy as np
from PIL import Image

from e2e.harness import CLI, Bridge, changed_share, flow, preview_crop, preview_rect, unfold, wait
from e2e.layout import resize

AT_US = 1_000_000
PROJECT = 'return window.__nuzky.store.getState().snap.project'
CLICK = "const el = document.querySelector(arguments[0]); if (!el) return false; el.click(); return true;"
# Types into a number field and leaves it, which is when it writes the value.
NUMBER = """const input = document.querySelector(`input[aria-label="${arguments[0]}"]`); if (!input) return false; input.focus();
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, arguments[1]);
input.dispatchEvent(new Event('input', {bubbles: true})); input.blur(); return true;"""
# Picks a colour in a colour field, as the system's colour picker does.
COLOR = """const input = document.querySelector(`input[type=color][aria-label="${arguments[0]}"]`); if (!input) return false;
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, arguments[1]);
input.dispatchEvent(new Event('input', {bubbles: true})); return true;"""
KINDS = ['rectangle', 'roundedRectangle', 'ellipse', 'arrow', 'line']
SELECTION = 'return window.__nuzky.store.getState().selection'
# A click on the preview at a share of the frame's width and height.
CLICK_AT = """const o = document.querySelector('[data-testid="layer-overlay"]'); const b = o.getBoundingClientRect();
const x = b.left + arguments[0] * b.width, y = b.top + arguments[1] * b.height;
const e = (type) => new PointerEvent(type, {bubbles: true, button: 0, clientX: x, clientY: y, pointerId: 1});
o.dispatchEvent(e('pointerdown')); window.dispatchEvent(e('pointerup')); return true;"""
# Drags a handle of the selection box `arguments[1]` px to the right.
DRAG_X = """const h = document.querySelector(`[data-handle="${arguments[0]}"]`); if (!h) return false;
const b = h.getBoundingClientRect(); const x = b.left + b.width / 2, y = b.top + b.height / 2;
const at = (type, dx) => new PointerEvent(type, {bubbles: true, button: 0, clientX: x + dx, clientY: y, pointerId: 1});
h.dispatchEvent(at('pointerdown', 0)); window.dispatchEvent(at('pointermove', arguments[1])); window.dispatchEvent(at('pointerup', arguments[1]));
return true;"""


def project(r):
    return r.s.run(PROJECT, retries=3)


def shapes(r):
    return [(i, c) for i, t in enumerate(project(r)['tracks']) for c in t['clips'] if c['content']['type'] == 'shape']


def shape(r, clip_id):
    return next((c for _, c in shapes(r) if c['id'] == clip_id), None)


def select(r, ids):
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', ids)


def bounds(r, clip_id, at_us=AT_US):
    found = r.s.call(f'window.__nuzky.api.layerBounds({at_us}).then((b) => JSON.stringify(b))')
    return next((b for b in json.loads(found['value']) if b['clipId'] == clip_id), None) if found['ok'] else None


def add(r, kind):
    """Clicks the kind's tile and returns the shape it added once the app has it."""
    before = {c['id'] for _, c in shapes(r)}
    r.s.run(CLICK, f'[data-shape="{kind}"]')
    return wait(lambda: next((c for _, c in shapes(r) if c['id'] not in before), None), 10)


def engine_frame(r, name, at_us, width):
    path = r.work / f'{name}.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), f'{at_us / 1e6:.6f}', str(path), str(width)], env=r.env, check=True,
                   capture_output=True)
    return path


def share(image, box, test):
    """Share of the box whose colour passes `test`, an array of RGB rows."""
    a = np.asarray(image.convert('RGB').crop(tuple(round(v) for v in box)), dtype=int)
    return float(test(a).mean())


def red(a):
    return (a[..., 0] > 200) & (a[..., 1] < 110) & (a[..., 2] < 110)


def blue(a):
    return (a[..., 2] > 200) & (a[..., 0] < 80)


def box_of(b, k):
    xs, ys = [p[0] * k for p in b['corners']], [p[1] * k for p in b['corners']]
    return min(xs), min(ys), max(xs), max(ys)


def outline_width(path, x, rows):
    """How many pixels of the red outline (`#FF453A`, green 69) the column at `x` crosses in its first `rows` rows of a
    white frame: the top of an ellipse, above the arrow in the middle."""
    g = np.asarray(Image.open(path).convert('RGB'), dtype=float)[:rows, x, 1]
    return float(((255 - g) / (255 - 69)).clip(0, 1).sum())


@flow('shapes', 'The Shapes tab adds a rectangle, a rounded rectangle, an ellipse, an arrow or a line at the playhead as one '
      'undo step; the inspector recolours the red arrow on a white picture and widens an ellipse with a thin outline; the '
      'side bar stretches a shape; the AI lock; an agent\'s shape; the 4K export draws them as the preview does')
def shapes_flow(r):
    white = r.work / 'white.png'
    Image.new('RGB', (1920, 1080), 'white').save(white)
    r.import_media(white)
    r.add_clip('white.png')
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, background: null, backgroundBlur: null, fps: null})")
    wait(lambda: project(r)['canvas']['width'] == 1920, 5)
    r.seek(AT_US)
    select(r, [])

    r.s.run(CLICK, '[role=tablist][aria-label=Library] [data-tab="text"]')
    r.s.run(CLICK, '#text-tab-shapes')
    tiles = wait(lambda: r.s.run("return [...document.querySelectorAll('[data-shape]')].map((b) => b.dataset.shape)"), 5)
    r.check('the Shapes tab offers a rectangle, a rounded rectangle, an ellipse, an arrow and a line', tiles == KINDS, tiles)
    names = r.s.run("return [...document.querySelectorAll('[data-shape]')].map((b) => b.getAttribute('aria-label'))")
    r.check('each tile says what it adds', names == ['Add a rectangle', 'Add a rounded rectangle', 'Add an ellipse', 'Add an arrow', 'Add a line'], names)
    time.sleep(0.5)  # The tabs' plates slide over.
    r.shot('shapes-tab')

    # A red arrow on a white picture, as the user of #469 wanted instead of the white sticker.
    started = time.time()
    arrow = add(r, 'arrow')
    took = time.time() - started
    if not r.check('a click adds an arrow', arrow, shapes(r)):
        return
    index = next(i for i, c in shapes(r) if c['id'] == arrow['id'])
    r.check('it lands over the main track at the playhead for 3 s',
            index > 0 and (arrow['startUs'], arrow['durationUs']) == (AT_US, 3_000_000), (index, arrow['startUs'], arrow['durationUs']))
    style = arrow['content']['style']
    r.check('red, 12 px thick and 480 px long on a 1080p picture, centred', (style['strokeColor'], style['strokeWidth'], style['width']) == ('#ff453a', 12, 480)
            and arrow['content']['transform']['x'] == 0 and arrow['content']['transform']['y'] == 0, arrow['content'])
    r.check('the arrow is selected and the inspector shows it',
            r.s.run('return window.__nuzky.store.getState().selection') == [arrow['id']]
            and wait(lambda: r.s.run("return document.querySelector('aside[aria-label=Inspector]').textContent.includes('Arrow')"), 5))
    r.check('adding it takes under a second', took < 1, f'{took:.2f} s')
    r.key('z', ctrlKey=True)
    r.check('one undo removes the arrow and its track', wait(lambda: not shapes(r) and len(project(r)['tracks']) == 1, 5), shapes(r))
    r.key('z', ctrlKey=True, shiftKey=True)
    r.check('redo brings it back', wait(lambda: shape(r, arrow['id']), 5))
    select(r, [])
    time.sleep(1.5)  # `nuzky frame` reads the saved file, written about a second after an edit.
    r.shot('red-arrow-on-white')
    shown = preview_crop(r.work / 'red-arrow-on-white.png', preview_rect(r))
    k = shown.width / 1920
    place = bounds(r, arrow['id'])
    r.check('the preview draws the red arrow on the white picture', share(shown, box_of(place, k), red) > 0.1,
            round(share(shown, box_of(place, k), red), 3))

    # The colour from the inspector's Shape tab: one step, in the preview and in what the renderer draws.
    select(r, [arrow['id']])
    r.s.run(CLICK, '#clip-tab-shape')
    r.check('the Shape tab offers the line\'s colour and thickness',
            wait(lambda: r.s.run("return !!document.querySelector('input[type=color][aria-label=\"Line color\"]') && !!document.querySelector('input[aria-label=\"Thickness value\"]')"), 5))
    r.shot('arrow-inspector')
    r.check('an arrow has no edge bars: its corners make it longer and keep its thickness',
            wait(lambda: r.s.run("return !!document.querySelector('[data-handle=\"scale\"]')"), 5)
            and not r.s.run("return !!document.querySelector('[data-handle^=\"stretch\"], [data-handle^=\"crop\"]')"))
    r.s.run(COLOR, 'Line color', '#0a84ff')
    recoloured = wait(lambda: shape(r, arrow['id'])['content']['style']['strokeColor'] == '#0a84ff', 5)
    r.check('picking blue recolours the arrow and keeps its thickness',
            recoloured and shape(r, arrow['id'])['content']['style']['strokeWidth'] == 12, shape(r, arrow['id'])['content'])
    time.sleep(1.5)
    drawn = Image.open(engine_frame(r, 'engine-blue-arrow', AT_US, 1920))
    r.check('the renderer draws it blue, not red', share(drawn, box_of(place, 1), blue) > 0.2 and share(drawn, box_of(place, 1), red) < 0.01,
            (round(share(drawn, box_of(place, 1), blue), 3), round(share(drawn, box_of(place, 1), red), 3)))
    r.key('z', ctrlKey=True)
    r.check('one undo brings the red back', wait(lambda: shape(r, arrow['id'])['content']['style']['strokeColor'] == '#ff453a', 5))

    # An ellipse as wide as the picture keeps a thin outline, where the sticker's grew fat.
    r.seek(AT_US)
    select(r, [])
    ellipse = add(r, 'ellipse')
    if not r.check('a click adds an ellipse', ellipse):
        return
    r.s.run(CLICK, '#clip-tab-shape')
    wait(lambda: r.s.run("return !!document.querySelector('input[aria-label=\"Width value\"]')"), 5)
    r.s.run(NUMBER, 'Width value', '1880')
    r.s.run(NUMBER, 'Outline value', '4')
    widened = wait(lambda: (s := shape(r, ellipse['id'])['content']['style'])['width'] == 1880 and s['strokeWidth'] == 4 and s, 5)
    r.check('Width and Outline make it 1880 px wide with a 4 px outline', widened, shape(r, ellipse['id'])['content'])
    r.s.run(NUMBER, 'Height value', '420')
    wait(lambda: shape(r, ellipse['id'])['content']['style']['height'] == 420, 5)
    select(r, [])
    time.sleep(1.5)
    r.shot('wide-ellipse')
    thin = outline_width(engine_frame(r, 'engine-wide-ellipse', AT_US, 1920), 960, 450)
    r.check('the outline at the top of the ellipse is 4 px', abs(thin - 4) < 0.6, round(thin, 2))

    # The side bar of the selection box stretches a shape; its outline stays as thin.
    select(r, [ellipse['id']])
    rect = preview_rect(r)
    wait(lambda: r.s.run('return !!document.querySelector(\'[data-handle="stretch-top"]\')'), 5)
    drag = """const h = document.querySelector(`[data-handle="${arguments[0]}"]`); if (!h) return false;
    const b = h.getBoundingClientRect(); const x = b.left + b.width / 2, y = b.top + b.height / 2;
    const at = (type, dy) => new PointerEvent(type, {bubbles: true, button: 0, clientX: x, clientY: y + dy, pointerId: 1});
    h.dispatchEvent(at('pointerdown', 0));
    window.dispatchEvent(at('pointermove', arguments[1]));
    window.dispatchEvent(at('pointerup', arguments[1]));
    return true;"""
    before = bounds(r, ellipse['id'])
    r.check('the selected shape has a bar on its top edge that stretches it', r.s.run(drag, 'stretch-top', -60))
    stretched = wait(lambda: abs(shape(r, ellipse['id'])['content']['style']['height'] - 420 - 60 * 1080 / rect['height']) < 3
                     and shape(r, ellipse['id'])['content']['style'], 5)
    r.check('dragging it up 60 px makes the ellipse that much taller, its outline still 4 px',
            stretched and stretched['strokeWidth'] == 4, shape(r, ellipse['id'])['content']['style'])
    after = wait(lambda: (b := bounds(r, ellipse['id'])) and b['frame'] != before['frame'] and b, 5)
    r.check('its bottom edge stays where it was', after and abs(max(p[1] for p in after['frame']) - max(p[1] for p in before['frame'])) < 1.5,
            after and (before['frame'], after['frame']))
    r.check('the bar does not crop a shape', not (shape(r, ellipse['id'])['content']['transform'].get('crop')))
    r.key('z', ctrlKey=True)
    r.check('one undo takes the stretch back', wait(lambda: shape(r, ellipse['id'])['content']['style']['height'] == 420, 5))

    # A click outside the ellipse's curve, in the corner of its box, reaches the picture below it; inside, the ellipse.
    main = project(r)['tracks'][0]['clips'][0]['id']
    select(r, [])
    r.s.run(CLICK_AT, 60 / 1920, 350 / 1080)
    r.check('a click in the corner of the ellipse\'s box selects the picture below', wait(lambda: r.s.run(SELECTION) == [main], 5), r.s.run(SELECTION))
    r.s.run(CLICK_AT, 100 / 1920, 540 / 1080)
    r.check('a click inside its curve selects the ellipse', wait(lambda: r.s.run(SELECTION) == [ellipse['id']], 5), r.s.run(SELECTION))

    # A rounded rectangle, its corners from the inspector.
    r.seek(AT_US)
    select(r, [])
    rounded = add(r, 'roundedRectangle')
    if not r.check('a click adds a rounded rectangle', rounded):
        return
    r.s.run(CLICK, '#clip-tab-shape')
    r.check('a rounded rectangle has Corners', wait(lambda: r.s.run("return !!document.querySelector('input[aria-label=\"Corners value\"]')"), 5))
    r.s.run(NUMBER, 'Corners value', '60')
    r.s.run("const b = [...document.querySelectorAll('aside[aria-label=Inspector] label')].find((l) => l.textContent.trim() === 'Fill'); b?.querySelector('input').click();")
    filled = wait(lambda: abs((s := shape(r, rounded['id'])['content']['style'])['radius'] - 0.6) < 1e-6 and s['fill'] and s, 5)
    r.check('Corners rounds it and Fill fills it in its outline\'s colour', filled and filled['fill'] == filled['strokeColor'], shape(r, rounded['id'])['content'])
    r.s.run(COLOR, 'Fill color', '#ffd60a')
    r.check('Fill color sets the fill', wait(lambda: shape(r, rounded['id'])['content']['style']['fill'] == '#ffd60a', 5))
    r.s.run(CLICK, '#clip-tab-transform')
    r.s.run(NUMBER, 'Position X value', '-28')
    r.s.run(NUMBER, 'Position Y value', '-25')
    wait(lambda: abs(shape(r, rounded['id'])['content']['transform']['x'] + 0.28) < 1e-3, 5)
    r.s.run(CLICK, '#clip-tab-shape')
    time.sleep(1.5)  # The preview draws the moved frame and the tab's plate slides over.
    r.shot('rounded-rectangle-inspector')

    # Cropped by a quarter on the left, stretched by its right bar: what shows of its left edge stays put.
    unfold(r, 'Crop')
    r.s.run(NUMBER, 'Crop left', '25')
    wait(lambda: (shape(r, rounded['id'])['content']['transform'].get('crop') or {}).get('left') == 0.25, 5)
    before = wait(lambda: (b := bounds(r, rounded['id'])) and abs(b['frame'][1][0] - b['frame'][0][0] - 540) < 1 and b['corners'][0][0] > b['frame'][0][0] + 100 and b, 5)
    r.check('the cropped rectangle has a bar on its right edge', r.s.run(DRAG_X, 'stretch-right', 40))
    after = wait(lambda: (b := bounds(r, rounded['id'])) and b['corners'] != before['corners'] and b, 5)
    r.check('stretching it keeps its visible left edge where it was', before and after and abs(after['corners'][0][0] - before['corners'][0][0]) < 1.5,
            before and after and (before['corners'], after['corners']))
    r.key('z', ctrlKey=True)
    r.key('z', ctrlKey=True)
    r.check('two undos take the stretch and the crop back', wait(lambda: not shape(r, rounded['id'])['content']['transform'].get('crop')
                                                            and shape(r, rounded['id'])['content']['style']['width'] == 540, 5))

    # Under the AI lock the tiles add nothing; an agent adds a shape with apply_edits and the app shows it at once.
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Add a shape'})['run_id']
        r.check('the app shows the AI lock', wait(lambda: r.state()['aiRun'], 5))
        r.s.run(CLICK, '[role=tablist][aria-label=Library] [data-tab="text"]')
        r.s.run(CLICK, '#text-tab-shapes')
        r.check('the tiles are disabled with the reason', wait(lambda: r.s.run(
            "const b = document.querySelector('[data-shape=\"line\"]'); return b?.getAttribute('aria-disabled') === 'true' && !!b.title"), 5))
        time.sleep(0.5)
        r.shot('shapes-locked')
        count = len(shapes(r))
        r.s.run(CLICK, '[data-shape="line"]')
        time.sleep(1)
        r.check('a click adds nothing', len(shapes(r)) == count)
        edits = [{'type': 'addShape', 'startUs': 0, 'kind': 'line', 'style': {'width': 600, 'strokeColor': '#30d158', 'strokeWidth': 10},
                  'transform': {'x': 0, 'y': 0.35, 'scale': 1, 'rotation': 0, 'opacity': 1}}]
        done = bridge.call('apply_edits', {'run_id': run, 'request_id': 'line', 'edits': edits})
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
        r.check('the app shows the agent\'s green line at once', wait(lambda: (c := shape(r, done['select'][0])) and c['content']['style']['strokeColor'] == '#30d158', 5),
                done)
    finally:
        bridge.close()

    # The line is a few pixels thick on screen, yet a click 6 px beside it still selects it.
    line = done['select'][0]
    select(r, [])
    off = 6 * 1080 / preview_rect(r)['height']
    r.s.run(CLICK_AT, 960 / 1920, (918 + off) / 1080)
    r.check('a click 6 px beside a thin line selects it', wait(lambda: r.s.run(SELECTION) == [line], 5), r.s.run(SELECTION))

    # A 4K export draws every shape as the renderer does for the preview, sharp at the export's own size.
    select(r, [])
    time.sleep(1.5)
    engine = engine_frame(r, 'engine-4k', AT_US + 500_000, 3840)
    target = r.work / 'shapes.mp4'
    started = r.s.call('window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], arguments[3])', str(target),
                       {'resolution': 2160, 'fps': 30, 'quality': 'recommended'}, r.state()['epoch'], False)
    job = started['ok'] and wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'export' and j['status'] != 'running'), None), 300)
    if not r.check('the 4K export finishes', job and job['status'] == 'done', job or started):
        return
    exported = r.work / 'export-4k.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(target), '-vf', f'select=eq(n\\,{(AT_US + 500_000) * 30 // 1_000_000})',
                    '-frames:v', '1', '-update', '1', str(exported)], check=True)
    out = Image.open(exported)
    r.check('the export is 3840 × 2160', out.size == (3840, 2160), out.size)
    changed = changed_share(engine, exported)
    r.check('the exported frame matches the frame the renderer draws', changed < 0.002, f'{changed:.3%} of pixels differ')
    head = box_of(bounds(r, arrow['id']), 2)
    detail = out.crop((round(head[2]) - 240, round(head[1]) - 60, round(head[2]) + 40, round(head[3]) + 60))
    detail.resize((detail.width * 4, detail.height * 4), Image.NEAREST).save(r.work / 'export-4k-arrow-head.png')
    r.shots.append('export-4k-arrow-head.png')
    # The narrow end of the wide ellipse, where a scaled-up sticker's line was thickest.
    end = out.crop((0, 900, 400, 1260))
    end.resize((end.width * 3, end.height * 3), Image.NEAREST).save(r.work / 'export-4k-ellipse-end.png')
    r.shots.append('export-4k-ellipse-end.png')
    wide = outline_width(exported, 1920, 900)
    r.check('the ellipse\'s outline is 8 px in 4K, twice the 4 px of 1080p', abs(wide - 8) < 1.2, round(wide, 2))
    r.check('no error toast', not r.errors(), r.errors())

    # Proof of the look in the largest and the smallest window.
    for width, height, name in ((1440, 900, 'shapes-1440'), (1024, 640, 'shapes-1024')):
        resize(r, width, height)
        r.s.run(CLICK, '[role=tablist][aria-label=Library] [data-tab="text"]')
        r.s.run(CLICK, '#text-tab-shapes')
        select(r, [rounded['id']])
        r.s.run(CLICK, '#clip-tab-shape')
        time.sleep(1)
        r.shot(name)
