"""Flip. Flip horizontally and Flip vertically at the end of the inspector's rotation row mirror a picture inside its
box: the preview shows it mirrored, the keyboard reaches the buttons, one undo takes a flip back, the crop stays on the
same part of the picture and the preview's box goes around what shows, the timeline's frames mirror, the AI lock
disables the buttons with its reason, an agent flips with updateClip and reads it in get_state, and the export shows
the frame the CLI draws."""
import json, subprocess, time

from PIL import Image, ImageStat

from e2e.harness import CLI, Bridge, changed_share, export, flow, preview_crop, preview_rect, press, open_section, wait, webdriver

AT_US = 500_000
SECTION = "aside[aria-label=Inspector]"
BUTTON = SECTION + " button[data-flip={}]"


def clip(r):
    return r.s.run('return window.__nuzky.store.getState().snap.project.tracks[0].clips[0]', retries=3)


def flips(r):
    c = clip(r)['content']
    return [bool(c.get('flipHorizontal')), bool(c.get('flipVertical'))]


def select(r, ids):
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', ids)


def button(r, axis):
    """The flip button's pressed state, title and whether it is disabled, or None while it is not shown."""
    return r.s.run(f"""const b = document.querySelector('{BUTTON.format(axis)}'); if (!b) return null;
        return {{pressed: b.getAttribute('aria-pressed'), title: b.title, disabled: b.getAttribute('aria-disabled') === 'true'}};""")


def colour(image, fx, fy):
    """The mean colour around a point of a picture, in fractions of its width and height."""
    w, h = image.size
    box = (int(fx * w) - 4, int(fy * h) - 4, int(fx * w) + 4, int(fy * h) + 4)
    return tuple(round(v) for v in ImageStat.Stat(image.convert('RGB').crop(box)).mean)


def named(rgb):
    r, g, b = rgb
    if r > 180 and g > 160 and b < 90:
        return 'yellow'
    if r > 160 and g < 90 and b < 90:
        return 'red'
    if b > 160 and r < 90 and g < 120:
        return 'blue'
    if r < 30 and g < 30 and b < 30:
        return 'black'
    return f'{rgb}'


def corners(image):
    """What the picture shows in its four corners and the middle of its left and right halves."""
    return {at: named(colour(image, *p)) for at, p in
            {'top-left': (0.06, 0.04), 'top-right': (0.94, 0.04), 'bottom-left': (0.06, 0.96), 'bottom-right': (0.94, 0.96),
             'left': (0.25, 0.5), 'right': (0.75, 0.5)}.items()}


def preview(r, name, ready):
    """The preview once `ready` says it shows the last edit, or as it is after 10 s."""
    rect = preview_rect(r)

    def shot():
        r.shot(name)
        crop = preview_crop(r.work / f'{name}.png', rect)
        return crop if ready(crop) else None
    return wait(shot, 10, 0.5) or preview_crop(r.work / f'{name}.png', rect)


def engine_frame(r, us, name):
    path = r.work / f'{name}.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), f'{us / 1e6:.6f}', str(path), '720'], env=r.env, check=True,
                   capture_output=True)
    r.shots.append(path.name)
    return path


@flow('flip', 'Flip horizontally and vertically in the inspector mirror a picture in the preview, the timeline and the '
      'export as the CLI frame draws it; the keyboard, one undo, the crop and the box around it, the AI lock and agents')
def flipped(r):
    # Red on the left, blue on the right and a yellow corner at the top left, so every flip shows where it went.
    sides = r.work / 'sides.png'
    image = Image.new('RGB', (1080, 1920), (220, 30, 30))
    image.paste((30, 60, 220), (540, 0, 1080, 1920))
    image.paste((240, 210, 30), (0, 0, 220, 220))
    image.save(sides)
    r.import_media(sides)
    r.add_clip('sides.png')
    clip_id = clip(r)['id']
    r.seek(AT_US)
    select(r, [])
    drawn = lambda: r.s.run("return document.querySelector('section[aria-label=Preview] canvas').dataset.us")
    if not r.check('the preview draws the frame at the playhead', wait(lambda: drawn() == str(AT_US), 10), drawn()):
        return
    plain = preview(r, 'plain', lambda c: corners(c)['top-left'] == 'yellow')
    r.check('unflipped, the yellow corner is at the top left, red on the left and blue on the right',
            corners(plain) == {'top-left': 'yellow', 'top-right': 'blue', 'bottom-left': 'red', 'bottom-right': 'blue', 'left': 'red', 'right': 'blue'},
            corners(plain))

    # The two buttons end the rotation row of the selected picture.
    select(r, [clip_id])
    if not r.check('the inspector shows Flip horizontally and Flip vertically', wait(lambda: button(r, 'horizontal') and button(r, 'vertical'), 5),
                   r.s.run(f'return document.querySelector("{SECTION}")?.innerText')):
        r.shot('inspector-missing')
        return
    r.check('neither flip is on to start with', [button(r, a)['pressed'] for a in ('horizontal', 'vertical')] == ['false', 'false'])
    row = r.s.run(f"""const h = document.querySelector('{BUTTON.format("horizontal")}'), v = document.querySelector('{BUTTON.format("vertical")}');
        const rot = document.querySelector('{SECTION} input[aria-label="Rotation value"]');
        const box = (e) => e.getBoundingClientRect();
        return {{h: [box(h).width, box(h).height], v: [box(v).width, box(v).height], gap: box(v).left - box(h).right,
                 sameRow: Math.abs(box(h).top - box(rot).top) < 4 && box(h).left > box(rot).right,
                 radius: getComputedStyle(h).borderRadius, background: getComputedStyle(h).backgroundColor, icon: getComputedStyle(h).color}};""")
    r.check('each button is 30 × 26 with a 6 px radius and 6 px between them, right of the rotation field',
            row['h'] == [30, 26] and row['v'] == [30, 26] and row['gap'] == 6 and row['sameRow'] and row['radius'] == '6px', row)
    time.sleep(0.5)
    r.shot('inspector')

    # The keyboard reaches Flip horizontally and Enter flips the picture left to right, as one undo step.
    r.s.run(f'document.querySelector("{BUTTON.format("horizontal")}").focus()')
    press('Return')
    r.check('Enter on Flip horizontally flips the picture left to right', wait(lambda: flips(r) == [True, False], 5), flips(r))
    r.check('Flip horizontally shows on', wait(lambda: button(r, 'horizontal')['pressed'] == 'true', 5), button(r, 'horizontal'))
    r.shot('inspector-flipped')
    select(r, [])
    mirrored = preview(r, 'flipped-horizontally', lambda c: corners(c)['top-right'] == 'yellow')
    r.check('the preview shows the picture mirrored: the yellow corner at the top right, blue on the left',
            corners(mirrored)['top-right'] == 'yellow' and corners(mirrored)['left'] == 'blue' and corners(mirrored)['right'] == 'red',
            corners(mirrored))
    r.key('z', ctrlKey=True)
    r.check('one undo takes the flip back', wait(lambda: flips(r) == [False, False], 5), flips(r))
    select(r, [clip_id])
    wait(lambda: button(r, 'horizontal'), 5)
    r.s.run(f'document.querySelector("{BUTTON.format("horizontal")}").click()')
    r.check('a click flips it again', wait(lambda: flips(r) == [True, False], 5), flips(r))

    # Flip vertically turns it upside down too: the yellow corner goes to the bottom right.
    select(r, [clip_id])
    wait(lambda: button(r, 'vertical'), 5)
    r.s.run(f'document.querySelector("{BUTTON.format("vertical")}").click()')
    r.check('Flip vertically flips it top to bottom as well', wait(lambda: flips(r) == [True, True], 5), flips(r))
    select(r, [])
    both = preview(r, 'flipped-both', lambda c: corners(c)['bottom-right'] == 'yellow')
    r.check('the preview shows the yellow corner at the bottom right', corners(both)['bottom-right'] == 'yellow', corners(both))
    r.s.run('window.__nuzky.store.getState().edit({type: "updateClip", clipId: arguments[0], flipVertical: false})', clip_id)
    wait(lambda: flips(r) == [True, False], 5)

    # On the timeline the clip's frames are mirrored too.
    mirror = r.s.run("""const c = document.querySelector(`[data-clip-id='${arguments[0]}']`);
        return [...c.querySelectorAll('div')].map((d) => d.style.transform).find((t) => t) ?? null;""", clip_id)
    r.check("the timeline mirrors the clip's frames", mirror == 'scale(-1, 1)', mirror)

    # The eyedropper of Chroma key takes the colour that shows under it, not the one at the same place of the file.
    key = "return window.__nuzky.store.getState().snap.project.tracks[0].clips[0].content.chromaKey?.color ?? null"
    r.s.run("""window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0],
        chromaKey: {type: 'color', color: '#00ff00', strength: 0.1, softness: 0.1, spill: 0}})""", clip_id)
    select(r, [clip_id])
    open_section(r, 'Chroma key')
    wait(lambda: r.s.run("const b = document.querySelector('[data-pick-screen]'); b?.click(); return !!b"), 5)
    wait(lambda: r.s.run("return !!document.querySelector('[data-testid=screen-picker]')"), 5)
    time.sleep(0.5)
    r.s.run("""const p = document.querySelector('[data-testid=screen-picker]'), b = p.getBoundingClientRect();
        p.dispatchEvent(new PointerEvent('pointerdown', {clientX: b.left + b.width / 4, clientY: b.top + b.height / 2, button: 0, bubbles: true, cancelable: true}));""")
    picked = wait(lambda: (c := r.s.run(key)) and c != '#00ff00' and c, 10) or r.s.run(key)
    r.check('the eyedropper on the left, where blue shows, takes blue',
            picked and named(tuple(int(picked[i:i + 2], 16) for i in (1, 3, 5))) == 'blue', picked)
    r.s.run("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], chromaKey: {type: 'none'}})", clip_id)
    wait(lambda: r.s.run(key) is None, 5)

    # Crop's Left cuts what shows on the left: the picture's right side, kept on the picture as it flips.
    select(r, [clip_id])
    open_section(r, 'Crop and shape')
    field = f"document.querySelector('{SECTION} input[aria-label=\"Crop left\"]')"
    wait(lambda: r.s.run(f'const f = {field}; if (!f) return false; f.focus(); f.select(); return true'), 5)
    time.sleep(0.3)
    for key in '25':
        press(key)
    press('Return')
    crop = wait(lambda: (c := clip(r)['content']['transform'].get('crop')) and c.get('right', 0) > 0 and c, 5) or clip(r)['content']['transform'].get('crop')
    r.check("Left in Crop cuts the side shown on the left, the picture's right", crop and abs(crop.get('right', 0) - 0.25) < 1e-6 and not crop.get('left'), crop)
    bounds = r.s.call('window.__nuzky.api.layerBounds(arguments[0]).then((b) => JSON.stringify(b))', AT_US)
    shown = json.loads(bounds['value'])[0] if bounds['ok'] else None
    width = r.s.run('return window.__nuzky.store.getState().snap.project.canvas.width')
    r.check("the preview's box goes around what shows: from a quarter of the way in to the right edge",
            shown and abs(shown['corners'][0][0] - 0.25 * width) < 1 and abs(shown['corners'][1][0] - width) < 1, shown)
    time.sleep(0.5)
    r.shot('cropped-selected')
    select(r, [])
    cut = preview(r, 'cropped', lambda c: corners(c)['left'] == 'black')
    r.check('the preview cuts the left quarter and keeps the mirrored picture beside it',
            named(colour(cut, 0.1, 0.5)) == 'black' and corners(cut)['right'] == 'red', corners(cut))

    # Under the AI lock the buttons are disabled and say why; an agent flips with updateClip and reads it in get_state.
    select(r, [clip_id])
    open_section(r, 'Transform')
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Flip'})['run_id']
        r.check('the app shows the AI lock', wait(lambda: r.state()['aiRun'], 5))
        locked = wait(lambda: (b := button(r, 'vertical')) and b['disabled'] and b, 5) or button(r, 'vertical')
        r.check('under the lock the flip buttons are disabled with the reason', locked and locked['disabled'] and locked['title'].startswith('AI is editing'), locked)
        r.shot('inspector-locked')
        r.s.run(f'document.querySelector("{BUTTON.format("vertical")}").click()')
        time.sleep(0.5)
        r.check('a click under the lock flips nothing', flips(r) == [True, False], flips(r))
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'flip', 'edits': [{'type': 'updateClip', 'clipId': clip_id, 'flipVertical': True}]})
        state = bridge.call('get_state', {'clip_ids': [clip_id]})
        content = next(c for t in state['tracks'] for c in t['clips'] if c['id'] == clip_id)['content']
        r.check('get_state gives the agent both flips', content.get('flipHorizontal') is True and content.get('flipVertical') is True, content)
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    wait(lambda: not r.state()['aiRun'], 5)
    r.check("the agent's flip reaches the app", wait(lambda: flips(r) == [True, True], 5), flips(r))

    # The export shows the frame the CLI draws for the preview.
    select(r, [])
    time.sleep(1.5)
    engine = engine_frame(r, AT_US, 'engine')
    out = export(r, 'flip.mp4')
    exported = r.work / 'export.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(out), '-vf', f'select=eq(n\\,{AT_US * 30 // 1_000_000})',
                    '-frames:v', '1', '-update', '1', str(exported)], check=True)
    r.shots.append(exported.name)
    r.check('the exported frame matches the frame the CLI draws', changed_share(engine, exported) < 0.002,
            f'{changed_share(engine, exported):.3%} of pixels differ')
    out_image = Image.open(exported).convert('RGB')
    r.check('the export is flipped both ways with the crop on the same part of the picture',
            corners(out_image)['bottom-left'] == 'black' and named(colour(out_image, 0.94, 0.96)) == 'yellow', corners(out_image))
    r.check('no error toast', not r.errors(), r.errors())

    # Proof of the look: the inspector in the largest and the smallest window, the flips off again.
    r.s.run('window.__nuzky.store.getState().edit({type: "updateClip", clipId: arguments[0], flipHorizontal: false, flipVertical: false})', clip_id)
    select(r, [clip_id])
    wait(lambda: flips(r) == [False, False], 5)
    for width, height, name in ((1440, 900, 'look'), (1512, 945, 'look-1512'), (1024, 640, 'look-1024')):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        r.s.run(f'document.querySelector("{BUTTON.format("horizontal")}")?.scrollIntoView({{block: "center"}})')
        time.sleep(1)
        r.shot(name)
