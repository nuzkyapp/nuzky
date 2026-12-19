"""Zoom on clicks in a screen recording made with Record screen on macOS, with stand-ins for `screencapture` and for the
pointer (fake_screencapture, NUZKY_FAKE_POINTER): a 12 s recording of a made-up app at 1920x1080 with clicks on its Save
button at 3 s and 3.9 s and on its Export button at 9 s. The recording keeps its pointer beside it; `+` places it and it
zooms in on the clicks at once as a step of its own, close clicks in one zoom, with the clicked button inside the frame
and the preview drawing what the export renderer draws; Undo takes only the zooms, and Zoom on clicks in Transform does
it again. An agent plans the zooms over MCP, keeps one, and reframes to 9:16, where the picture follows the pointer and
zooms on the clicks. Discard leaves no pointer behind."""
import json, subprocess, time
from pathlib import Path

from e2e.harness import MACOS, Bridge, flow, link_models, wait
from e2e.reframe import unlike_export

MENU = "document.querySelector('[role=menu][aria-label=\"Record screen\"]')"
INDICATOR = "document.querySelector('[data-screen-recording]')"
PROJECT = 'return window.__nuzky.store.getState().snap.project'
BUTTON = '[data-zoom-clicks]'
SAVE, EXPORT = (0.8, 0.25), (0.2, 0.7)
CLICKS = [(3_000_000, *SAVE), (3_900_000, SAVE[0] + 0.02, SAVE[1] + 0.05), (9_000_000, *EXPORT)]
MOVES = [(0, 0.5, 0.5), (2_500_000, *SAVE), (3_900_000, SAVE[0] + 0.02, SAVE[1] + 0.05), (6_000_000, SAVE[0] + 0.02, SAVE[1] + 0.05),
         (8_500_000, *EXPORT), (12_000_000, *EXPORT)]


def app_picture(path):
    """A made-up app: rows of small text, a Save button top right and an Export button bottom left."""
    from PIL import Image, ImageDraw, ImageFont
    image = Image.new('RGB', (1920, 1080), (24, 26, 31))
    draw = ImageDraw.Draw(image)
    font = ImageFont.load_default(size=18)
    for row in range(26):
        draw.text((60, 40 + row * 40), f'{row + 1:02d}  const value = compute(input[{row}]) // small text you cannot read on a phone', fill=(150, 160, 175), font=font)
    big = ImageFont.load_default(size=28)
    for (x, y), label, colour in ((SAVE, 'Save', (64, 120, 255)), (EXPORT, 'Export', (40, 170, 110))):
        cx, cy = x * 1920, y * 1080
        draw.rounded_rectangle((cx - 90, cy - 32, cx + 90, cy + 32), 14, fill=colour)
        draw.text((cx, cy), label, fill='white', font=big, anchor='mm')
    image.save(path)


def setup(r):
    link_models(r, names=('yunet-2026may.onnx',))
    picture, video = r.work / 'app.png', r.work / 'screen.mov'
    app_picture(picture)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-loop', '1', '-i', str(picture), '-t', '12', '-r', '30', '-c:v', 'libx264',
                    '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-an', str(video)], check=True)
    pointer = r.work / 'pointer.json'
    pointer.write_text(json.dumps({'version': 1, 'moves': MOVES, 'clicks': CLICKS}))
    r.env.update(NUZKY_SCREENCAPTURE=str(Path(__file__).with_name('fake_screencapture')),
                 NUZKY_FAKE_SCREENCAPTURE_LOG=str(r.work / 'screencapture.log'), NUZKY_FAKE_SCREENCAPTURE_VIDEO=str(video),
                 NUZKY_FAKE_SCREENCAPTURE_END=str(r.work / 'system-stop'), NUZKY_FAKE_POINTER=str(pointer))
    (r.work / 'screencapture.log').write_text('')


def record(r):
    r.s.run("document.querySelector('[data-record-screen]').click()")
    wait(lambda: r.s.run(f'return !!{MENU}'), 10)
    r.s.run(f"{MENU}.querySelectorAll('[role=menuitem]')[0].click()")
    return wait(lambda: r.s.run(f'return {INDICATOR}?.textContent ?? null'), 10)


def stop(r, label):
    r.s.run(f"[...{INDICATOR}.querySelectorAll('button')].find((b) => b.textContent === arguments[0]).click()", label)
    wait(lambda: not r.s.run(f'return !!{INDICATOR}'), 20)


def at(keys, base, u):
    """x, y and scale at clip time `u`, as the renderer reads smooth keyframes."""
    pick = lambda k: (k['transform']['x'], k['transform']['y'], k['transform']['scale'])
    if not keys:
        return base['x'], base['y'], base['scale']
    if u <= keys[0]['tUs']:
        return pick(keys[0])
    for a, b in zip(keys, keys[1:]):
        if u <= b['tUs']:
            p = (u - a['tUs']) / max(b['tUs'] - a['tUs'], 1)
            p = p * p * (3 - 2 * p) if a['ease'] == 'smooth' else p
            return tuple(x + (y - x) * p for x, y in zip(pick(a), pick(b)))
    return pick(keys[-1])


def lands(project, t, point):
    """Where `point` of the recording lands on the canvas at timeline time `t`, in fractions of the canvas."""
    clip = project['tracks'][0]['clips'][0]
    x, y, scale = at(clip['keyframes'], clip['content']['transform'], t - clip['startUs'])
    w, h = project['canvas']['width'], project['canvas']['height']
    fit = min(w / 1920, h / 1080)
    return (0.5 + x + (point[0] - 0.5) * 1920 * fit * scale / w, 0.5 + y + (point[1] - 0.5) * 1080 * fit * scale / h, scale)


def pointer_at(t):
    i = next((i for i, m in enumerate(MOVES) if m[0] > t), len(MOVES))
    if i == 0 or i == len(MOVES):
        m = MOVES[min(i, len(MOVES) - 1)]
        return m[1], m[2]
    a, b = MOVES[i - 1], MOVES[i]
    p = (t - a[0]) / (b[0] - a[0])
    return a[1] + (b[1] - a[1]) * p, a[2] + (b[2] - a[2]) * p


def toasts(r):
    return [t['text'] for t in r.state()['toasts']]


def zoom_clicks(r):
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080})")
    wait(lambda: r.s.run(PROJECT)['canvas']['width'] == 1920, 10)
    shown = record(r)
    r.check('Record screen records the whole screen', shown and shown.startswith('Recording screen'), shown)
    time.sleep(1)
    stop(r, 'Stop')
    asset = wait(lambda: (a := r.s.run(PROJECT)['assets']) and a[-1], 20)
    sidecar = Path(asset['path'] + '.pointer.json')
    r.check('the recording keeps its pointer and clicks beside it', sidecar.is_file()
            and len(json.loads(sidecar.read_text())['clicks']) == 3, asset and asset['path'])

    # `+` places it at the playhead; it zooms in on its clicks at once, as a step of its own.
    r.s.run('document.querySelector(`[aria-label="Add ${arguments[0]} at playhead"]`).click()', asset['name'])
    zoomed = wait(lambda: (p := r.s.run(PROJECT)) and p['tracks'][0]['clips'] and p['tracks'][0]['clips'][0]['keyframes'] and p, 20)
    r.check('placing it zooms in on its clicks, with Undo', zoomed and 'Zoomed in on 3 clicks' in toasts(r), toasts(r))
    if not zoomed:
        return
    scales = [round(lands(zoomed, int(s * 1e6), SAVE)[2], 3) for s in (1, 2.8, 3.5, 4.5, 7.5, 9, 11.8)]
    r.check('it is zoomed in at each click and out between them, the close clicks in one zoom', scales == [1, 1.8, 1.8, 1.8, 1, 1.8, 1], scales)
    save, export = lands(zoomed, 2_800_000, SAVE), lands(zoomed, 9_000_000, EXPORT)
    r.check('the clicked buttons are inside the frame when clicked', all(0.1 < v < 0.9 for v in (*save[:2], *export[:2])), [save, export])
    r.check('the zoomed picture never shows its edge', all(abs(k['transform']['x']) <= k['transform']['scale'] / 2 - 0.5 + 1e-3
                                                           for k in zoomed['tracks'][0]['clips'][0]['keyframes']))
    # Undo takes only the zooms; Zoom on clicks in Transform does it again.
    r.s.run("""[...document.querySelectorAll('[data-toast]')].find((t) => t.textContent.includes('Zoomed in on 3 clicks'))
        ?.querySelector('button')?.click()""")
    undone = wait(lambda: (p := r.s.run(PROJECT)) and p['tracks'][0]['clips'] and not p['tracks'][0]['clips'][0]['keyframes'] and p, 10)
    r.check('Undo takes the zooms and keeps the clip', undone, toasts(r))
    clip_id = r.s.run(PROJECT)['tracks'][0]['clips'][0]['id']
    r.focus_clip(clip_id)
    button = wait(lambda: r.s.run(f'const b = document.querySelector("{BUTTON}"); return b && [b.textContent.trim(), b.getAttribute("aria-disabled")]'), 10)
    r.check('Transform offers Zoom on clicks for the recording', button and button[0] == 'Zoom on clicks' and button[1] != 'true', button)
    time.sleep(0.5)
    r.shot('inspector')
    r.s.run(f'document.querySelector("{BUTTON}").click()')
    again = wait(lambda: r.s.run(PROJECT)['tracks'][0]['clips'][0]['keyframes'], 10)
    r.check('Zoom on clicks zooms it again', again and again == zoomed['tracks'][0]['clips'][0]['keyframes'], again)
    r.s.run(f'document.querySelector("{BUTTON}").click()')
    r.check('again on an unchanged clip it says so', wait(lambda: 'It already zooms in on its clicks' in toasts(r), 10), toasts(r))
    r.s.run('window.__nuzky.store.getState().select([])')
    for seconds in (1, 3):
        r.seek(seconds * 1_000_000)
        time.sleep(1.5)
        r.shot(f'zoom-{seconds}s')
    unlike = wait(lambda: (d := unlike_export(r, 'zoom-3s-export', 3)) < 0.05 and [d], 10)
    r.check('the preview draws the zoom as the export renderer does', unlike, unlike)

    # An agent plans the zooms, keeps the one on Export, then reframes to 9:16.
    bridge = Bridge(r, r.saved_project())
    try:
        planned = bridge.call('zoom_on_clicks', {'dry_run': True})
        r.check('an agent finds the recording\'s clip and reads its clicks and zooms', [c['clip_id'] for c in planned['clips']] == [clip_id]
                and len(planned['clips'][0]['clicks']) == 3 and [z['clicks'] for z in planned['clips'][0]['zooms']] == [2, 1], planned)
        run = bridge.call('begin_run', {'label': 'Zoom on Export only'})['run_id']
        one = bridge.call('zoom_on_clicks', {'run_id': run, 'clip_id': clip_id, 'at_us': [9_000_000], 'scale': 1.5})
        kept = wait(lambda: (p := r.s.run(PROJECT)) and p['tracks'][0]['clips'][0]['keyframes'] != again and p, 10)
        r.check('the agent keeps one zoom, less far, and the open app shows it', kept and len(one['clips'][0]['zooms']) == 1
                and [round(lands(kept, int(s * 1e6), EXPORT)[2], 3) for s in (3, 9)] == [1, 1.5], one)
        job = bridge.call('reframe', {'run_id': run, 'format': '9:16'})
        done = wait(lambda: (s := bridge.call('job', {'job_id': job['job_id'], 'action': 'get'}))['status'] != 'running' and s, 120, 0.5)
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    tall = wait(lambda: (p := r.s.run(PROJECT)) and p['canvas']['height'] == 1920 and p, 10)
    r.check('reframe makes it 9:16', done and done['status'] == 'done' and tall, done)
    if tall:
        placed = [(t, lands(tall, t, pointer_at(t))) for t in range(125_000, 12_000_000, 250_000)]
        off = [(t, round(x, 3)) for t, (x, y, _) in placed if not (0 < x < 1 and 0 < y < 1)]
        r.check('on 9:16 the pointer stays in the frame at every quarter second', not off, off or placed)
        scales = sorted({round(s, 2) for _, (_, _, s) in placed})
        r.check('and it zooms in further on the clicks', len(scales) > 1 and scales[-1] / scales[0] > 1.2, scales)
        for seconds in (1, 3, 9):
            r.seek(seconds * 1_000_000)
            time.sleep(1.5)
            r.shot(f'vertical-{seconds}s')

    # Discard leaves neither the recording nor its pointer.
    record(r)
    path = Path(json.loads((r.work / 'screencapture.log').read_text().splitlines()[-1])[-1])
    stop(r, 'Discard')
    r.check('Discard deletes the recording and its pointer', wait(lambda: not path.exists()
            and not Path(str(path) + '.pointer.json').exists(), 10), path)
    r.check('no error toast', not r.errors(), r.errors())


if MACOS:
    flow('zoom_clicks', 'A screen recording zooms in on its clicks as soon as it is placed, close clicks in one zoom, the '
         'preview as the export; Undo and Zoom on clicks in Transform; an agent plans and keeps one zoom over MCP and '
         'reframes to 9:16, where the picture follows the pointer', before=setup)(zoom_clicks)
