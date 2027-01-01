"""Several masks on one clip: shapes added from their tiles and the menu, moved, sized, turned and softened by their handles in
the preview, one subtracting from another, their order changed by drag and by keyboard, a shape drawn point by point with the
pointer and with the keyboard, and all of it through keyframes. The exported frame shows what the preview does, an agent sets
masks over MCP, and a project with one mask opens and saves as it was."""
import json, subprocess, time as clock

from PIL import Image

from e2e.harness import CLI, FIXTURES, MACOS, Bridge, flow, pointer, press as real_key, preview_crop, preview_rect, open_section, wait

HANDLE = """const at = (el) => { const b = el.getBoundingClientRect(); return [b.left + b.width / 2, b.top + b.height / 2]; };
    const send = (type, [clientX, clientY], to, more) => to.dispatchEvent(new PointerEvent(type, {clientX, clientY, button: 0, bubbles: true, cancelable: true, ...more}));"""
PEN = "return document.querySelector('[data-mask-done]')?.parentElement?.innerText ?? ''"


@flow('masks', 'Stack masks on a clip: shapes from the tiles and the menu, moved and sized in the preview, subtracted, put in '
      'another order, drawn point by point and moved by keyframes, the same in the export, and set by an agent over MCP')
def masks(r):
    video = FIXTURES / 'talking-head.mov'
    r.import_media(video)
    r.add_clip(video.name)
    clip = r.track()[0]['id']
    held = lambda: r.s.run('return window.__nuzky.store.getState().snap.project.tracks[0].clips[0]')
    listed = lambda t: t.get('masks') or ([t['mask']] if t.get('mask') else [])
    now = lambda: listed(held()['content']['transform'])
    edit = lambda cmd: r.s.call('window.__nuzky.store.getState().edit(arguments[0])', cmd)
    undo = lambda: r.s.call('window.__nuzky.store.getState().undo()')
    tile = lambda kind: r.s.run("document.querySelector(`[aria-label='Mask shape'] [data-look=${arguments[0]}]`).click()", kind)
    rows = lambda: r.s.run("return [...document.querySelectorAll('[data-mask-row]')].map((li) => li.dataset.maskRow)")
    press = lambda name: r.s.run("[...document.querySelectorAll('aside[aria-label=Inspector] button')].find((b) => b.textContent.trim() === arguments[0] || b.ariaLabel === arguments[0]).click()", name)

    def drag(selector, by, index=0):
        """Drags what `selector` finds by a share of the preview's width and height."""
        rect = preview_rect(r)
        r.s.run(HANDLE + """const [selector, index, dx, dy] = arguments, el = document.querySelectorAll(selector)[index];
            const [x, y] = at(el), to = [x + dx, y + dy];
            send('pointerdown', [x, y], el); send('pointermove', [x + dx / 2, y + dy / 2], window); send('pointermove', to, window); send('pointerup', to, window);""",
                selector, index, by[0] * rect['width'], by[1] * rect['height'])

    def menu(name):
        press('Add mask')
        r.s.run("[...document.querySelectorAll('[data-menu] [data-index]')].find((i) => i.textContent.trim() === arguments[0]).click()", name)

    def same_as_export(name, at_us):
        """How far the preview is from the frame the export draws, per channel, once it has settled."""
        import numpy as np
        from PIL import Image
        r.seek(at_us)
        r.wait_saved()
        file = r.work / f'{name}-frame.png'
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), str(at_us / 1e6), str(file), '540'], env=r.env, check=True, capture_output=True)
        # The handles lie over the preview; without a selection it is the picture alone.
        r.s.run('window.__nuzky.store.getState().select([])')

        def apart():
            r.shot(name)
            shown = preview_crop(r.work / f'{name}.png', preview_rect(r))
            exported = np.asarray(Image.open(file).convert('RGB').resize(shown.size, Image.LANCZOS), dtype=int)
            return float(np.abs(np.asarray(shown, dtype=int) - exported).mean())
        near = wait(lambda: (d := apart()) < 3 and [d], 8)
        r.focus_clip(clip)
        return near or apart()

    r.focus_clip(clip)
    r.seek(1_000_000)
    r.check('Mask is a section of the Shape page', open_section(r, 'Mask'))
    show = lambda name: (r.s.run("document.querySelector(\"[aria-label='Mask shape'], [data-mask-shape], [data-mask-row]\").scrollIntoView({block: 'center'})"), r.shot(name))
    show('shapes')
    tile('heart')
    r.check('a tile adds its shape in the middle', wait(lambda: rows() == ['heart'] and now()[0]['x'] == 0, 5), now())
    r.check('and its handles take the place of the clip’s', wait(lambda: r.s.run("return document.querySelectorAll('[data-mask-handle]').length") == 10, 5) and not r.s.run("return !!document.querySelector('[data-handle=scale]')"))
    drag('[data-mask-handle=corner]', (.12, .07), 2)
    r.check('a corner sizes it', wait(lambda: now()[0]['width'] > .6, 5), now())
    drag('[data-mask-body]', (.01, -.12))
    r.check('a drag inside it moves it and holds onto the middle', wait(lambda: now()[0]['x'] == 0 and -.15 < now()[0]['y'] < -.09, 5), now())
    drag('[data-mask-handle=feather]', (0, .03))
    r.check('the handle under it softens the edge', wait(lambda: now()[0]['feather'] > .05, 5), now())
    drag('[data-mask-handle=rotate]', (.06, .01))
    r.check('the one above it turns it', wait(lambda: now()[0]['rotation'] > 5, 5), now())
    show('heart')
    menu('Circle')
    r.check('Add mask puts another on the clip and chooses it', wait(lambda: rows() == ['heart', 'circle'], 5), rows())
    press('Subtract')
    drag('[data-mask-body]', (0, -.12))
    r.check('it takes its part out of the first', wait(lambda: now()[1].get('mode') == 'subtract' and now()[1]['y'] < -.09, 5), now())
    show('subtracted')
    d = same_as_export('subtracted-alone', 1_000_000)
    r.check('the export shows the same', isinstance(d, list), d)

    r.s.run("""document.querySelectorAll('[data-mask-grip]')[1].focus();
        document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowUp', bubbles: true, cancelable: true}))""")
    r.check('↑ on its grip puts it first', wait(lambda: rows() == ['circle', 'heart'], 5) and r.s.run("return document.activeElement.ariaLabel") == 'Move Circle, mask 1 of 2', rows())
    r.s.run(HANDLE + """const grips = document.querySelectorAll('[data-mask-grip]'), [from, to] = [at(grips[0]), at(grips[1])];
        send('pointerdown', from, grips[0]); send('pointermove', to, window); send('pointerup', to, window);""")
    r.check('and a drag puts it back', wait(lambda: rows() == ['heart', 'circle'], 5), rows())

    before = now()
    menu('Draw')
    r.check('Draw opens the pen with the whole picture', wait(lambda: 'Click around the part' in r.s.run(PEN), 5), r.s.run(PEN))
    rect = preview_rect(r)
    click = lambda x, y: r.s.run(HANDLE + "send('pointerdown', arguments[0], document.querySelector('[data-testid=mask-pen]'))", [rect['left'] + x * rect['width'], rect['top'] + y * rect['height']])
    for x, y in ((.3, .62), (.7, .62), (.8, .8), (.5, .9), (.2, .8)):
        click(x, y)
    show('pen')
    r.key('Backspace')
    r.check('Backspace takes the last point back', r.s.run("return document.querySelectorAll('[data-pen-point]').length") == 4)
    r.check('nothing in the project changed yet', now() == before)
    click(.3, .62)
    r.check('a click on the first point closes the shape', wait(lambda: rows() == ['heart', 'circle', 'path'] and len(now()[2]['points']) == 4, 5), now())
    r.check('which is where it was drawn', abs(now()[2]['x'] - .05) < .02 and abs(now()[2]['width'] - .5) < .02 and abs(now()[2]['y'] - .26) < .02, now()[2])
    drag('[data-mask-point]', (-.1, 0))
    r.check('a point moves alone', wait(lambda: now()[2]['width'] > .55 and len(now()[2]['points']) == 4, 5), now()[2])
    r.s.run("document.querySelector('[data-mask-insert]').click()")
    r.check('a side takes another point', wait(lambda: len(now()[2]['points']) == 5, 5), now()[2])
    show('drawn')
    if MACOS:
        # A real click: WebKit there takes the focus from a button that is clicked, and Delete would remove the clip.
        at = r.s.run(HANDLE + "return at(document.querySelectorAll('[data-mask-point]')[4])")
        pointer('down', *at)
        pointer('up', *at)
        real_key('Delete')
    else:
        r.s.run("""document.querySelectorAll('[data-mask-point]')[4].focus();
            document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {key: 'Delete', bubbles: true, cancelable: true}))""")
    r.check('and Delete removes the point in focus, not the clip', wait(lambda: len(now()[2]['points']) == 4 and r.s.run("return document.activeElement.hasAttribute('data-mask-point')"), 5) and len(r.track()) == 1, now()[2])
    r.key('Escape')
    r.check('Esc gives the handles back to the clip', wait(lambda: r.s.run("return !!document.querySelector('[data-handle=scale]') && !document.querySelector('[data-mask-handle]')"), 5) and r.s.run('return window.__nuzky.store.getState().selection') == [clip])

    menu('Draw')
    wait(lambda: r.s.run(PEN), 5)
    r.s.run("document.querySelector('[data-testid=mask-pen]').focus()")
    for keys in (['ArrowRight'] * 3, ['ArrowDown'] * 3, ['ArrowLeft'] * 3):
        for key in keys:
            r.key(key, shiftKey=True)
        r.key(' ')
    r.key('Enter')
    r.check('the keyboard draws one too', wait(lambda: rows()[3:] == ['path'], 5), rows())
    undo()
    r.check('drawing is one undo step', wait(lambda: len(rows()) == 3, 5), rows())

    transform = held()['content']['transform']
    moved = [{**m, 'y': m['y'] + .15} for m in listed(transform)]
    edit({'type': 'setKeyframes', 'clipId': clip, 'keyframes': [{'tUs': 0, 'transform': transform, 'ease': 'linear'},
          {'tUs': 2_000_000, 'transform': {**{k: v for k, v in transform.items() if k != 'mask'}, 'masks': moved}, 'ease': 'linear'}]})
    d = same_as_export('keyframed', 1_500_000)
    r.check('between keyframes the preview and the export show the masks in the same place', isinstance(d, list), d)
    for row in (0, 2):
        r.s.run("document.querySelectorAll('[data-mask-row] button[aria-pressed]')[arguments[0]].click()", row)
    wait(lambda: r.s.run("return !!document.querySelector('[data-mask-insert]')"), 5)
    r.s.run("document.querySelector('[data-mask-insert]').click()")
    r.check('a point added between keyframes is in both, where each has the shape', wait(lambda: all(len(listed(k['transform'])[2]['points']) == 5 for k in held()['keyframes']), 5)
            and abs(listed(held()['keyframes'][1]['transform'])[2]['y'] - moved[2]['y']) < .001, held()['keyframes'])
    undo()
    r.s.run("document.querySelectorAll('[data-mask-row] button[aria-pressed]')[1].click()")
    press('Add')
    r.check('Add or Subtract changes in every keyframe', wait(lambda: all(listed(k['transform'])[1].get('mode', 'add') == 'add' for k in held()['keyframes']), 5), held()['keyframes'])
    undo()

    # On a stabilized clip the shape has to stay on what it was drawn around: a magenta card a shaking hand films.
    shaky = r.work / 'shaky.mp4'
    card = r.work / 'card.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(FIXTURES / 'face-open.png'), '-vf',
                    'scale=1080:1920,drawbox=x=300:y=1200:w=360:h=300:color=0xff00ff:t=fill', str(card)], check=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-loop', '1', '-framerate', '30', '-i', str(card), '-t', '4', '-vf',
                    "crop=960:1706:x='60+34*sin(5*t)+14*sin(13*t)':y='107+40*sin(4*t+1)+16*cos(11*t)':exact=1", '-c:v', 'libx264', '-crf', '12',
                    '-pix_fmt', 'yuv420p', str(shaky)], check=True)
    r.import_media(shaky)
    r.add_clip(shaky.name)
    second = r.track()[1]
    edit({'type': 'updateClip', 'clipId': second['id'], 'stabilize': {'type': 'tripod'}})
    measuring = "return Object.values(window.__nuzky.store.getState().jobs).some((j) => j.kind === 'stabilize' && j.status === 'running')"
    wait(lambda: r.s.run(measuring), 10)
    wait(lambda: not r.s.run(measuring), 60)

    def card_in(picture):
        """Where the card is in a picture: its left, top, right and bottom in shares, and how much of it shows."""
        import numpy as np
        a = np.asarray(picture.convert('RGB'), dtype=int)
        ys, xs = np.nonzero((a[..., 0] > 170) & (a[..., 1] < 90) & (a[..., 2] > 170))
        return (xs.min() / a.shape[1], ys.min() / a.shape[0], xs.max() / a.shape[1], ys.max() / a.shape[0], len(xs) / a[..., 0].size) if len(xs) else (0, 0, 0, 0, 0)

    def look(name):
        r.shot(name)
        return card_in(preview_crop(r.work / f'{name}.png', preview_rect(r)))

    # Where the camera is far from where it stands on the tripod.
    drawn_at = second['startUs'] + 1_300_000
    r.seek(drawn_at)
    r.s.run('window.__nuzky.store.getState().select([])')
    clock.sleep(1)
    whole = look('stabilized')
    r.focus_clip(second['id'])
    open_section(r, 'Mask')
    tile('path')
    wait(lambda: 'Click around the part' in r.s.run(PEN), 5)
    clock.sleep(1)
    left, top, right, bottom, _ = look('stabilized-pen')
    for x, y in ((left, top), (right, top), (right, bottom), (left, bottom)):
        click(x, y)
    real_key('Return') if MACOS else r.key('Enter')
    r.check('the pen draws on a stabilized clip', wait(lambda: rows() == ['path'], 5), rows())
    r.s.run('window.__nuzky.store.getState().select([])')
    clock.sleep(1)
    shares = [look('stabilized-masked')[4] / whole[4]]
    r.wait_saved()
    for at in (drawn_at, second['startUs'] + 2_600_000):
        file = r.work / f'stabilized-{at}.png'
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), str(at / 1e6), str(file), '540'], env=r.env, check=True, capture_output=True)
        shares.append(card_in(Image.open(file))[4] / whole[4])
    r.check('a shape drawn on a stabilized clip keeps what it was drawn around, in the preview and the export', min(shares) > .95, [round(s, 3) for s in shares])
    edit({'type': 'deleteClips', 'clipIds': [second['id']]})
    r.focus_clip(clip)

    r.wait_saved()
    bridge = Bridge(r, r.saved_project())
    ring = [{'kind': 'star', 'width': .8, 'height': .45}, {'kind': 'mirror', 'height': .05, 'mode': 'subtract'}]
    run = bridge.call('begin_run', {'label': 'Star'})['run_id']
    bridge.call('apply_edits', {'run_id': run, 'request_id': 'star', 'edits': [{'type': 'setKeyframes', 'clipId': clip, 'keyframes': []},
                {'type': 'updateClip', 'clipId': clip, 'transform': {'x': 0, 'y': 0, 'scale': 1, 'rotation': 0, 'opacity': 1, 'masks': ring}}]})
    r.check('while an agent edits, the handles are gone', not r.s.run("return !!document.querySelector('[data-mask-handle]')"))
    bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.close()
    r.check('an agent sets several masks', wait(lambda: rows() == ['star', 'mirror'], 5), rows())
    show('agent')
    one = {'kind': 'circle', 'x': 0, 'y': 0, 'width': .5, 'height': .28, 'rotation': 0, 'feather': 0}
    edit({'type': 'updateClip', 'clipId': clip, 'transform': {'x': 0, 'y': 0, 'scale': 1, 'rotation': 0, 'opacity': 1, 'mask': one}})
    r.wait_saved()
    saved = json.loads(r.saved_project().read_text())
    r.check('one plain mask keeps the older mask field and the media keeps its added time',
            saved['version'] == 20 and any(a.get('addedMs', 0) > 0 for a in saved['assets'])
            and saved['tracks'][0]['clips'][0]['content']['transform']['mask']['kind'] == 'circle', saved['version'])
    r.check('no error toast', not r.errors(), r.errors())
