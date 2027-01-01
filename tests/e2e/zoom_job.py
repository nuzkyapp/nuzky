import json, subprocess, time

from e2e.harness import AI_EDITING, FIXTURES, WINDOW, Bridge, flow, link_models, press, wait
from e2e.reel import truth
from e2e.screens_tools import ROWS, SIZES, resize

MODEL = 'large-v3-turbo-q5_0'
# The yellow square: 400 px wide in the 1080 px frame, centred.
SQUARE = 'drawbox=x=340:y=760:w=400:h=400:color=0xffd400@1:t=fill'
GRID = 'drawgrid=w=135:h=160:t=6:color=white@0.8'
PROJECT = 'return window.__nuzky.store.getState().snap.project'
# Said with emphasis: twice as loud as the rest of the take.
LOUDER = ('Kamera musí stát pevně na stativu.', 'Celé to zabere deset minut.')


def takes(r):
    return [r.work / f'zoom-take-{n}.mp4' for n in (1, 2, 3)]


def zooms_setup(r):
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))
    louder = [(take, start, end) for take, _, text, start, end in truth() if text in LOUDER]
    assert len(louder) == len(LOUDER), louder
    for n, out in enumerate(takes(r), 1):
        boost = [f"volume=2:enable='between(t,{start - 0.05:.3f},{end + 0.05:.3f})'" for take, start, end in louder if take == n]
        sound = ['-af', ','.join(boost), '-c:a', 'aac', '-b:a', '192k'] if boost else ['-c:a', 'copy']
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(FIXTURES / f'reel-{n}.mp4'), '-vf', f'{GRID},{SQUARE}',
                        '-c:v', 'libx264', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', *sound, str(out)], check=True)


def poll(bridge, job, timeout):
    end = time.time() + timeout
    while True:
        state = bridge.call('job', {'job_id': job['job_id'], 'action': 'get'})
        if state['status'] != 'running' or time.time() > end:
            return state
        time.sleep(1)

ST = 'window.__nuzky.store.getState()'
ENTER = 'Return'
ZOOMS = "import('/src/lib/zooms.ts')"
ZOOM_JOBS = f"return Object.values({ST}.jobs).filter((j) => j.kind === 'zooms').map((j) => ({{id: j.id, status: j.status, progress: j.progress, phase: j.phase}}))"
RECORD = f"""window.__zoomProgress = [];
window.__zoomRecorder?.();
window.__zoomRecorder = window.__nuzky.store.subscribe((s) => {{
  for (const j of Object.values(s.jobs)) if (j.kind === 'zooms') window.__zoomProgress.push([j.id, j.status, j.progress]);
}});"""


def rows(r):
    return r.s.run(ROWS)


def tools(r):
    r.s.run(f"window.__nuzky.store.setState({{panelTab: 'tools'}}); {ST}.select([])")
    wait(lambda: r.s.run("return document.querySelectorAll('[data-tool]').length") == 6, 5)


def zoom_jobs(r):
    return r.s.run(ZOOM_JOBS)


def running(r):
    return next((j for j in zoom_jobs(r) if j['status'] == 'running'), None)


def zooms_state(r, field):
    return json.loads(r.s.call(f"{ZOOMS}.then((m) => JSON.stringify(m.useZooms.getState().{field}))")['value'])


def finding(r):
    return zooms_state(r, 'finding')


def found(r):
    return zooms_state(r, 'found')


def suggest_directly(r):
    return r.s.call(f"{ZOOMS}.then((m) => m.suggestZooms()).then(String)")['value']


def sound_of(r, asset_id):
    return [p for p in (r.work / 'cache/nuzky/pcm').glob(f'{asset_id}.*.f32')]


class HeldSound:
    def __init__(self, r, asset_id):
        self.r, self.asset_id, self.locks = r, asset_id, []

    def __enter__(self):
        files = sound_of(self.r, self.asset_id)
        if not files:
            raise RuntimeError(f'the sound of {self.asset_id} was not prepared')
        import fcntl  # Windows, where other flows run, has none.
        self.unlock = lambda lock: fcntl.flock(lock, fcntl.LOCK_UN)
        for path in files:
            path.unlink()
            lock = open(f'{path}.lock', 'a+')
            fcntl.flock(lock, fcntl.LOCK_EX)
            self.locks.append(lock)
        return self

    def release(self):
        for lock in self.locks:
            self.unlock(lock)
            lock.close()
        self.locks = []

    def __exit__(self, *_):
        self.release()


def suggest_from_tools(r):
    r.s.run("document.querySelector('[data-tool=zooms] [data-tool-action]').focus()")
    press(ENTER)


def shots(r, name):
    for width, height in SIZES:
        resize(r, width, height)
        tools(r)
        r.s.run("document.querySelector('[data-tool=zooms]').scrollIntoView({block: 'center'})")
        time.sleep(0.6)
        r.shot(f'{width}x{height}-{name}')
    resize(r, *WINDOW)
    tools(r)


def waiting(r):
    return wait(lambda: (j := running(r)) and j['progress'] > 0 and j, 20, 0.1)


@flow('zoom-job', 'Suggest zooms as a job: Finding moments with the real percentage while a take\'s sound is prepared, Stop '
      'that ends it at once and leaves the project as it was, also under the AI lock, the project epoch on start and when '
      'another project opens, and a failure that says what failed', before=zooms_setup, reuse_transcripts=True)
def zoom_job(r):
    r.import_media(*takes(r))
    for take in takes(r):
        r.add_clip(take.name)
    bridge = Bridge(r, r.saved_project())
    try:
        job = poll(bridge, bridge.call('transcribe', {'language': 'cs', 'model': MODEL}), 600)
        r.check('Czech speech in all three takes is recognised', job['status'] == 'done', job)
        analysis = bridge.call('analyze', {'kind': 'emphasis'})
        r.check('an agent still gets zooms from analyze(emphasis)', analysis['zooms'], analysis)
        tools(r)
        r.check('Tools offers Suggest zooms', wait(lambda: rows(r)['zooms'] == {'state': 'No zooms yet', 'job': None, 'action': 'Suggest', 'disabled': False}, 20), rows(r))

        run = bridge.call('begin_run', {'label': 'Punch in'})['run_id']
        wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
        locked = r.s.run("const b = document.querySelector('[data-tool=zooms] [data-tool-action]'); return [b.getAttribute('aria-disabled'), b.title]")
        r.check('Suggest zooms waits while the AI edits, saying why', locked == ['true', AI_EDITING], locked)
        started = suggest_directly(r)
        r.check('nothing is suggested while the AI edits', started == 'false' and not zoom_jobs(r) and not finding(r), [started, zoom_jobs(r)])
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
        wait(lambda: not r.state()['aiRun'], 10)
    finally:
        bridge.close()

    last = max(a['id'] for a in r.state()['assets'])
    before = r.s.run(PROJECT)
    revision = r.s.run(f'return {ST}.snap.revision')
    with HeldSound(r, last) as held:
        suggest_from_tools(r)
        job = waiting(r)
        r.check('Suggest starts a job that measures the takes whose sound is ready and waits for the last one',
                job and 0.4 < job['progress'] < 0.9 and job['phase'] == 'Finding moments', zoom_jobs(r))
        time.sleep(1)
        still = running(r)
        r.check('it holds there while that sound is being prepared', still and job and still['progress'] == job['progress'], still)
        row = rows(r)['zooms']
        percent = f"{round(job['progress'] * 100)}%" if job else None
        r.check('the row shows Finding moments with the percentage, a progress bar and Stop',
                row['job'] and f'Finding moments · {percent}' in row['job'] and row['action'] == 'Stop' and not row['disabled'], row)
        bar = r.s.run("return document.querySelector('[data-tool=zooms] [role=progressbar]')?.getAttribute('aria-valuenow')")
        r.check('the progress bar says the same percentage', bar == str(round(job['progress'] * 100)) if job else False, bar)
        top = r.s.run("const s = [...document.querySelectorAll('header [role=status]')].find((s) => s.textContent.includes('Finding moments')); return s ? [s.textContent, [...(s.closest('[data-job-capsule]')?.parentElement?.querySelectorAll('button') ?? [])].some((b) => b.textContent.trim() === 'Stop')] : null")
        r.check('the top bar lists it with Stop', top and top[1], top)
        shots(r, 'running')

        r.s.run("document.querySelector('[data-tool=zooms] button').focus()")
        stop_at = time.time()
        press(ENTER)
        back = wait(lambda: rows(r)['zooms']['action'] == 'Suggest', 2, 0.02)
        took = time.time() - stop_at
        r.check('Stop gives the row back at once', back and took < 0.6, {'seconds': round(took, 2), 'row': rows(r)['zooms']})
        focus = r.s.run("return document.activeElement?.closest('[data-tool]')?.dataset.tool ?? null")
        r.check('the keyboard stays on the row\'s button, Suggest again', focus == 'zooms', focus)
        ended = wait(lambda: not running(r), 3, 0.05)
        r.check('the job ends although the sound is still being prepared elsewhere', ended and time.time() - stop_at < 3,
                {'jobs': zoom_jobs(r), 'seconds': round(time.time() - stop_at, 2)})
        r.check('Stop leaves the project untouched and suggests nothing',
                r.s.run(PROJECT) == before and r.s.run(f'return {ST}.snap.revision') == revision and not found(r) and not finding(r),
                {'revision': r.s.run(f'return {ST}.snap.revision'), 'found': found(r)})

        epoch = r.s.call("window.__nuzky.api.startZoomSuggestions('another-project').then(() => 'started', (e) => String(e))")['value']
        r.check('a start for another project is refused', 'EPOCH_CHANGED' in epoch, epoch)

        r.s.run("window.__nuzky.store.setState({panelTab: 'transcript'})")
        wait(lambda: r.s.run("const b = document.querySelector('[data-suggest-zooms]'); return !!b && b.getAttribute('aria-disabled') !== 'true'"), 20)
        r.s.run("document.querySelector('[data-suggest-zooms]').focus()")
        press(ENTER)
        stop = wait(lambda: r.s.run("const b = document.querySelector('[data-suggest-zooms]'); return b?.getAttribute('aria-label') === 'Stop finding moments' && b.textContent.includes('%') ? b.textContent : null"), 20, 0.1)
        r.check('in Transcript, Suggest zooms turns into Stop with the percentage', stop, stop)
        r.shot('transcript-running')
        bridge = Bridge(r, r.saved_project())
        try:
            run = bridge.call('begin_run', {'label': 'Punch in'})['run_id']
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            usable = r.s.run("const b = document.querySelector('[data-suggest-zooms]'); return b.getAttribute('aria-disabled') !== 'true' && document.activeElement === b")
            r.check('Stop still works while the AI edits and keeps the keyboard', usable, r.s.run("return document.querySelector('[data-suggest-zooms]').outerHTML.slice(0, 200)"))
            press(ENTER)
            r.check('Stop under the AI lock ends the job', wait(lambda: not running(r) and not finding(r), 3, 0.05), zoom_jobs(r))
            label = r.s.run("const b = document.querySelector('[data-suggest-zooms]'); return [b.textContent.trim(), b.getAttribute('aria-disabled'), b.title, document.activeElement === b]")
            r.check('the button is Suggest zooms again, waiting for the AI with the reason, focused', label == ['Suggest zooms', 'true', AI_EDITING, True], label)
            bridge.call('end_run', {'run_id': run, 'action': 'keep'})
            wait(lambda: not r.state()['aiRun'], 10)
        finally:
            bridge.close()

        tools(r)
        suggest_from_tools(r)
        r.check('a new search waits for the same sound', waiting(r), zoom_jobs(r))
        path = r.s.run(f'return {ST}.snap.path')
        r.s.call('window.__nuzky.newProjectFromMedia(arguments[0])', [str(FIXTURES / 'talk.mp4')])
        r.check('another project opens', wait(lambda: r.s.run(f'return {ST}.snap.path') != path, 20))
        tools(r)
        r.check('the other project shows no search for zooms', wait(lambda: not running(r) and not finding(r) and rows(r)['zooms']['job'] is None, 5), [zoom_jobs(r), rows(r)['zooms']])
        held.release()
        time.sleep(2)
        r.check('and never shows moments found for the project before', not found(r) and rows(r)['zooms']['job'] is None, found(r))
    log = (r.work / 'data/nuzky/logs/nuzky.log').read_text(errors='replace')
    r.check('each of the three searches stopped as a job', log.count('job zooms cancelled') == 3 and 'job zooms done' not in log,
            [line for line in log.splitlines() if 'job zooms' in line])

    r.s.run("window.__nuzky.openProject({path: arguments[0], name: 'Zooms'})", path)
    r.check('the takes open again', wait(lambda: r.s.run(f'return {ST}.snap?.path') == path and len(r.track()) == 3, 20))
    wait(lambda: sound_of(r, last) and not any(j['kind'] == 'audio' and j['status'] == 'running' for j in r.state()['jobs']), 20)
    tools(r)
    r.check('Tools offers Suggest zooms again', wait(lambda: rows(r)['zooms']['action'] == 'Suggest' and not rows(r)['zooms']['disabled'], 20), rows(r))
    r.s.run(RECORD)
    with HeldSound(r, last):
        suggest_from_tools(r)
        r.check('the search waits for the last take\'s sound once more', waiting(r), zoom_jobs(r))
    landed = wait(lambda: r.s.run("return document.activeElement?.hasAttribute('data-zoom-apply')"), 60)
    r.check('the job prepares the missing sound itself, then lands on Apply in Transcript', landed and sound_of(r, last),
            r.s.run('return document.activeElement?.outerHTML.slice(0, 120)'))
    seen = r.s.run('return window.__zoomProgress')
    values = [p for _, status, p in seen if status == 'running']
    r.check('its percentage rises from the takes measured to the end while that sound is prepared',
            values and values == sorted(values) and any(0.6 < p < 1 for p in values) and seen[-1][1] == 'done', seen)
    bridge = Bridge(r, path)
    try:
        analysis = bridge.call('analyze', {'kind': 'emphasis'})
        words = bridge.call('get_transcript', {})['words']
    finally:
        bridge.close()
    marked = r.s.run("""const words = {};
        for (const w of document.querySelectorAll('[data-zoom]')) (words[w.dataset.zoom] ??= []).push(w.textContent.trim());
        return Object.values(words).map((w) => w.join(' '));""")
    suggested = [' '.join(w['text'].strip() for w in words[z['from']:z['to'] + 1]) for z in analysis['zooms']]
    r.check('the job marks the sentences analyze(emphasis) suggests', marked and marked == suggested, {'marked': marked, 'analysis': suggested})
    shots(r, 'found')

    r.s.call(f"{ZOOMS}.then((m) => m.dismissZooms())")
    tools(r)
    r.check('dismissed, Tools offers Suggest zooms', wait(lambda: rows(r)['zooms']['action'] == 'Suggest' and not rows(r)['zooms']['disabled'], 10), rows(r))
    take = takes(r)[2]
    moved = take.with_suffix('.moved')
    take.rename(moved)
    try:
        suggest_from_tools(r)
        failure = wait(lambda: next((t for t in r.errors() if t.startswith('Suggest zooms failed')), None), 20)
        r.check('a failure says what failed', failure == f'Suggest zooms failed: {take.name} is missing. Relink it in Media, then try again.',
                {'toasts': r.errors(), 'jobs': zoom_jobs(r)})
        r.check('and the row offers Suggest again', wait(lambda: rows(r)['zooms']['action'] == 'Suggest', 5), rows(r))
        time.sleep(1)
        r.shot('failed')
    finally:
        moved.rename(take)
    r.check('no other error toast', [t for t in r.errors() if not t.startswith('Suggest zooms failed')] == [], r.errors())
    (r.work / 'zoom-jobs.json').write_text(json.dumps({'progress': seen, 'jobs': zoom_jobs(r)}, indent=2))
