"""A green screen taken out of a clip above the main track. The screens are drawn with NumPy: uneven light that falls
to half at one side, a fold darker still, thin strands of hair and a yellow shirt. Turned on by keyboard in the inspector, Chroma key
finds the screen's colour itself; the track below shows through in the preview as in the export, and hair and shirt stay.
The eyedropper shows the clip with its screen, says why a grey point gives no colour, takes one by click and by keyboard,
and Esc leaves it without a change. A colour behind the subject needs no person model. An agent attached to the app does
the same for a blue screen with "auto" and is told when a clip has no screen."""
import json, subprocess, time

import numpy as np

from e2e.harness import CLI, Bridge, changed_share, export, flow, press, preview_crop, preview_rect, unfold, wait, webdriver

SIZE = (1280, 720)
GREEN, BLUE, SHIRT, SKIN, HAIR, PLATE = (56, 161, 87), (24, 86, 196), (240, 200, 30), (214, 160, 134), (58, 40, 32), (224, 112, 48)
SECTION = 'aside[aria-label=Inspector]'
STORE = 'window.__nuzky.store.getState()'
PROJECT = f'return {STORE}.snap.project'
EDIT = f'{STORE}.edit(arguments[0]).then((s) => !!s)'
PICKER = "return !!document.querySelector('[data-testid=screen-picker]')"
SAID = "return document.querySelector('section[aria-label=Preview] [role=status]')?.innerText ?? ''"
# Fractions of the frame: lit and shaded screen, the fold in it, the shirt and the face.
SCREEN = {'lit': (0.08, 0.2), 'shaded': (0.94, 0.3), 'fold': (0.8, 0.5)}
SUBJECT = {'shirt': ((0.5, 0.88), SHIRT), 'face': ((0.5, 0.42), SKIN)}


def draw(screen, k):
    """Frame `k` of a person in front of a `screen`, drawn at twice the size so the edges are as soft as a camera's."""
    w, h = SIZE[0] * 2, SIZE[1] * 2
    y, x = np.mgrid[:h, :w].astype(np.float32)
    light = 1 - 0.5 * x / w
    light *= 1 - 0.25 * np.exp(-(((x - 0.8 * w) / 40) ** 2))
    picture = np.asarray(screen, np.float32) * light[..., None]
    cx = w / 2 + 30 * np.sin(k / 6)
    picture[((x - cx) / 520) ** 2 + ((y - h - 60) / 430) ** 2 < 1] = SHIRT
    for i in range(24):
        turn = np.pi * (1 + i / 23)
        ex, ey = cx + 330 * np.cos(turn), 0.42 * h + 330 * np.sin(turn)
        dx, dy = ex - cx, ey - 0.42 * h
        along = ((x - cx) * dx + (y - 0.42 * h) * dy) / (dx * dx + dy * dy)
        across = np.abs((x - cx) * dy - (y - 0.42 * h) * dx) / np.hypot(dx, dy)
        picture[(along > 0) & (along < 1) & (across < 3)] = HAIR
    picture[((x - cx) / 230) ** 2 + ((y - 0.42 * h) / 270) ** 2 < 1] = SKIN
    return picture.reshape(SIZE[1], 2, SIZE[0], 2, 3).mean((1, 3)).round().astype(np.uint8)


def video(path, frames, fps=30):
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{SIZE[0]}x{SIZE[1]}', '-r', str(fps),
                    '-i', '-', '-vf', 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p', '-colorspace', 'bt709',
                    '-color_primaries', 'bt709', '-color_trc', 'bt709', '-crf', '16', str(path)],
                   input=b''.join(f.tobytes() for f in frames), check=True)
    return path


def key_of(r, clip_id):
    clips = [c for t in r.s.run(PROJECT)['tracks'] for c in t['clips']]
    return next(c for c in clips if c['id'] == clip_id)['content'].get('chromaKey')


def at(picture, point):
    """The mean colour of a small patch around a point given in fractions."""
    h, w = picture.shape[:2]
    x, y = round(point[0] * w), round(point[1] * h)
    return picture[y - 3:y + 4, x - 3:x + 4].reshape(-1, 3).mean(0)


def off(colour, wanted):
    return float(np.abs(colour - np.asarray(wanted)).max())


def through(picture):
    """How far the screen's places are from the track below, and the subject's from what was drawn, in levels."""
    return ({k: round(off(at(picture, p), PLATE)) for k, p in SCREEN.items()},
            {k: round(off(at(picture, p), c)) for k, (p, c) in SUBJECT.items()})


def preview(r, name):
    r.shot(name)
    return np.asarray(preview_crop(r.work / f'{name}.png', preview_rect(r)), np.float32)


def point(r, fraction, kind='pointerdown'):
    """Moves the pointer onto a point of the preview and, with `pointerdown`, presses there."""
    r.s.run("""const e = document.querySelector('[data-testid=screen-picker]'), b = e.getBoundingClientRect();
        const at = {clientX: b.left + arguments[0] * b.width, clientY: b.top + arguments[1] * b.height, bubbles: true, cancelable: true, button: 0};
        e.dispatchEvent(new PointerEvent('pointermove', at));
        if (arguments[2] === 'pointerdown') e.dispatchEvent(new PointerEvent('pointerdown', at));""", *fraction, kind)


def look(r, name):
    """The Chroma key section in view, at the smallest window, 1024 x 640, and at 1440 x 900."""
    for width, height, suffix in ((1024, 640, '-1024'), (1440, 900, '')):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        r.s.run(f"[...document.querySelectorAll('{SECTION} h3')].find((h) => h.textContent === 'Chroma key').closest('section').scrollIntoView({{block: 'center'}})")
        time.sleep(1)
        r.shot(name + suffix)


def place_above(r, name, start=0):
    """Puts a media item on a video track above the main one and returns the clip's id."""
    asset = next(a['id'] for a in r.s.run(PROJECT)['assets'] if a['name'] == name)
    r.s.call(EDIT, {'type': 'addOverlay', 'assetId': asset, 'startUs': start})
    found = lambda: next((c['id'] for t in r.s.run(PROJECT)['tracks'] if t['id'] != 'main' for c in t['clips'] if c['content'].get('assetId') == asset), None)
    return wait(found, 10)


@flow('chroma-key', 'A green screen with uneven light goes out of a clip above the main track: its colour is found, the '
      'track below shows through in the preview as in the export, hair and a yellow shirt stay, the eyedropper picks the '
      'colour by click and by keyboard, and an agent takes out a blue screen over MCP')
def chroma_key(r):
    green = video(r.work / 'green.mp4', [draw(GREEN, k) for k in range(60)])
    plate = video(r.work / 'plate.mp4', [np.full((SIZE[1], SIZE[0], 3), PLATE, np.uint8)] * 120)
    r.import_media(plate, green)
    r.add_clip('plate.mp4')
    r.s.call(EDIT, {'type': 'setCanvas', 'width': 1920, 'height': 1080})
    clip = place_above(r, 'green.mp4')
    if not r.check('the green screen lies on a track above', clip):
        return
    r.seek(1_000_000)
    r.focus_clip(clip)
    folded = lambda: r.s.run(f"""return [...document.querySelectorAll('{SECTION} section button[aria-expanded=false]')]
        .find((b) => b.querySelector('h3')?.textContent === 'Chroma key')?.innerText.replace(/\\s+/g, ' ').trim()""")
    r.check('Chroma key is folded in the Video tab and says Off', wait(lambda: folded() == 'Chroma key Off', 10), folded())
    unfold(r, 'Chroma key')
    look(r, 'inspector-off')

    # Keyboard: the switch, then Enter.
    r.s.run(f"document.querySelector('{SECTION} [role=switch][aria-label=\"Chroma key\"]').focus()")
    press('Return')
    key = wait(lambda: (k := key_of(r, clip)) and k['type'] == 'color' and k, 15)
    if not r.check('Enter on the switch turns the key on', key, key_of(r, clip)):
        return
    found = [int(key['color'][i:i + 2], 16) for i in (1, 3, 5)]
    shade = found[1] / GREEN[1]
    r.check('it finds a well lit shade of the screen', 0.6 < shade < 1.05 and off(np.array(found), np.array(GREEN) * shade) < 8, key)
    r.check('it starts in the middle of every setting', (key['strength'], key['softness'], key['spill']) == (0.5, 0.5, 0.5), key)
    look(r, 'inspector-on')
    r.s.run(f'{STORE}.select([])')
    time.sleep(1)
    screen, subject = through(preview(r, 'preview-keyed'))
    r.check('the paused preview shows the track below where the screen was', max(screen.values()) <= 12, screen)
    r.check('and the face and the yellow shirt as recorded', max(subject.values()) <= 14, subject)

    target = export(r, 'keyed.mp4')
    exported, engine = r.work / 'export.png', r.work / 'engine.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', '1', '-i', str(target), '-frames:v', '1', '-update', '1', str(exported)], check=True)
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), '1.0', str(engine), '1280'], env=r.env, check=True, capture_output=True)
    r.shots += [exported.name, engine.name]
    from PIL import Image
    screen, subject = through(np.asarray(Image.open(exported).convert('RGB'), np.float32))
    r.check('the export shows the same', max(screen.values()) <= 12 and max(subject.values()) <= 16, {'screen': screen, 'subject': subject})
    changed = changed_share(engine, exported)
    r.check('the exported frame matches the frame the renderer draws for the preview', changed < 0.005, f'{changed:.3%} of pixels differ')

    picks(r, clip)

    r.focus_clip(clip)
    before = key_of(r, clip)
    r.s.call(EDIT, {'type': 'updateClip', 'clipId': clip, 'background': {'type': 'color', 'color': '#2040c0'}})
    time.sleep(1)
    behind = at(preview(r, 'preview-color-behind'), SCREEN['lit'])
    r.check('Color fills where the screen was without the person model', off(behind, (0x20, 0x40, 0xc0)) <= 6, behind.round().tolist())
    r.key('z', ctrlKey=True)
    r.s.run(f"document.querySelector('{SECTION} [role=switch][aria-label=\"Chroma key\"]').click()")
    r.check('the switch turns the key off', wait(lambda: key_of(r, clip) is None, 5), key_of(r, clip))
    r.key('z', ctrlKey=True)
    r.check('Ctrl+Z brings the key back in one step', wait(lambda: key_of(r, clip) == before, 5), key_of(r, clip))
    switch = f"document.querySelector('{SECTION} [role=switch][aria-label=\"Chroma key\"]')"
    r.s.call(EDIT, {'type': 'updateClip', 'clipId': clip, 'chromaKey': {**before, 'strength': 0.7}})
    tuned = wait(lambda: (k := key_of(r, clip)) != before and k, 5)
    r.s.run(switch + '.click()')
    wait(lambda: key_of(r, clip) is None, 5)
    r.s.run(switch + '.click()')
    r.check('off and on again keeps the colour and the values', wait(lambda: key_of(r, clip) == tuned, 5), key_of(r, clip))
    says_what_to_do(r, clip)
    r.check('no error toast', not r.errors(), r.errors())
    over_mcp(r)


def picks(r, clip):
    """The eyedropper over the paused frame at 1 s."""
    r.focus_clip(clip)
    before = key_of(r, clip)
    open_picker = "document.querySelector('[data-pick-screen]').click()"
    r.s.run(open_picker)
    r.check('the eyedropper opens over the preview', wait(lambda: r.s.run(PICKER), 5))
    time.sleep(1)
    point(r, SCREEN['lit'], 'pointermove')
    shown = at(preview(r, 'picking'), (0.2, 0.2))
    r.check('the clip shows with its screen meanwhile', shown[1] > shown[0] * 1.8 and shown[1] > shown[2] * 1.4, shown.round().tolist())
    press('Escape')
    r.check('Esc leaves it without a change', wait(lambda: not r.s.run(PICKER), 5) and key_of(r, clip) == before, key_of(r, clip))

    r.s.run(open_picker)
    wait(lambda: r.s.run(PICKER), 5)
    time.sleep(0.5)
    point(r, SCREEN['shaded'])
    picked = wait(lambda: (k := key_of(r, clip)) != before and k, 5)
    shade = int(picked['color'][3:5], 16) / GREEN[1] if picked else None
    r.check('a click takes the colour there and keeps the settings',
            picked and 0.45 < shade < 0.65 and {**picked, 'color': 0} == {**before, 'color': 0}, picked)
    r.check('and closes the eyedropper', wait(lambda: not r.s.run(PICKER), 5))

    # By keyboard alone: Enter on the eyedropper, arrows, Enter.
    focused = "return document.activeElement?.hasAttribute('data-pick-screen')"
    r.check('the focus is back on the eyedropper', wait(lambda: r.s.run(focused), 5))
    press('Return')
    wait(lambda: r.s.run(PICKER), 5)
    time.sleep(0.5)
    ring = "return document.querySelector('[data-testid=screen-picker] > div').getBoundingClientRect().left"
    start, playhead = r.s.run(ring), r.s.run(f'return {STORE}.timeUs')
    press('Right')
    r.check('the right arrow moves the ring and not the playhead',
            wait(lambda: r.s.run(ring) == start + 1, 5) and r.s.run(f'return {STORE}.timeUs') == playhead, r.s.run(ring) - start)
    press('Return')
    keyed = wait(lambda: (k := key_of(r, clip)) != picked and k, 5)
    r.check('Enter takes the colour under the ring', keyed and int(keyed['color'][3:5], 16) / GREEN[1] > 0.85, keyed)
    r.check('no message is left', wait(lambda: r.s.run(SAID) == '', 5), r.s.run(SAID))


def says_what_to_do(r, clip):
    """Two clips with one key between them, and a clip on the main track without a screen, which has nothing behind it either."""
    section = f"""return [...document.querySelectorAll('{SECTION} h3')].find((h) => h.textContent === 'Chroma key').closest('section').innerText"""
    plate = r.track()[0]['id']
    r.s.run(f'{STORE}.select(arguments[0])', [plate, clip])
    r.check('with two clips selected it says for how many the key is on', wait(lambda: 'On for 1 of 2 clips' in r.s.run(section), 5), r.s.run(section))
    look(r, 'inspector-two-clips')
    r.focus_clip(plate)
    r.s.run(f"document.querySelector('{SECTION} [role=switch][aria-label=\"Chroma key\"]').click()")
    said = wait(lambda: 'No green or blue screen was found' in (t := r.s.run(section)) and t, 10)
    r.check('a clip without a screen says so and offers Pick color', said and 'Pick color' in said, r.s.run(section))
    r.check('a clip on the main track says that nothing is behind it', said and 'Nothing is behind this clip' in said, said)
    look(r, 'inspector-not-found')
    r.s.run(f"document.querySelector('{SECTION} [role=switch][aria-label=\"Chroma key\"]').click()")
    wait(lambda: key_of(r, plate) is None, 5)


def over_mcp(r):
    blue = video(r.work / 'blue.mp4', [draw(BLUE, k) for k in range(30)])
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Take out the blue screen'})['run_id']
        asset = bridge.call('import_media', {'run_id': run, 'paths': [str(blue)], 'request_id': 'media'})['asset_ids'][0]
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'add', 'edits': [
            {'type': 'addOverlay', 'assetId': asset, 'startUs': 2_500_000}]})
        clip = next(c['id'] for t in r.s.run(PROJECT)['tracks'] for c in t['clips'] if c['content'].get('assetId') == asset)
        key = {'type': 'updateClip', 'clipId': clip, 'chromaKey': {'type': 'color', 'color': 'auto', 'spill': 0.7}}
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'key', 'edits': [key]})
        now = wait(lambda: key_of(r, clip), 5)
        r.check('"auto" finds the blue screen and keeps the values it was sent', now and int(now['color'][5:], 16) > 110
                and int(now['color'][1:3], 16) < 40 and (now['strength'], round(now['spill'], 3)) == (0.5, 0.7), now)
        main = r.track()[0]['id']
        refused = bridge.rpc('tools/call', {'name': 'apply_edits', 'arguments': {'run_id': run, 'request_id': 'none', 'edits': [
            {**key, 'clipId': main, 'chromaKey': {'type': 'color', 'color': 'auto'}}]}})['result']
        r.check('a clip without a screen says so', refused.get('isError') and 'SCREEN_NOT_FOUND' in json.dumps(refused), refused)
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    r.s.run(f'{STORE}.select([])')
    r.seek(3_000_000)
    time.sleep(1.5)
    screen, subject = through(preview(r, 'preview-blue'))
    r.check('the preview shows the track below in place of the blue screen', max(screen.values()) <= 12 and max(subject.values()) <= 14,
            {'screen': screen, 'subject': subject})
