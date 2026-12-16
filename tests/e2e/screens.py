import subprocess, time

from e2e.harness import CLI, FIXTURES, Bridge, flow, wait, webdriver

SIZES = [(1440, 900), (1512, 945), (1024, 640)]
EDITOR = "return !!document.querySelector('section[aria-label=Timeline]') && !!document.querySelector('section[aria-label=Preview]')"
FAKE = FIXTURES.parent / 'tests/e2e/fake_agent'


def setup(r):
    project = r.work / 'data/nuzky/projects/morning.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(FIXTURES / 'talk.mp4'), str(FIXTURES / 'wide.mp4'), str(FIXTURES / 'portrait.mp4')],
                   env=r.env, check=True, capture_output=True)
    r.env.update(NUZKY_AGENT_CLAUDE=str(FAKE), NUZKY_AGENT_CODEX=str(r.work / 'no-codex'), NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


def resize(r, width, height):
    webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
    wait(lambda: r.s.run('return [window.innerWidth, window.innerHeight]') == [width, height], 5)
    time.sleep(0.6)


def close_all(r):
    r.s.run("""window.__nuzky.store.setState({exportOpen: false, launcherOpen: false});
               window.__nuzky.settings.setState({open: false}); document.activeElement?.blur();""")
    time.sleep(0.3)


def ai_open(r):
    return bool(r.s.run("return !!document.querySelector('aside[aria-label=AI]')"))


def set_ai(r, on):
    if ai_open(r) != on:
        r.key('j', ctrlKey=True)
        wait(lambda: ai_open(r) == on, 5)
        time.sleep(0.5)


def step(r, name, fn):
    try:
        fn()
        r.shot(name)
        r.check(f'{name} is on screen', True)
    except Exception as error:  # noqa: BLE001 - one broken screen must not hide the others
        r.check(f'{name} is on screen', False, repr(error))


@flow('screens', 'Every main screen of the editor and home at 1440 x 900, 1512 x 945 and 1024 x 640: nothing selected, a title, a video clip, '
      'the AI docked, the AI editing, Export, the launcher, Settings and home, for looking at the design', before=setup)
def screens(r):
    wait(lambda: r.s.run(EDITOR), 20)
    r.s.run("window.__nuzky.store.getState().edit({type: 'addText', startUs: 1000000, text: 'AIRTIME', style: {fontSize: 120, color: '#ffffff'}})")
    r.import_media(FIXTURES / 'music.mp3')
    time.sleep(1)
    state = r.state()
    main = next(t for t in state['tracks'] if t['id'] == 'main')['clips']
    text = next((c['id'] for t in state['tracks'] for c in t['clips'] if c.get('kind') == 'text' or 'text' in c), None)
    st = 'window.__nuzky.store.getState()'
    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        set_ai(r, False)
        close_all(r)
        r.s.run(f'{st}.select([]); {st}.seek(1500000)')
        step(r, f'{tag}-editor', lambda: time.sleep(0.8))
        if text:
            step(r, f'{tag}-title', lambda: (r.s.run(f'{st}.select([arguments[0]])', text), time.sleep(0.8)))
        step(r, f'{tag}-video-clip', lambda: (r.s.run(f'{st}.select([arguments[0]])', main[0]['id']), time.sleep(0.8)))
        r.s.run(f'{st}.select([])')
        step(r, f'{tag}-ai', lambda: set_ai(r, True))
        bridge = Bridge(r, r.s.run(f'return {st}.snap.path'))
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {st}.lockShown'), 10)
            step(r, f'{tag}-ai-editing', lambda: time.sleep(0.8))
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
            wait(lambda: not r.s.run(f'return {st}.aiRun'), 10)
        finally:
            bridge.close()
        set_ai(r, False)
        step(r, f'{tag}-export', lambda: (r.s.run('window.__nuzky.store.setState({exportOpen: true})'), time.sleep(0.8)))
        close_all(r)
        step(r, f'{tag}-launcher', lambda: (r.s.run('window.__nuzky.store.setState({launcherOpen: true})'), time.sleep(0.8)))
        close_all(r)
        step(r, f'{tag}-settings', lambda: (r.s.run('window.__nuzky.openSettings()'), time.sleep(0.8)))
        close_all(r)
        step(r, f'{tag}-home', lambda: (r.s.run("window.__nuzky.store.setState({view: 'home'})"), time.sleep(1.2)))
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        time.sleep(0.5)
