import subprocess, time

from e2e.ai_panel import agent, click, idle, send
from e2e.harness import CLI, FIXTURES, WINDOW, Bridge, flow, wait, webdriver

SIZES = [WINDOW, (1024, 640)]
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


TRANSPORT = """const bar = document.querySelector('section[aria-label=Preview] [data-transport]');
if (!bar) return null;
const b = bar.getBoundingClientRect(), play = bar.querySelector('button[aria-label^=Play], button[aria-label^=Pause]').getBoundingClientRect();
const time = bar.querySelector('.timecode');
const sides = [...bar.children].filter((c) => !c.contains(bar.querySelector('button[aria-label^=Play], button[aria-label^=Pause]')));
return {offset: Math.round(Math.abs((b.left + b.right) / 2 - (play.left + play.right) / 2)),
        time: time ? time.textContent : null, timeWhole: time ? time.scrollWidth <= time.clientWidth + 1 && time.getBoundingClientRect().left >= b.left : false,
        overflow: sides.some((c) => c.scrollWidth > c.clientWidth + 1)};"""


def transport_ok(r, tag):
    t = r.s.run(TRANSPORT)
    r.check(f'{tag}: Play sits in the middle of the transport and the current time shows whole',
            t and t['offset'] <= 2 and t['timeWhole'] and not t['overflow'] and ':' in (t['time'] or ''), t)


def loop_and_speed_keys(r, tag):
    st = 'window.__nuzky.store.getState()'
    pill = lambda: r.s.run("return document.querySelector('[data-speed]').textContent")
    looping = lambda: r.s.run("return document.querySelector('[data-loop]').getAttribute('aria-pressed')") == 'true'
    r.s.run('document.activeElement?.blur()')
    r.key('>')
    r.check(f'{tag}: > plays the preview one speed faster', wait(lambda: pill() == '1.5×', 3), pill())
    r.key('<')
    r.check(f'{tag}: < plays it one speed slower again', wait(lambda: pill() == '1×', 3), pill())
    r.key('L', shiftKey=True)
    r.check(f'{tag}: Shift+L turns Loop on', wait(looping, 3))
    end = r.s.run(f'return {st}.snap.project.tracks.flatMap((t) => t.clips).reduce((e, c) => Math.max(e, c.startUs + c.durationUs), 0)')
    r.s.run(f'{st}.seek(arguments[0])', end - 600000)
    time.sleep(0.3)
    r.s.run(f'{st}.togglePlay()')
    wrapped = wait(lambda: r.s.run(f'const s = {st}; return s.playing && s.timeUs < 1500000'), 8)
    r.check(f'{tag}: with Loop on, playing past the end goes on from the start', wrapped, r.s.run(f'const s = {st}; return [s.playing, s.timeUs]'))
    r.shot(f'{tag}-loop')
    r.s.run(f'if ({st}.playing) {st}.togglePlay()')
    r.key('L', shiftKey=True)
    r.check(f'{tag}: Shift+L turns Loop off again', wait(lambda: not looping(), 3))
    r.s.run(f'{st}.seek(1500000)')
    time.sleep(0.3)


def step(r, name, fn):
    try:
        fn()
        r.shot(name)
        r.check(f'{name} is on screen', True)
    except Exception as error:  # noqa: BLE001 - one broken screen must not hide the others
        r.check(f'{name} is on screen', False, repr(error))


@flow('screens', 'Every main screen of the editor and home in full screen and at 1024 x 640: nothing selected, a title, a video clip, '
      'the AI docked, the AI editing, Export, the launcher, Settings and home, for looking at the design', before=setup)
def screens(r):
    wait(lambda: r.s.run(EDITOR), 20)
    r.s.run("window.__nuzky.store.getState().edit({type: 'addText', startUs: 1000000, text: 'AIRTIME', style: {fontSize: 120, color: '#ffffff'}})")
    r.import_media(FIXTURES / 'music.mp3')
    time.sleep(1)
    state = r.state()
    main = next(t for t in state['tracks'] if t['id'] == 'main')['clips']
    text = next((c['id'] for t in state['tracks'] for c in t['clips'] if c.get('text')), None)
    st = 'window.__nuzky.store.getState()'
    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        set_ai(r, False)
        close_all(r)
        r.s.run(f'{st}.select([]); {st}.seek(1500000)')
        step(r, f'{tag}-editor', lambda: time.sleep(0.8))
        transport_ok(r, f'{tag} editor')
        if (width, height) == WINDOW:
            loop_and_speed_keys(r, tag)
        if text:
            step(r, f'{tag}-title', lambda: (r.s.run(f'{st}.select([arguments[0]])', text), time.sleep(0.8)))
        step(r, f'{tag}-video-clip', lambda: (r.s.run(f'{st}.select([arguments[0]])', main[0]['id']), time.sleep(0.8)))
        step(r, f'{tag}-speed-menu', lambda: (r.s.run("document.querySelector('[data-speed]').dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 1}))"), time.sleep(0.8)))
        r.check(f'{tag}: the speed menu lists 0.25× to 3× with Normal at 1×, Slower and Faster',
                r.s.run("const m = document.querySelector('[role=menu][aria-label=\"Playback speed\"]'); return m && m.textContent")
                == 'Playback speed0.25×0.5×1×Normal1.5×2×3×Slower⇧<Faster⇧>', r.s.run("return document.querySelector('[role=menu]')?.textContent"))
        r.key('Escape')
        time.sleep(0.3)
        r.s.run(f'{st}.select([])')
        step(r, f'{tag}-ai', lambda: set_ai(r, True))
        transport_ok(r, f'{tag} AI docked')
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
    conversation(r, text)


def conversation(r, text):
    """A conversation with the fake agent in full screen, beside a selected title: choices, a run's card, and a run at work
    with the inspector locked."""
    st = 'window.__nuzky.store.getState()'
    tag = f'{WINDOW[0]}x{WINDOW[1]}'
    resize(r, *WINDOW)
    close_all(r)
    set_ai(r, True)
    if text:
        r.s.run(f'{st}.select([arguments[0]]); {st}.seek(1500000)', text)
    send(r, 'What options do I have?')
    r.check('the fake agent offers two choices', wait(lambda: r.s.run("return document.querySelectorAll('aside[aria-label=AI] [role=group] button').length") == 2 and agent(r)['status'] == 'idle', 20))
    click(r, 'The last take')
    idle(r)
    send(r, 'slow edit please')
    if r.check('a slow edit locks the editor', wait(lambda: r.state()['aiRun'] and r.s.run(f'return {st}.lockShown'), 20)):
        if text:
            r.s.run(f'{st}.select([arguments[0]])', text)
        step(r, f'{tag}-ai-working', lambda: time.sleep(2.5))
    click(r, 'Stop')
    idle(r)
    send(r, 'cut the pause at the start')
    r.check('the fake agent ends its cut with a run card', wait(lambda: agent(r)['status'] == 'idle' and 'run' in agent(r)['kinds'], 30), agent(r))
    step(r, f'{tag}-ai-conversation', lambda: time.sleep(0.8))
