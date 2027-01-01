"""Crop in the preview. A double click on a picture, C or the inspector's Crop… shows it whole, upright and as large as the
preview has room, with what the crop cuts off darkened. A ratio gives the crop that exact shape, a drag keeps it and moves
which part stays, Shift keeps the shape without one, Esc changes nothing and Done is one undo step. It holds for a picture
turned, flipped and scaled past the frame and for one with keyframes, whose zoom goes on inside the crop, and the export
shows the part that was chosen. A double click on a text opens nothing."""
import json, subprocess

from PIL import Image

from e2e.harness import CLI, FIXTURES, MACOS, flow, pointer, preview_crop, preview_rect, wait

SEND = """const [selector, [dx, dy], more] = arguments, el = document.querySelector(selector), b = el.getBoundingClientRect();
    const [x, y] = [b.left + b.width / 2, b.top + b.height / 2];
    const send = (type, clientX, clientY, to) => to.dispatchEvent(new PointerEvent(type, {clientX, clientY, button: 0, bubbles: true, cancelable: true, ...more}));
    send('pointerdown', x, y, el); send('pointermove', x + dx / 2, y + dy / 2, window); send('pointermove', x + dx, y + dy, window); send('pointerup', x + dx, y + dy, window);"""
FRAME = """const f = document.querySelector('[data-crop-frame]')?.getBoundingClientRect(), o = document.querySelector('[data-testid=crop-overlay]')?.getBoundingClientRect();
    return f && {left: (f.left - o.left) / o.width, top: (f.top - o.top) / o.height, right: (f.right - o.left) / o.width, bottom: (f.bottom - o.top) / o.height, ratio: f.width / f.height, across: o.width, down: o.height};"""
AT_US = 1_000_000


@flow('crop', 'Crop a picture in the preview to a ratio: opened by a double click, a key or the inspector, dragged, moved, cancelled and undone, '
      'also turned, flipped, scaled and with keyframes, the same in the export')
def crop(r):
    # Red grows to the right and green down, so a colour says which point of the picture it is.
    picture = r.work / 'colours.png'
    image = Image.new('RGB', (1600, 900))
    image.putdata([(x * 255 // 1599, y * 255 // 899, 60) for y in range(900) for x in range(1600)])
    image.save(picture)
    r.import_media(picture)
    r.add_clip(picture.name)
    clip = r.track()[0]['id']
    edit = lambda *cmds: r.s.call('window.__nuzky.store.getState().edit(arguments[0])', list(cmds))
    held = lambda: r.s.run('return window.__nuzky.store.getState().snap.project.tracks.find((t) => t.id === "main").clips[0]')
    cropped = lambda: held()['content']['transform'].get('crop')
    select = lambda ids: r.s.run('window.__nuzky.store.getState().select(arguments[0])', ids)
    revision = lambda: r.s.run('return window.__nuzky.store.getState().snap.revision')
    undo = lambda: r.s.call('window.__nuzky.store.getState().undo()')
    frame = lambda: r.s.run(FRAME)
    ratio = lambda name: r.s.run('document.querySelector(`[data-crop-ratio="${arguments[0]}"]`).click()', name)
    drag = lambda grip, by, **more: r.s.run(SEND, '[data-crop-body]' if grip == 'body' else f'[data-crop-grip={grip}]', by, more)
    done = lambda: r.s.run("document.querySelector('[data-crop-done]').click()")
    near = lambda a, b, by=.004: abs(a - b) <= by

    def double_click(x, y):
        """On the point of the preview's frame at these shares of its width and height."""
        rect = preview_rect(r)
        x, y = rect['left'] + x * rect['width'], rect['top'] + y * rect['height']
        if MACOS:
            for clicks in (1, 2):
                pointer('down', x, y, clicks)
                pointer('up', x, y, clicks)
        else:
            r.s.run("""const [clientX, clientY] = arguments, el = document.elementFromPoint(clientX, clientY);
                el.dispatchEvent(new PointerEvent('pointerdown', {clientX, clientY, button: 0, bubbles: true}));
                window.dispatchEvent(new PointerEvent('pointerup', {clientX, clientY, button: 0}));
                el.dispatchEvent(new MouseEvent('dblclick', {clientX, clientY, bubbles: true, detail: 2}));""", x, y)

    def drawn(name, right):
        """The preview's picture once `right` says it shows the last change, or as it is after 8 s."""
        def look():
            r.shot(name)
            shown = preview_crop(r.work / f'{name}.png', preview_rect(r))
            return shown if right(shown) else None
        return wait(look, 8, .3) or preview_crop(r.work / f'{name}.png', preview_rect(r))

    def place(shown, at):
        """Which point of the recorded picture shows at `at`, in shares of both."""
        red, green, blue = shown.getpixel((min(shown.width - 1, int(at[0] * shown.width)), min(shown.height - 1, int(at[1] * shown.height))))
        return (red / 255, green / 255) if abs(blue - 60) < 25 else None

    def exported(name, at_us):
        r.wait_saved()
        file = r.work / f'{name}.png'
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), str(at_us / 1e6), str(file), '1080'], env=r.env, check=True, capture_output=True)
        r.shots.append(file.name)
        return Image.open(file).convert('RGB')

    def kept(name, at_us, chosen, shape):
        """Whether what the crop showed inside its corners is what the export and the preview show inside the clip's, and in that shape."""
        bounds = json.loads(r.s.call('window.__nuzky.api.layerBounds(arguments[0]).then((b) => JSON.stringify(b))', at_us)['value'])
        corners = next(b for b in bounds if b['clipId'] == clip)['corners']
        xs, ys = [c[0] for c in corners], [c[1] for c in corners]
        box = (min(xs), min(ys), max(xs), max(ys))
        canvas = r.s.run('const c = window.__nuzky.store.getState().snap.project.canvas; return [c.width, c.height]')
        out = exported(name, at_us)
        select([])
        r.seek(at_us)
        shown = drawn(f'{name}-preview', lambda p: near(sum(p.resize((1, 1)).getpixel((0, 0))), sum(out.resize((1, 1)).getpixel((0, 0))), 6))
        select([clip])
        apart = []
        for (u, v), point in chosen.items():
            at = ((box[0] + u * (box[2] - box[0])) / canvas[0], (box[1] + v * (box[3] - box[1])) / canvas[1])
            if 0 < at[0] < 1 and 0 < at[1] < 1:
                apart += [(place(p, at), point) for p in (out, shown)]
        same = apart and all(a and near(a[0], b[0], .02) and near(a[1], b[1], .02) for a, b in apart)
        return same and near((box[2] - box[0]) / (box[3] - box[1]) / shape, 1), {'box': box, 'apart': apart}

    def inside(name):
        """The points of the picture the open crop shows a tenth inside its corners and in its middle."""
        f = frame()
        at = lambda u, v: (f['left'] + u * (f['right'] - f['left']), f['top'] + v * (f['bottom'] - f['top']))
        spots = [(.1, .1), (.9, .1), (.9, .9), (.1, .9), (.4, .4)]
        shown = drawn(name, lambda p: all(place(p, at(*s)) for s in spots))
        return {s: place(shown, at(*s)) for s in spots}

    edit({'type': 'setCanvas', 'width': 1080, 'height': 1920})
    r.focus_clip(clip)
    r.seek(AT_US)
    before = revision()
    double_click(.5, .5)
    r.check('a double click on the picture opens its crop', wait(frame, 5))
    whole = drawn('opened', lambda p: (a := place(p, (.02, .03))) and a[0] < .05 and (b := place(p, (.98, .97))) and b[0] > .95)
    f = frame()
    r.check('the whole picture shows, larger than in the tall frame', near(f['ratio'], 16 / 9, .01) and place(whole, (.02, .03)) and place(whole, (.98, .97)) and f['across'] > 400, f)
    ratio('9:16')
    f = wait(lambda: (f := frame()) and near(f['ratio'], 9 / 16) and f, 3) or frame()
    r.check('9:16 takes the largest vertical part, in the middle', near(f['ratio'], 9 / 16) and near(f['bottom'] - f['top'], 1) and near((f['left'] + f['right']) / 2, .5), f)
    dark = drawn('ratio', lambda p: sum(p.getpixel((int(.9 * p.width), p.height // 2))) < 200)
    r.check('what falls off is darkened and still there', 40 < sum(dark.getpixel((int(.9 * dark.width), dark.height // 2))) < 200, dark.getpixel((int(.9 * dark.width), dark.height // 2)))
    drag('top-left', (0, round(f['down'] * .2)))
    f = frame()
    r.check('a corner sizes it and keeps the ratio', near(f['ratio'], 9 / 16) and f['bottom'] - f['top'] < .95, f)
    drag('body', (120, 0))
    g = frame()
    r.check('a drag inside moves what is kept', g['left'] > f['left'] + .1 and near(g['ratio'], 9 / 16) and near(g['top'], f['top']), [f, g])
    drag('body', (2000, 2000))
    r.check('and stops at the picture’s edge', near(frame()['right'], 1) and near(frame()['bottom'], 1) and near(frame()['ratio'], 9 / 16), frame())
    r.key('z', ctrlKey=True)
    r.check('Ctrl+Z takes the last drag back', near(frame()['left'], g['left']), frame())
    r.key('Escape')
    r.check('Esc closes it and changes nothing', wait(lambda: not frame(), 3) and revision() == before and cropped() is None, [revision(), cropped()])

    r.key('c')
    r.check('C opens it again, from the start', wait(frame, 5) and near(frame()['ratio'], 16 / 9, .01), frame())
    drag('right', (-200, 0), shiftKey=True)
    r.check('Shift keeps the shape without a ratio', near(frame()['ratio'], 16 / 9, .01) and frame()['right'] < .9, frame())
    drag('right', (-60, 0))
    r.check('without it an edge moves alone', frame()['ratio'] < 1.7, frame())
    for name, shape in (('16:9', 16 / 9), ('1:1', 1), ('4:5', .8), ('original', 16 / 9), ('9:16', 9 / 16)):
        ratio(name)
        r.check(f'{name} gives that shape', wait(lambda: near(frame()['ratio'], shape, .01), 3), frame())
    drag('body', (150, 0))
    chosen = inside('chosen')
    r.key('Enter')
    r.check('Enter crops the clip', wait(lambda: not frame() and cropped(), 5), cropped())
    r.check('it kept what was chosen, in 9:16, in the preview and the export', *kept('plain', AT_US, chosen, 9 / 16))
    r.key('c')
    r.check('opened again, it has its ratio chosen', wait(lambda: r.s.run("return document.querySelector('[data-crop-ratio][aria-pressed=true]')?.dataset.cropRatio") == '9:16', 5))
    r.key('Escape')
    undo()
    r.check('the crop is one undo step', wait(lambda: cropped() is None, 5), cropped())

    # Turned a quarter, flipped and larger than the frame: the ratio is that of the picture as it shows.
    plain = {'x': .1, 'y': -.05, 'scale': 1, 'rotation': 0, 'opacity': 1}
    edit({'type': 'updateClip', 'clipId': clip, 'transform': {**plain, 'rotation': 90, 'scale': 2.4}, 'flipHorizontal': True})
    r.key('c')
    wait(lambda: (f := frame()) and near(f['ratio'], 9 / 16, .01), 5)
    r.check('a turned and enlarged picture shows whole, as it is turned', near(frame()['ratio'], 9 / 16, .01) and frame()['right'] == 1, frame())
    ratio('4:5')
    drag('top-right', (-30, 60))
    drag('body', (25, -40))
    chosen = inside('turned')
    f = frame()
    done()
    r.check('Done crops it', wait(lambda: not frame() and cropped(), 5), cropped())
    r.check('turned, flipped and enlarged, the export keeps what was chosen', *kept('turned-export', AT_US, chosen, .8))
    undo()
    edit({'type': 'updateClip', 'clipId': clip, 'transform': plain, 'flipHorizontal': False})

    # A zoom goes on inside the crop, which is the same all along.
    edit({'type': 'setKeyframes', 'clipId': clip, 'keyframes': [{'tUs': 0, 'transform': plain, 'ease': 'linear'}, {'tUs': 2_000_000, 'transform': {**plain, 'scale': 1.6}, 'ease': 'linear'}]})
    r.key('c')
    wait(frame, 5)
    ratio('1:1')
    drag('body', (-90, 0))
    chosen = inside('keyframes')
    done()
    crops = lambda: [k['transform'].get('crop') for k in held()['keyframes']]
    r.check('a picture that zooms is cropped in every keyframe, and none is added', wait(lambda: len(crops()) == 2 and all(crops()) and crops()[0] == crops()[1], 5), crops())
    for at in (300_000, 1_700_000):
        r.check(f'the export keeps what was chosen at {at / 1e6} s', *kept(f'keyframes-{at}', at, chosen, 1))
    undo()
    r.check('which is one undo step too', wait(lambda: not any(crops()), 5), crops())

    # A crop that changes between keyframes stays as it is when the playhead moves under the open crop.
    wide = {'left': 0, 'top': 0, 'right': 0, 'bottom': 0}
    edit({'type': 'setKeyframes', 'clipId': clip, 'keyframes': [{'tUs': 0, 'transform': {**plain, 'crop': wide}, 'ease': 'linear'}, {'tUs': 2_000_000, 'transform': {**plain, 'crop': {**wide, 'left': .4}}, 'ease': 'linear'}]})
    r.seek(500_000)
    before = revision()
    r.key('c')
    wait(frame, 5)
    r.seek(1_500_000)
    done()
    r.check('a moving crop opened and closed at another time adds nothing', wait(lambda: not frame(), 5) and revision() == before, crops())
    r.seek(500_000)
    r.key('c')
    wait(frame, 5)
    drag('left', (60, 0))
    r.s.run("window.__nuzky.store.getState().select([]); window.__nuzky.store.getState().seek(1500000)")
    times = lambda: [k['tUs'] for k in held()['keyframes']]
    r.check('and a change goes where it was made', wait(lambda: times() == [0, 500_000, 2_000_000], 5), times())
    r.focus_clip(clip)

    # Where a text lies over the picture, the double click is the text's.
    edit({'type': 'setKeyframes', 'clipId': clip, 'keyframes': []}, {'type': 'updateClip', 'clipId': clip, 'transform': {**plain, 'x': 0, 'y': 0}})
    r.s.run("window.__nuzky.store.getState().edit({type: 'addText', text: 'Title', startUs: 0, style: {fontSize: 160, color: '#ffffff'}})")
    texts = lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks.filter((t) => t.kind === 'text').flatMap((t) => t.clips.map((c) => c.id))")
    if r.check('a text goes over the picture', wait(texts, 5)):
        b = json.loads(r.s.call('window.__nuzky.api.layerBounds(arguments[0]).then((b) => JSON.stringify(b))', AT_US)['value'])
        c = next(x for x in b if x['clipId'] == texts()[0])['corners']
        r.seek(AT_US)
        double_click((c[0][0] + c[2][0]) / 2 / 1080, (c[0][1] + c[2][1]) / 2 / 1920)
        r.check('a double click on it selects it and opens no crop', wait(lambda: r.s.run('return window.__nuzky.store.getState().selection') == texts(), 5) and not frame())

    # A video crops the same, from the inspector, and playing it puts the crop on.
    video = FIXTURES / 'wide.mp4'
    r.import_media(video)
    r.add_clip(video.name)
    second = r.track()[1]
    r.focus_clip(second['id'])
    r.seek(second['startUs'] + 500_000)
    r.s.run("[...document.querySelectorAll('aside[aria-label=Inspector] button')].find((b) => b.textContent.trim() === 'Crop…').click()")
    r.check('Crop… in the inspector opens the crop of a video', wait(frame, 5))
    ratio('1:1')
    r.shot('video')
    r.s.run('window.__nuzky.store.getState().togglePlay()')
    r.check('playing the video keeps the crop', wait(lambda: not frame() and r.s.run('return window.__nuzky.store.getState().snap.project.tracks.find((t) => t.id === "main").clips[1].content.transform.crop ?? null'), 5))
    r.check('no error toast', not r.errors(), r.errors())
