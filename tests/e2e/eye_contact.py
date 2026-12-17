"""Eye contact, experimental, on a phone talking head: the section says Experimental, the switch turns on by keyboard,
the eyes are measured in the background with the progress shown, the export moves only the eyes and matches the
frame the renderer draws, one undo turns it off, an agent turns it on over MCP and inspect_frames waits for the
measuring, two clips share the switch, and turning it off stops the work."""
import json, os, shutil, subprocess, time

import numpy as np

from e2e.harness import CLI, FIXTURES, MODELS, Bridge, changed_share, export, flow, open_more, press, unfold, wait, webdriver

SOURCE = FIXTURES / 'talking-head.mov'
JOB = "return window.__nuzky.store.getState().jobs[arguments[0]] ?? null"
CLIP = "return window.__nuzky.store.getState().snap.project.tracks[0].clips[0]"
ASSETS = "return window.__nuzky.store.getState().snap.project.assets"
SECTION = "aside[aria-label=Inspector]"
FACE_MODELS = ('yunet-2026may.onnx', 'face-landmarks-v2.onnx')


def link_face_models(r):
    models = r.work / 'data/nuzky/models'
    models.mkdir(parents=True, exist_ok=True)
    for name in FACE_MODELS:
        try:
            os.link(MODELS / name, models / name)
        except OSError:
            shutil.copy(MODELS / name, models / name)


TIMES = ('1.0', '2.0', '3.0', '4.0', '5.0', '6.0', '7.0')


def engine_frames(r, name):
    """The frames at TIMES the renderer draws for the saved project at 720 px wide, as RGB."""
    from PIL import Image
    out = []
    for t in TIMES:
        png = r.work / f'{name}-{t}.png'
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), t, str(png), '720'], env=r.env, check=True, capture_output=True)
        out.append(np.asarray(Image.open(png).convert('RGB'), np.int16))
    return out


def look(r, name):
    """The Eye contact section in view, at the smallest window, 1024 x 640, and at 1440 x 900."""
    show = ("[...document.querySelectorAll('aside[aria-label=Inspector] h3')].find((h) => h.textContent === 'Eye contact')"
            ".closest('section').scrollIntoView({block: 'center'})")
    for width, height, suffix in ((1024, 640, '-1024'), (1440, 900, '')):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        r.s.run(show)
        time.sleep(1)
        r.shot(name + suffix)


def finished(r, job_id, timeout=180):
    return wait(lambda: (j := r.s.run(JOB, job_id)) and j['status'] != 'running' and j, timeout, 0.1)


def set_eye_contact(r, clip_id, on):
    return r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], eyeContact: arguments[1]})",
                    clip_id, on)


@flow('eye_contact', 'Eye contact, experimental: the eyes measured in the background, an export that moves only the '
      'eyes and matches the renderer, undo, and turning it off stopping the work', before=link_face_models)
def eye_contact(r):
    if not SOURCE.exists():
        raise RuntimeError('tmp-test/talking-head.mov is missing: run scripts/fixtures.sh')
    r.import_media(SOURCE)
    r.add_clip('talking-head.mov')
    clip = r.track()[0]
    path = next(a['path'] for a in r.s.run(ASSETS) if a['id'] == clip['assetId'])

    r.focus_clip(clip['id'])
    open_more(r)
    folded = (f"return [...document.querySelectorAll('{SECTION} section button[aria-expanded=false]')]"
              ".find((b) => b.querySelector('h3')?.textContent === 'Eye contact')?.innerText.replace(/\\s+/g, ' ').trim() ?? null")
    r.check('Eye contact is folded in the Video tab and says Experimental and Off', wait(lambda: r.s.run(folded) == 'Eye contact Experimental Off', 10),
            r.s.run(folded))
    if not unfold(r, 'Eye contact'):
        raise RuntimeError('the inspector shows no Eye contact section for the video')
    switch = f"document.querySelector('{SECTION} button[role=switch][aria-label=\"Eye contact\"]')"
    r.s.run(f'{switch}.focus()')
    # Enter, as Space plays the video.
    press('Return')
    on = lambda: r.s.run(CLIP)['content'].get('eyeContact')
    r.check('Enter on the switch turns eye contact on', wait(lambda: on() is True, 5), on())
    job = finished(r, f'eyes:{path}')
    r.check('the eyes are measured in the background', job and job['status'] == 'done', job)
    saved = lambda: json.loads(r.saved_project().read_text())['tracks'][0]['clips'][0]['content'].get('eyeContact')
    r.check('the project file on disk has eye contact', wait(lambda: saved() is True, 10), saved())
    hint = f"return [...document.querySelectorAll('{SECTION} p')].some((p) => p.textContent.startsWith('Read from a narrow column'))"
    r.check('once on, one line says how to film for it', wait(lambda: r.s.run(hint), 5))
    look(r, 'inspector-on')

    # A running job's row. An 8 s clip is measured before a screenshot lands, so its event is replayed into the store.
    row = (f"return [...document.querySelectorAll('{SECTION} [role=status]')].map((e) => e.textContent)"
           ".find((t) => t.startsWith('Measuring')) ?? null")
    replay = ("const st = window.__nuzky.store, id = arguments[0], job = st.getState().jobs[id];"
              "st.setState({jobs: {...st.getState().jobs, [id]: {...job, status: arguments[1], progress: arguments[2]}}});")
    r.s.run(replay, f'eyes:{path}', 'running', 0.42)
    r.check('a running job shows its progress under the switch', wait(lambda: r.s.run(row) == 'Measuring the eyes · 42%', 5), r.s.run(row))
    look(r, 'inspector-measuring')
    r.s.run(replay, f'eyes:{path}', 'done', 1)

    target = export(r, 'eyes.mp4')
    corrected = engine_frames(r, 'on')
    engine = r.work / 'engine-eyes.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), '4.0', str(engine), '720'], env=r.env, check=True, capture_output=True)
    exported = r.work / 'export-eyes.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(target), '-vf', 'select=eq(n\\,120)', '-frames:v', '1', '-update', '1',
                    str(exported)], check=True)
    r.shots += [engine.name, exported.name]
    changed = changed_share(engine, exported)
    r.check('the exported frame matches the frame the renderer draws for the preview', changed < 0.005, f'{changed:.3%} of pixels differ')

    r.key('z', ctrlKey=True)
    r.check('Ctrl+Z turns eye contact off in one step', wait(lambda: not on(), 5), on())
    r.check('the project file on disk has it off again', wait(lambda: not saved(), 10), saved())
    # The renderer's own frames, not two encodes, whose compression differs all over the picture.
    moved = [(np.abs(a - b).max(-1) > 0) for a, b in zip(engine_frames(r, 'off'), corrected)]
    spans = [(int(np.ptp(np.nonzero(m)[0])), int(np.ptp(np.nonzero(m)[1]))) for m in moved if m.any()]
    # Both eyes of the 720 px wide frame lie in a band under 45 rows high and 40 % of its width.
    r.check('the renderer moves the eyes in some frames and nothing outside a band across them',
            spans and max(h for h, _ in spans) < 45 and max(w for _, w in spans) < 288,
            {'frames moved': f'{len(spans)} of {len(TIMES)}', 'largest span (rows, columns)': max(spans) if spans else None})
    r.check('no error toast', not r.errors(), r.errors())
    added = over_mcp(r)
    both(r, [clip['id'], added])
    stops_when_turned_off(r)


def over_mcp(r):
    """An agent turns eye contact on for a copy of the video: inspect_frames waits for the eyes to be measured as a
    job, then shows the frame."""
    copy = r.work / 'talking-head-copy.mov'
    shutil.copy(SOURCE, copy)
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Eye contact'})['run_id']
        (video,) = bridge.call('import_media', {'run_id': run, 'paths': [str(copy)], 'request_id': 'media'})['asset_ids']
        last = r.track()[-1]
        start = last['startUs'] + last['durationUs']
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'add', 'edits': [
            {'type': 'addClip', 'assetId': video, 'startUs': None, 'trackId': None}]})
        added = wait(lambda: next((c for c in r.track() if c['assetId'] == video), None), 10)
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'eyes', 'edits': [
            {'type': 'updateClip', 'clipId': added['id'], 'eyeContact': True}]})
        at = start + 4_000_000
        first = bridge.rpc('tools/call', {'name': 'inspect_frames', 'arguments': {'times_us': [at]}})
        text = first['result']['content'][0]['text'] if first['result'].get('isError') else ''
        job = text.split('as job ')[1].split(';')[0] if 'MATTE_NOT_READY' in text else None
        r.check('inspect_frames names the job measuring the eyes', job, first['result'])
        if job:
            done = wait(lambda: (s := bridge.call('job', {'job_id': job, 'action': 'get'}))['status'] != 'running' and s, 120, 0.3)
            r.check('the job measures the eyes', done and done['status'] == 'done', done)
        sheet = bridge.rpc('tools/call', {'name': 'inspect_frames', 'arguments': {'times_us': [at]}})['result']
        r.check('inspect_frames then shows the frame', not sheet.get('isError') and sheet['content'][1]['type'] == 'image', sheet['content'][0])
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
        return added['id']
    finally:
        bridge.close()


def both(r, ids):
    """Two video clips, one with eye contact and one without: the switch is off until both have it, and flipping it
    gives it to both in one step."""
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', ids)
    switch = f"return document.querySelector('{SECTION} button[role=switch][aria-label=\"Eye contact\"]')?.getAttribute('aria-checked') ?? null"
    r.check('with two clips selected, one of them without, the switch is off', wait(lambda: r.s.run(switch) == 'false', 5), r.s.run(switch))
    r.s.run(f"document.querySelector('{SECTION} button[role=switch][aria-label=\"Eye contact\"]').click()")
    flags = lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks[0].clips"
                            ".filter((c) => arguments[0].includes(c.id)).map((c) => c.content.eyeContact ?? false)", ids)
    r.check('flipping it gives eye contact to both', wait(lambda: flags() == [True, True], 5), flags())
    r.key('z', ctrlKey=True)
    r.check('one undo takes it back from the clip that did not have it', wait(lambda: sorted(flags()) == [False, True], 5), flags())


def stops_when_turned_off(r):
    """Turning eye contact off while a long video is measured stops the work within seconds and leaves no unfinished
    file."""
    long = r.work / 'long.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=540x960:r=30:d=240', '-c:v', 'libx264',
                    '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', str(long)], check=True)
    r.import_media(long)
    asset = next(a for a in r.s.run(ASSETS) if a['name'] == 'long.mp4')
    added = r.s.call("window.__nuzky.store.getState().edit({type: 'addClip', assetId: arguments[0], startUs: 0, trackId: null})", asset['id'])
    clip_of = ("return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)"
               ".find((c) => c.content.assetId === arguments[0])?.id ?? null")
    clip = wait(lambda: r.s.run(clip_of, asset['id']), 10)
    if not (added['ok'] and clip):
        raise RuntimeError(f'the long video was not placed: {added}')
    set_eye_contact(r, clip, True)
    running = wait(lambda: (j := r.s.run(JOB, f"eyes:{asset['path']}")) and j['status'] == 'running', 10, 0.05)
    time.sleep(1)
    set_eye_contact(r, clip, False)
    started = time.time()
    job = finished(r, f"eyes:{asset['path']}", 10)
    seconds = time.time() - started
    r.check('turning it off stops measuring a 4-minute video within 2 s',
            running and job and job['status'] == 'cancelled' and seconds < 2, f"{job and job['status']} after {seconds:.2f} s")
    left = [p.name for p in (r.work / 'cache/nuzky/eyes').glob('.*.part')]
    r.check('a stopped job leaves no unfinished file', not left, left)
