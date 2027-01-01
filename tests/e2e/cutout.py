"""Cutting an object out of a phone's sideways video with the brush: the model asks for its download with its size, the
brush opens by itself, a stroke selects and another takes away, by pointer and by keyboard. Done cuts the object out as one
undo step and follows it in the background with Stop and Continue while the timeline is edited. Where something hides it the
section says so and leads there. It is kept or taken out in the preview and the exported frame alike, a correction in another
frame makes only the frames nearer to it again, and an agent marks it over MCP."""
import json, subprocess

from e2e.harness import CLI, FIXTURES, MODELS, Bridge, flow, preview_crop, preview_rect, open_section, wait
from e2e.speech_model import Models

BASE = '/clickup/edgetam-video-onnx/resolve/f469adda8846e60f50e030c6860667d38464bbc8/'
MODEL = {'vision_encoder.onnx': 'edgetam-vision-encoder.onnx', 'mask_decoder_tokens.onnx': 'edgetam-mask-decoder.onnx',
         'memory_attention.onnx': 'edgetam-memory-attention.onnx', 'memory_encoder.onnx': 'edgetam-memory-encoder.onnx'}
SECTION = "const s = document.querySelector('[data-object-section]');"
CHIP = "return document.querySelector('[data-object-done]')?.parentElement?.innerText ?? ''"
BUSY = "return !!document.querySelector('[data-object-done]')?.parentElement?.querySelector('.animate-spin')"
JOB = "return Object.values(window.__nuzky.store.getState().jobs).find((j) => j.kind === 'object' && j.status === 'running') ?? null"
GREEN = (0, 200, 80)


def setup(r):
    (r.work / 'data/nuzky/models').mkdir(parents=True, exist_ok=True)
    r.models = Models({BASE + path: MODELS / name for path, name in MODEL.items()})
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


def green_share(picture, box):
    """How much of `box` (left, top, right and bottom in shares of the picture) shows the colour behind the object."""
    import numpy as np
    from PIL import Image
    image = np.asarray((Image.open(picture) if not hasattr(picture, 'convert') else picture).convert('RGB'), dtype=int)
    h, w, _ = image.shape
    part = image[int(box[1] * h):int(box[3] * h), int(box[0] * w):int(box[2] * w)]
    return float((np.abs(part - np.array(GREEN)).max(axis=2) < 45).mean())


FACE, CORNER = (.42, .3, .62, .45), (.05, .04, .15, .1)


@flow('cutout', 'Cut an object out of a clip: the brush selects it in one frame, it is followed through the clip with Stop while '
      'editing goes on, kept or taken out in the preview and the export alike, corrected in another frame, and an agent does '
      'the same over MCP', before=setup)
def cutout(r):
    # The person is the object, and a board hides them whole for a second.
    video = r.work / 'phone.mov'
    sideways = r.work / 'sideways.mov'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-t', '5', '-i', str(FIXTURES / 'talking-head.mov'), '-an', '-vf',
                    "drawbox=0:0:iw:ih:color=0x305070:t=fill:enable='between(t,3,4)',transpose=2", '-c:v', 'libx265', '-preset', 'veryfast',
                    '-x265-params', 'log-level=error:crf=18', '-tag:v', 'hvc1', '-pix_fmt', 'yuv420p', str(sideways)], check=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-display_rotation:v:0', '-90', '-i', str(sideways), '-c', 'copy', str(video)], check=True)
    original = video.read_bytes()
    r.import_media(video)
    r.add_clip(video.name)
    clip = r.track()[0]['id']
    content = lambda index=0: r.s.run('return window.__nuzky.store.getState().snap.project.tracks[0].clips[arguments[0]].content', index)
    edit = lambda cmd: r.s.call('window.__nuzky.store.getState().edit(arguments[0])', cmd)
    section = lambda: r.s.run(SECTION + " return s?.innerText ?? ''")
    press_button = lambda name: r.s.run(SECTION + " [...s.querySelectorAll('button')].find((b) => b.textContent.trim() === arguments[0]).click()", name)
    chip = lambda: r.s.run(CHIP)
    chip_button = lambda name: r.s.run("[...document.querySelector('[data-object-done]').parentElement.querySelectorAll('button')].find((b) => b.textContent.trim() === arguments[0]).click()", name)
    r.focus_clip(clip)
    r.seek(1_000_000)

    r.check('Cut out object is a section of the Cutout page', open_section(r, 'Cut out object'))
    r.check('it says how large its model is before the download', wait(lambda: '70 MB' in section(), 10), section())
    show = lambda name: (r.s.run(SECTION + " s.scrollIntoView({block: 'center'})"), r.shot(name))
    show('model')
    press_button('Download')
    r.check('the brush opens by itself once the model is there', wait(lambda: 'Paint over the object' in chip(), 60), chip())
    r.shot('brush')

    def stroke(points):
        rect = preview_rect(r)
        at = [[rect['left'] + x * rect['width'], rect['top'] + y * rect['height']] for x, y in points]
        r.s.run("""const brush = document.querySelector('[data-testid=object-brush]');
            const send = (type, [clientX, clientY], to) => to.dispatchEvent(new PointerEvent(type, {clientX, clientY, button: 0, bubbles: true, cancelable: true}));
            const points = arguments[0];
            send('pointerdown', points[0], brush);
            points.slice(1).forEach((p) => send('pointermove', p, window));
            send('pointerup', points.at(-1), window);""", at)
        wait(lambda: not r.s.run(BUSY), 20, .05)

    selected = lambda: r.s.run("""const c = document.querySelector('[data-testid=object-brush] canvas');
        if (!c) return 0;
        const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
        let clear = 0; for (let i = 3; i < d.length; i += 4) if (d[i] < 40) clear++;
        return clear / (d.length / 4)""")
    stroke([(.5, .35), (.51, .45), (.5, .6), (.45, .75)])
    whole = selected()
    r.check('a stroke selects the object', .15 < whole < .8, whole)
    r.shot('selected')
    r.key('ArrowUp')
    r.key('x')
    r.key('Enter')
    wait(lambda: not r.s.run(BUSY), 20, .05)
    r.check('X and Enter take a part away by keyboard', selected() < whole, [whole, selected()])
    chip_button('Undo')
    wait(lambda: not r.s.run(BUSY), 20, .05)
    r.check('Undo brings it back', abs(selected() - whole) < .01, [whole, selected()])
    r.seek(2_000_000)
    wait(lambda: not r.s.run(BUSY) and 'Paint over' in chip(), 20)
    r.seek(1_000_000)
    r.check('back from another frame the strokes are still there', wait(lambda: not r.s.run(BUSY) and abs(selected() - whole) < .01, 20), selected())
    stroke([(.5, .8), (.48, .9)])
    chip_button('Undo')
    wait(lambda: not r.s.run(BUSY), 20, .05)
    done_off = "return document.querySelector('[data-object-done]').getAttribute('aria-disabled')"
    r.check('and Undo there takes back only the new one', abs(selected() - whole) < .01 and r.s.run(done_off) != 'true', chip())
    r.check('nothing in the project changed yet', 'cutout' not in content())
    chip_button('Done')
    r.check('Done cuts it out', wait(lambda: content().get('cutout', {}).get('type') == 'object', 10), content())

    running = wait(lambda: 'Stop' in section() and (j := r.s.run(JOB)) and j['progress'] > .05 and j, 40)
    r.check('it is followed with its progress and Stop', running, section())
    first = content()['cutout']
    sooner = {'atUs': first['marks'][0]['atUs'] + 1_000_000, 'add': first['marks'][0]['add']}
    edit({'type': 'updateClip', 'clipId': clip, 'cutout': {'type': 'object', 'marks': [*first['marks'], sooner]}})
    stale = "return Object.values(window.__nuzky.store.getState().jobs).find((j) => j.kind === 'object')"
    r.check('marked again meanwhile, it is not followed on from the old mark alone', wait(lambda: r.s.run(stale)['status'] == 'cancelled' or r.s.run(stale)['progress'] < running['progress'], 5, .05), r.s.run(stale))
    r.s.call('window.__nuzky.store.getState().undo()')
    wait(lambda: r.s.run(JOB), 20)
    edit({'type': 'splitClip', 'clipId': clip, 'atUs': 2_000_000})
    r.check('cutting goes on meanwhile and both parts keep the object', len(r.track()) == 2 and content(1).get('cutout'), len(r.track()))
    r.s.call('window.__nuzky.store.getState().undo()')
    r.focus_clip(clip)
    if wait(lambda: 'Stop' in section(), 5):
        press_button('Stop')
    r.check('Stop ends it and says that the rest shows as recorded', wait(lambda: 'Stopped' in section() and not r.s.run(JOB), 10), section())
    show('stopped')
    press_button('Continue')
    done = wait(lambda: not r.s.run(JOB) and 'Not seen at' in section() and section(), 120)
    r.check('Continue finishes it and names where the object is hidden', done and '00:03' in done, section())
    show('not-seen')

    edit({'type': 'updateClip', 'clipId': clip, 'background': {'type': 'color', 'color': '#%02x%02x%02x' % GREEN}})
    rect = preview_rect(r)

    def shares(name, at_us):
        r.seek(at_us)
        r.wait_saved()
        frame = r.work / f'{name}-frame.png'
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), str(at_us / 1e6), str(frame), '540'], env=r.env, check=True, capture_output=True)
        exported = [round(green_share(frame, box), 2) for box in (FACE, CORNER)]
        close = lambda: all(abs(a - b) < .08 for a, b in zip(preview(name), exported)) and preview(name)
        return wait(close, 8), exported

    def preview(name):
        r.shot(name)
        shown = preview_crop(r.work / f'{name}.png', rect)
        return [round(green_share(shown, box), 2) for box in (FACE, CORNER)]

    for at in (200_000, 2_600_000, 4_700_000):
        shown, exported = shares(f'kept-{at // 1000}', at)
        r.check(f'at {at / 1e6} s the object stays and the rest goes, in the export as in the preview', shown and exported[0] < .05 and exported[1] > .95, [shown, exported])
    press_button('Keep background')
    shown, exported = shares('removed', 4_700_000)
    r.check('taken out instead, the rest stays', shown and exported[0] > .9 and exported[1] < .05, [shown, exported])
    r.s.call('window.__nuzky.store.getState().undo()')

    made = {p.name: p.stat().st_mtime_ns for p in (r.work / 'cache/nuzky/object').glob('*.bin') if 'memory' not in p.name}
    r.seek(4_600_000)
    press_button('Correct in this frame')
    r.check('the brush shows what following gave the other frame', wait(lambda: selected() > .15 and not r.s.run(BUSY), 20), chip())
    stroke([(.5, .8), (.48, .9)])
    r.shot('corrected')
    chip_button('Done')
    r.check('the correction is a second mark', wait(lambda: len(content()['cutout']['marks']) == 2, 10), content()['cutout'])
    wait(lambda: r.s.run(JOB), 10)
    wait(lambda: not r.s.run(JOB), 90)
    r.check('and what followed the first mark was not made again', all((r.work / 'cache/nuzky/object' / name).stat().st_mtime_ns == at for name, at in made.items()))
    r.s.call('window.__nuzky.store.getState().undo()')
    r.check('it undoes as one step, with nothing to follow again', wait(lambda: len(content()['cutout']['marks']) == 1, 5) and not wait(lambda: r.s.run(JOB), 2))
    press_button('Clear')
    r.check('Clear shows the clip as recorded, and the file is as it was', wait(lambda: content().get('cutout', {'type': 'none'})['type'] == 'none', 5) and video.read_bytes() == original)

    r.wait_saved()
    bridge = Bridge(r, r.saved_project())
    job = lambda started: wait(lambda: (j := bridge.call('job', {'job_id': started['job_id'], 'action': 'wait'}))['status'] != 'running' and j, 120)
    points = {'clip_id': clip, 'at_us': 1_000_000, 'object': [[.5, .35], [.5, .6], [.45, .75]]}
    look = job(bridge.call('mark_object', {**points, 'dry_run': True}))
    r.check('an agent sees what its points select without changing anything', look['status'] == 'done' and .15 < look['result']['share'] < .8 and content().get('cutout', {'type': 'none'})['type'] == 'none', look)
    run = bridge.call('begin_run', {'label': 'Cut the person out'})['run_id']
    marked = job(bridge.call('mark_object', {**points, 'run_id': run, 'mode': 'remove'}))
    bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.close()
    r.check('and cuts it out as its run, told where it is hidden', marked['status'] == 'done' and marked['result']['not_seen_us'] and wait(lambda: content().get('cutout', {}).get('remove'), 5), marked)
    r.check('no error toast', not r.errors(), r.errors())
    (r.work / 'marked.json').write_text(json.dumps(marked['result']))
