"""My layouts, as a person makes and reuses one. Two clips selected show Split screen with My layouts under its tiles. A
red picture moved into a small window at the bottom left, with round corners, a white border and a shadow, over a
talking head is saved with + under a typed name. In a new project a yellow square picture over another talking head,
both selected, goes into the same window at a click of the saved layout's tile: covering it, cropped to its shape,
with its edge, in the preview and the export alike, as one undo step. The tile's menu renames and deletes the layout,
Undo in the toast brings it back, and the button that moves clips through the parts says why it cannot here."""
import json, subprocess, time

from PIL import Image

from e2e.harness import FIXTURES, export, flow, preview_crop, preview_rect, press, wait
from e2e.split_screen import CLICK, OVERLAY, clips, colour

AT_US = 1_000_000
SAVE = 'button[aria-label="Save the layout of the selected clips"]'
NAME = 'input[aria-label="Layout name"]'
TILE = "[data-my-layouts] button[title='{}']"
CANVAS = 'return window.__nuzky.store.getState().snap.project.canvas.width'
SELECT_ALL = 'window.__nuzky.store.getState().select(window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips).map((c) => c.id))'
CORNER = """(() => { const st = window.__nuzky.store.getState();
  const c = st.snap.project.tracks.flatMap((t) => t.clips).find((c) => c.id === arguments[0]);
  return st.edit({type: 'updateClip', clipId: c.id, transform: {...c.content.transform, x: -0.3, y: 0.25, scale: 0.3},
    shape: {radius: 0.4, borderWidth: 8, borderColor: '#ffffff', shadow: 0.5}}); })()"""


def overlay_id(r):
    return wait(lambda: next((t['clips'][0]['id'] for t in r.state()['tracks'] if t['id'] != 'main' and t['clips']), None), 10)


def type_name(r, name):
    r.check('the name field opens with the keyboard in it', wait(lambda: r.s.run(f"const f = document.querySelector('{NAME}'); if (!f) return false; f.focus(); f.select(); return document.activeElement === f"), 5))
    time.sleep(0.3)
    for key in name:
        press(key)
    press('Return')


def yellow(rgb):
    return rgb[0] > 190 and rgb[1] > 160 and rgb[2] < 90


def preview_until(r, name, done, timeout=8):
    end = time.time() + timeout
    while True:
        time.sleep(0.5)
        r.shot(name)
        crop = preview_crop(r.work / f'{name}.png', preview_rect(r))
        if done(crop) or time.time() > end:
            return crop


@flow('my_layouts', 'A layout of two clips saved under a name in My layouts goes onto two other clips in a new project at '
      'a click, the same in the preview and the export; the tile renames, deletes and comes back with Undo')
def my_layouts(r):
    Image.new('RGB', (1280, 720), (230, 30, 30)).save(r.work / 'red.png')
    Image.new('RGB', (900, 900), (250, 215, 20)).save(r.work / 'yellow.png')
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080})")
    wait(lambda: r.s.run(CANVAS) == 1920, 5)
    r.import_media(FIXTURES / 'wide-head.mp4', r.work / 'red.png')
    r.add_clip('wide-head.mp4')
    r.s.call(OVERLAY, 'red.png')
    red = overlay_id(r)
    r.s.call(CORNER, red)
    wait(lambda: abs(clips(r)[red]['content']['transform']['scale'] - 0.3) < 1e-6, 5)
    r.seek(AT_US)
    r.s.run(SELECT_ALL)

    r.check('two selected clips show My layouts with + under the split screen tiles', wait(lambda: r.s.run(f"return !!document.querySelector('{SAVE}')"), 5))
    r.shot('empty')
    r.check('+ opens the name field', r.s.run(CLICK, SAVE))
    type_name(r, 'Tutorial')
    tile = TILE.format('Tutorial')
    r.check('the saved layout shows as a tile', wait(lambda: r.s.run(f"return !!document.querySelector(\"{tile}\")"), 5))
    r.check('and shows chosen, as the clips are in it', r.s.run(f"return document.querySelector(\"{tile}\").getAttribute('aria-pressed')") == 'true')
    stored = json.loads(r.s.run("return localStorage.getItem('nuzky.layouts')") or '[]')
    r.check('it is kept on this computer with both parts, the corner window first', len(stored) == 1 and stored[0]['name'] == 'Tutorial'
            and [round(v, 3) for v in stored[0]['parts'][0]['rect']] == [0.05, 0.6, 0.35, 0.9]
            and [round(v, 3) for v in stored[0]['parts'][1]['rect']] == [0, 0, 1, 1], stored)
    swap = "const b = document.querySelector('button[aria-label^=\"Move each clip to the next part\"]'); return [b.getAttribute('aria-label'), b.getAttribute('aria-disabled') === 'true' || b.disabled]"
    label, off = r.s.run(swap)
    r.check('the swap button says the parts overlap and stays off', off and 'overlap' in label, label)
    r.shot('saved')

    # Another project, as the layout is for every project.
    r.s.call('window.__nuzky.newProjectFromMedia(arguments[0])', [str(FIXTURES / 'wide-head.mp4')])
    wait(lambda: len(r.state()['assets']) == 1 and len(r.track()) == 1, 30)
    r.check('the new project is wide too', r.s.run(CANVAS) == 1920, r.s.run(CANVAS))
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    r.import_media(r.work / 'yellow.png')
    r.s.call(OVERLAY, 'yellow.png')
    square = overlay_id(r)
    main = r.track()[0]['id']
    r.seek(AT_US)
    r.s.run(SELECT_ALL)
    r.check('the new project offers the saved layout', wait(lambda: r.s.run(f"return !!document.querySelector(\"{tile}\")"), 5))
    r.check('not chosen before a click', r.s.run(f"return document.querySelector(\"{tile}\").getAttribute('aria-pressed')") == 'false')
    r.shot('offered')
    r.check('a click on the tile applies it', r.s.run(CLICK, tile))
    r.check('the square goes into the window, cropped to its shape, with its edge',
            wait(lambda: abs(clips(r)[square]['content']['transform']['y'] - 0.25) < 1e-3, 5)
            and (lambda c: abs(c['transform']['x'] + 0.3) < 1e-3 and abs(c['transform']['crop']['top'] - 0.21875) < 1e-3
                 and abs(c['shape']['radius'] - 0.4) < 1e-6 and c['shape']['borderWidth'] == 8 and c['shape']['borderColor'] == '#ffffff'
                 and c['shape']['shadow'] == 0.5)(clips(r)[square]['content']),
            clips(r)[square]['content'])
    r.check('the talking head fills the frame', (lambda t: abs(t['scale'] - 1) < 1e-3 and abs(t['x']) < 1e-3 and abs(t['y']) < 1e-3)(clips(r)[main]['content']['transform']))
    r.check('the tile shows chosen', wait(lambda: r.s.run(f"return document.querySelector(\"{tile}\").getAttribute('aria-pressed')") == 'true', 5))
    crop = preview_until(r, 'applied', lambda c: yellow(colour(c, 0.2, 0.75)))
    inside, outside, above = colour(crop, 0.2, 0.75), colour(crop, 0.6, 0.3), colour(crop, 0.2, 0.45)
    r.check('the preview shows the square in the window only', yellow(inside) and not yellow(outside) and not yellow(above), [inside, outside, above])

    out = export(r, 'layout.mp4')
    frame = r.work / 'layout-1s.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', '1', '-i', str(out), '-frames:v', '1', str(frame)], check=True)
    image = Image.open(frame).convert('RGB')
    inside, outside, above = colour(image, 0.2, 0.75), colour(image, 0.6, 0.3), colour(image, 0.2, 0.45)
    r.check('the export shows the square in the same window', yellow(inside) and not yellow(outside) and not yellow(above), [inside, outside, above])

    r.s.call('window.__nuzky.store.getState().undo()')
    r.check('Undo puts the square back in one step', wait(lambda: abs(clips(r)[square]['content']['transform']['y']) < 1e-3 and not clips(r)[square]['content'].get('shape'), 5),
            clips(r)[square]['content'])
    r.s.call('window.__nuzky.store.getState().redo()')
    wait(lambda: abs(clips(r)[square]['content']['transform']['y'] - 0.25) < 1e-3, 5)

    r.check('F2 on the tile renames it', r.s.run(f"const b = document.querySelector(\"{tile}\"); b.focus(); b.dispatchEvent(new KeyboardEvent('keydown', {{key: 'F2', bubbles: true}})); return true")
            and wait(lambda: r.s.run(f"return document.querySelector('{NAME}')?.value === 'Tutorial'"), 5))
    type_name(r, 'Screen and camera')
    renamed = TILE.format('Screen and camera')
    r.check('the tile has the new name', wait(lambda: r.s.run(f"return !!document.querySelector(\"{renamed}\")"), 5))
    r.check('the keyboard goes back to the tile', wait(lambda: r.s.run(f"return document.activeElement === document.querySelector(\"{renamed}\")"), 5))

    menu = f"const b = document.querySelector(\"{renamed}\"); const r = b.getBoundingClientRect(); b.dispatchEvent(new MouseEvent('contextmenu', {{bubbles: true, cancelable: true, clientX: r.left + 10, clientY: r.top + 10}})); return true"
    r.s.run(menu)
    delete = "const i = [...document.querySelectorAll('[role=menuitem]')].find((i) => i.textContent.includes('Delete')); if (!i) return false; i.click(); return true"
    r.check('a right click offers Delete', wait(lambda: r.s.run(delete), 5))
    r.check('the tile goes', wait(lambda: not r.s.run(f"return !!document.querySelector(\"{renamed}\")"), 5))
    r.shot('deleted')
    undo = "const b = [...document.querySelectorAll('[aria-label=Notifications] button')].find((b) => b.textContent.trim() === 'Undo'); if (!b) return false; b.click(); return true"
    r.check('the toast offers Undo', wait(lambda: r.s.run(undo), 5))
    r.check('Undo brings the layout back', wait(lambda: r.s.run(f"return !!document.querySelector(\"{renamed}\")"), 5)
            and json.loads(r.s.run("return localStorage.getItem('nuzky.layouts')"))[0]['name'] == 'Screen and camera')

    # Side by side with gaps keeps the built-in halves' centres; the swap keeps the gaps of the saved layout.
    r.check('Side by side applies', r.s.run(CLICK, '[data-split-screen] button[title="Side by side"]'))
    wait(lambda: abs(clips(r)[square]['content']['transform']['x'] + 0.25) < 1e-3, 5)
    r.s.call("""(() => { const st = window.__nuzky.store.getState();
      const clips = st.snap.project.tracks.flatMap((t) => t.clips).filter((c) => arguments[0].includes(c.id));
      return st.edit(clips.map((c) => ({type: 'updateClip', clipId: c.id, transform: {...c.content.transform, scale: c.content.transform.scale * 0.8}}))); })()""", [main, square])
    wide = lambda: (lambda t: 1080 / 1920 * t['scale'] * (1 - t['crop']['left'] - t['crop']['right']))(clips(r)[square]['content']['transform'])
    wait(lambda: abs(wide() - 0.4) < 1e-3, 5)
    r.check('+ opens the name field again', r.s.run(CLICK, SAVE))
    type_name(r, 'Gaps')
    r.check('the layout with gaps is saved and chosen', wait(lambda: r.s.run(f"return document.querySelector(\"{TILE.format('Gaps')}\")?.getAttribute('aria-pressed')") == 'true', 5))
    r.check('the swap button moves the clips through it', r.s.run(CLICK, 'button[aria-label="Move each clip to the next part"]'))
    r.check('the square goes to the right part and keeps the gap', wait(lambda: abs(clips(r)[square]['content']['transform']['x'] - 0.25) < 1e-3, 5)
            and abs(wide() - 0.4) < 1e-3, [clips(r)[square]['content']['transform'], wide()])
    r.shot('gaps-swapped')
