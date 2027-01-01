"""Enhance on a small video of an interview, cut to a part. The section says how long it takes; the first time the app asks
before downloading the model, and Not now changes nothing. One picture is compared before and after. Then the copy is made
in the background with Stop while the timeline is edited, only of the part that shows; the preview and the export show it,
the original stays and comes back at once. An agent compares and enhances over MCP."""
import json, subprocess, time

from e2e.harness import CLI, FIXTURES, MODELS, Bridge, flow, press, preview_crop, preview_rect, open_section, wait
from e2e.speech_model import Models

MODEL = {'/Phips/2xNomosUni_compact_multijpg/resolve/4774921957bcbd222e7e4861728b02ebb3502c31/2xNomosUni_compact_multijpg.safetensors':
         '2x-nomosuni-compact-multijpg.safetensors',
         '/Phips/2xNomosUni_compact_otf_medium/resolve/3241c877a6e09036f9e466c840822bb066f11c44/2xNomosUni_compact_otf_medium.safetensors':
         '2x-nomosuni-compact-otf-medium.safetensors'}
YUNET = ('/media.githubusercontent.com/media/opencv/opencv_zoo/26cc381e4d2594bb9f47a26eb8fd96c94a13660d/models/'
         'face_detection_yunet/face_detection_yunet_2026may.onnx')
QUESTION = 'dialog[aria-labelledby="enhance-clip-model-title"]'
COMPARE = 'dialog[data-enhance-dialog]'
SECTION = """const s = [...document.querySelectorAll('aside[aria-label=Inspector] section')].find((s) => s.querySelector('[role=switch][aria-label=Enhance]'));"""
SWITCH = SECTION + " return s?.querySelector('[role=switch]')?.getAttribute('aria-checked')"
OPEN = "const d = document.querySelector(arguments[0]); return d?.open ? d.innerText : ''"
JOB = "return Object.values(window.__nuzky.store.getState().jobs).find((j) => j.kind === 'enhance' && j.status === 'running') ?? null"


def setup(r):
    (r.work / 'data/nuzky/models').mkdir(parents=True, exist_ok=True)
    r.models = Models({**{path: MODELS / name for path, name in MODEL.items()}, YUNET: MODELS / 'yunet-2026may.onnx'})
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


def sharpness(picture):
    """How steep the strongest edges are: the brightness between neighbouring pixels only 2 % of them exceed."""
    import numpy as np
    from PIL import Image
    image = np.asarray((Image.open(picture) if not hasattr(picture, 'convert') else picture).convert('L'), dtype=float)
    inside = image[10:-10, 10:-10]
    return float(np.percentile(np.abs(np.diff(inside, axis=1)), 98))


@flow('enhance', 'Enhance a small video: the app says how long it takes, asks before the download and compares one frame; the copy '
      'is made of the part that shows, with Stop, while editing goes on, shows in the preview and the export, and the original '
      'comes back at once; an agent does the same over MCP', before=setup)
def enhance(r):
    small = r.work / 'small.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(FIXTURES / 'wide-head.mp4'), '-vf', 'scale=640:360:flags=area', '-c:v', 'libx264',
                    '-crf', '24', '-pix_fmt', 'yuv420p', str(small)], check=True)
    original = small.read_bytes()
    r.import_media(small)
    r.add_clip(small.name)
    clip = r.track()[0]['id']
    cut = r.s.call("window.__nuzky.store.getState().edit({type: 'trimClip', clipId: arguments[0], startUs: 0, durationUs: 3000000, sourceInUs: 0})", clip)
    r.check('the clip shows 3 s of the 10 s video', cut['ok'] and r.track()[0]['durationUs'] == 3_000_000, cut)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, fps: 30, background: null, backgroundBlur: null})")
    r.focus_clip(clip)
    r.seek(1_500_000)
    r.check('Enhance is a section of the Fix page', open_section(r, 'Enhance'))
    section = lambda: r.s.run(SECTION + " return s?.innerText ?? ''")
    toggle = lambda: r.s.run(SECTION + " s.querySelector('[role=switch]').click()")
    press_button = lambda name: r.s.run(SECTION + " [...s.querySelectorAll('button')].find((b) => b.textContent.trim() === arguments[0]).click()", name)
    said = wait(lambda: (t := section()) and 'takes about' in t and t, 10)
    r.check('it says the new size and how long it takes', said and '640 × 360 to 1280 × 720' in said, section())
    r.shot('enhance-off')

    toggle()
    asked = wait(lambda: r.s.run(OPEN, QUESTION), 10)
    r.check('the first time it asks before downloading and says the size', asked and '4 MB' in asked, asked)
    r.shot('enhance-question')
    press('Escape')
    r.check('Not now changes nothing', wait(lambda: not r.s.run(OPEN, QUESTION), 5) and r.s.run(SWITCH) == 'false' and not r.models.requests, r.models.requests)

    press_button('Compare one frame')
    wait(lambda: 'Download' in r.s.run(OPEN, COMPARE), 10)
    r.shot('enhance-compare-model')
    r.s.run("[...document.querySelector(arguments[0]).querySelectorAll('button')].find((b) => b.textContent.trim() === 'Download').click()", COMPARE)
    compared = wait(lambda: (t := r.s.run(OPEN, COMPARE)) and 'sharper' in t and 'takes about' in t and t, 60)
    r.check('one frame is compared before and after', compared, r.s.run(OPEN, COMPARE))
    r.shot('enhance-compare')
    r.s.run("document.querySelector('[data-wipe] [role=slider]').focus()")
    r.key('ArrowLeft')
    r.check('the arrow keys move the line', r.s.run("return document.querySelector('[data-wipe] [role=slider]').ariaValueNow") == '45')
    r.s.run("[...document.querySelectorAll(`${arguments[0]} [role=radio], ${arguments[0]} button`)].find((b) => b.textContent.trim() === 'Fit').click()", COMPARE)
    r.shot('enhance-compare-fit')
    press('Escape')
    r.check('Escape closes it and the clip is as it was', wait(lambda: not r.s.run(OPEN, COMPARE), 5) and r.s.run(SWITCH) == 'false')
    r.shot('enhance-before')
    rect = preview_rect(r)
    before = sharpness(preview_crop(r.work / 'enhance-before.png', rect))

    toggle()
    running = wait(lambda: (j := r.s.run(JOB)) and j['progress'] > 0.1 and j, 60)
    wait(lambda: 'left' in section(), 10)
    r.check('it runs with its progress, the time left and Stop', running and 'Stop' in section() and 'left' in section(), section())
    r.shot('enhance-running')
    r.s.call("window.__nuzky.store.getState().edit({type: 'splitClip', clipId: arguments[0], atUs: 1000000})", clip)
    r.check('cutting goes on meanwhile', len(r.track()) == 2 and r.s.run(JOB), len(r.track()))
    r.s.call('window.__nuzky.store.getState().undo()')
    r.focus_clip(clip)
    wait(lambda: 'Stop' in section(), 5)
    press_button('Stop')
    r.check('Stop ends it within seconds and shows the original', wait(lambda: not r.s.run(JOB), 5) and r.s.run(SWITCH) == 'false', section())

    toggle()
    done = wait(lambda: (t := section()) and 'sharper' in t and t, 360)
    r.check('turned on again it finishes and says what came of it', done and '1280 × 720' in done, section())
    copies = sorted(p.name for p in (r.work / 'cache/nuzky/enhanced').glob('*.mp4'))
    r.check('only the part on the timeline is copied', len(copies) == 2, copies)
    r.shot('enhance-on')
    after = sharpness(preview_crop(r.work / 'enhance-on.png', rect))
    r.check('the preview is sharper', after > before * 1.03, [round(before, 2), round(after, 2)])
    r.wait_saved()
    frame = lambda name, project: subprocess.run([str(CLI), 'frame', str(project), '1.5', str(r.work / name), '1920'], env=r.env, check=True, capture_output=True)
    frame('frame-on.png', r.saved_project())
    plain = json.loads(r.saved_project().read_text())
    plain['tracks'][0]['clips'][0]['content'].pop('enhance')
    (r.work / 'plain.json').write_text(json.dumps(plain))
    frame('frame-off.png', r.work / 'plain.json')
    on, off = sharpness(r.work / 'frame-on.png'), sharpness(r.work / 'frame-off.png')
    r.check('so is the exported frame', on > off * 1.15, [round(off, 2), round(on, 2)])

    toggle()
    r.check('off shows the original at once, and the file is as it was', wait(lambda: r.s.run(SWITCH) == 'false', 5) and small.read_bytes() == original)

    bridge = Bridge(r, r.saved_project())
    job = lambda started: wait(lambda: (j := bridge.call('job', {'job_id': started['job_id'], 'action': 'wait'}))['status'] != 'running' and j, 60)
    look = job(bridge.call('enhance_clip', {'clip_id': clip, 'compare_at_us': 1_500_000}))
    r.check('an agent compares one frame without changing anything', look['status'] == 'done' and look['result']['helps'] and r.s.run(SWITCH) == 'false', look)
    run = bridge.call('begin_run', {'label': 'Make it sharper'})['run_id']
    made = job(bridge.call('enhance_clip', {'run_id': run, 'clip_id': clip}))
    bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    bridge.close()
    r.check('and enhances the clip as its run', made['status'] == 'done' and made['result']['height'] == 720 and wait(lambda: r.s.run(SWITCH) == 'true', 5), made)

    # Two pieces of one take: a part with the last one goes out while the first is still being enhanced for later.
    take = r.work / 'take.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-stream_loop', '2', '-i', str(small), '-t', '24', '-c', 'copy', str(take)], check=True)
    r.import_media(take)
    r.add_clip(take.name)
    piece = r.track()[-1]
    edit = lambda cmd: r.s.call('window.__nuzky.store.getState().edit(arguments[0])', cmd)
    edit({'type': 'splitClip', 'clipId': piece['id'], 'atUs': piece['startUs'] + 21_000_000})
    pieces = r.track()[-2:]
    earlier = set((r.work / 'cache/nuzky/enhanced').glob('*.mp4'))
    made = lambda: sorted(int(p.name.split('.')[1]) for p in set((r.work / 'cache/nuzky/enhanced').glob('*.mp4')) - earlier)
    for p in pieces:
        edit({'type': 'updateClip', 'clipId': p['id'], 'enhance': True})
    wait(lambda: r.s.run(JOB), 30)
    out = r.work / 'part.mp4'
    last = pieces[1]
    options = {'resolution': 720, 'fps': 30, 'quality': 'small', 'range': {'startUs': last['startUs'], 'endUs': last['startUs'] + last['durationUs']}}
    began = time.time()
    started = r.s.call('window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], true)', str(out), options, r.state()['epoch'])
    job_of = "return window.__nuzky.store.getState().jobs[arguments[0]] ?? null"
    finished = wait(lambda: (j := r.s.run(job_of, started['value'])) and j['status'] != 'running' and j, 240)
    parts = made()
    r.check('an export of a part waits only for the clip in it, not for the rest of the take',
            finished and finished['status'] == 'done' and {10, 11} <= set(parts) and 9 not in parts, [started, finished, parts, round(time.time() - began)])
    r.check('and enhancing the rest goes on after it', wait(lambda: r.s.run(JOB) and len(made()) > len(parts), 240), [r.s.run(JOB), made()])
    r.check('no error toast', not r.errors(), r.errors())
