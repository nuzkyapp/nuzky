import time

from e2e.harness import FIXTURES, Bridge, flow, link_models, wait, webdriver

SIZES = [(1440, 900), (1512, 945), (1024, 640)]
ST = 'window.__nuzky.store.getState()'
ROWS = """return Object.fromEntries([...document.querySelectorAll('[data-tool]')].map((li) => {
  const b = li.querySelector('button');
  return [li.dataset.tool, {state: li.querySelector('[data-tool-state]')?.textContent ?? null,
    job: li.querySelector('[role=progressbar]') ? li.innerText.split('\\n').slice(2).join(' ').replace(/\\s+/g, ' ') : null,
    action: b?.textContent.trim() ?? null, disabled: b?.getAttribute('aria-disabled') === 'true'}];
}));"""
FAKE_JOBS = """const s = window.__nuzky.store;
const job = (id, kind, label, progress, phase) => ({id, kind, label, status: 'running', progress, phase, message: null, output: null});
s.setState({jobs: {...s.getState().jobs, 'transcript:fake': job('transcript:fake', 'transcript', 'Transcript', 0.42, 'Recognising speech'),
  'vision-models:fake': job('vision-models:fake', 'vision-models', 'Face model', 0.3, 'Downloading the face model'),
  'zooms:fake': job('zooms:fake', 'zooms', 'Finding moments to zoom on', 0.64, 'Finding moments')}});"""
NO_FAKE_JOBS = """const s = window.__nuzky.store; const jobs = {...s.getState().jobs};
delete jobs['transcript:fake']; delete jobs['vision-models:fake']; delete jobs['zooms:fake']; s.setState({jobs});"""


def resize(r, width, height):
    webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
    wait(lambda: r.s.run('return [window.innerWidth, window.innerHeight]') == [width, height], 5)
    time.sleep(0.6)


def show(r):
    r.s.run(f"window.__nuzky.store.setState({{panelTab: 'tools'}}); {ST}.select([])")
    wait(lambda: r.s.run("return document.querySelectorAll('[data-tool]').length") == 6, 5)


def shots(r, name, tool=None):
    for width, height in SIZES:
        resize(r, width, height)
        show(r)
        if tool:
            r.s.run("document.querySelector(`[data-tool=${arguments[0]}]`).scrollIntoView({block: 'center'})", tool)
        time.sleep(0.6)
        r.shot(f'{width}x{height}-{name}')
    resize(r, 1440, 900)


def rows(r):
    return r.s.run(ROWS)


@flow('screens-tools', 'The Tools panel at 1440 x 900, 1512 x 945 and 1024 x 640: an empty project, a new one, under the AI lock, '
      'with work running, after captions, with zooms found, with a song and with an error, for looking at the design', before=link_models)
def screens_tools(r):
    r.s.run("window.__nuzky.speech.setState({model: 'small', language: 'en'})")
    show(r)
    time.sleep(1)
    r.check('an empty project says why each tool waits', rows(r)['cleanup']['disabled'], rows(r))
    shots(r, 'empty')

    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    show(r)
    r.check('a new project asks to transcribe', wait(lambda: rows(r)['cleanup']['action'] == 'Transcribe', 10), rows(r))
    shots(r, 'new')

    bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'))
    try:
        run = bridge.call('begin_run', {'label': 'Tighten the opener'})
        wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
        shots(r, 'locked')
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
        wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
    finally:
        bridge.close()

    r.s.run(FAKE_JOBS)
    r.s.call("import('/src/lib/zooms.ts').then((m) => m.useZooms.setState({finding: {job: 'zooms:fake'}}))")
    shots(r, 'running')
    r.check('running work shows its progress', rows(r)['cleanup']['job'] and 'Finding moments · 64%' in (rows(r)['zooms']['job'] or ''), rows(r))
    r.s.run(NO_FAKE_JOBS)
    r.s.call("import('/src/lib/zooms.ts').then((m) => m.useZooms.setState({finding: null}))")

    show(r)
    r.s.run("document.querySelector('[data-tool=captions] [data-tool-action]').click()")
    job = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'captions' and j['status'] != 'running'), None), 600, 1)
    r.check('Generate in Tools makes captions', job and job['status'] == 'done', job)
    show(r)
    r.check('captions show as done', wait(lambda: (rows(r)['captions']['state'] or '').startswith('Done'), 10), rows(r))
    shots(r, 'done')

    r.s.run("document.querySelector('[data-tool=zooms] [data-tool-action]').click()")
    landed = wait(lambda: r.s.run("return document.activeElement?.hasAttribute('data-zoom-apply')"), 60)
    r.check('Suggest lands on Apply in Transcript', landed, r.s.run('return document.activeElement?.outerHTML.slice(0, 120)'))
    shots(r, 'zooms-found')

    r.s.call(f"window.__nuzky.api.soundAdd('nuzky:dancing', 0, false, {ST}.snap.sessionEpoch).then((s) => {ST}.setSnap(s))")
    wait(lambda: any(t['kind'] == 'audio' and t['clips'] for t in r.state()['tracks']), 20)
    show(r)
    time.sleep(1.5)
    shots(r, 'music', 'beat')

    clip = next(c['id'] for t in r.state()['tracks'] if t['kind'] == 'audio' for c in t['clips'])
    r.s.call("import('/src/lib/beats.ts').then((m) => m.useBeats.setState((s) => ({errors: {...s.errors, [arguments[0]]: 'The song could not be read.'}})))", clip)
    shots(r, 'error', 'beat')
    r.check('no error toast', not r.errors(), r.errors())
