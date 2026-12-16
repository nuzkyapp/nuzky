import time

from e2e.harness import FIXTURES, Bridge, flow, wait
from e2e.home import TYPE, make
from e2e.screens import EDITOR, FAKE, SIZES, close_all, resize, step

ST = 'window.__nuzky.store.getState()'
SIGNED_IN = """window.__nuzky.account.setState({status: {state: 'signedIn', email: 'alex@example.com', name: null},
  sync: {syncing: false, syncedMs: Date.now() - 12 * 60000, error: null}});"""
SIGNED_OUT = "window.__nuzky.account.setState({status: {state: 'signedOut', email: null, notice: null}, sync: null})"
UPDATE = "window.__nuzky.updates.setState({enabled: true, latest: '0.1.20-alpha', canInstall: true, checking: null, install: arguments[0]})"
NO_UPDATE = "window.__nuzky.updates.setState({latest: null, install: null})"


def setup(r):
    make(r, 'summit.nuzky', 'Summit push', [FIXTURES / 'wide.mp4'], 6)
    make(r, 'goggles.nuzky', 'Goggles teaser', [FIXTURES / 'portrait.mp4'], 1)
    make(r, 'carving.nuzky', 'Carving tutorial', [FIXTURES / 'wide.mp4', FIXTURES / 'talk.mp4'], 18)
    make(r, 'light.nuzky', 'Last light', [FIXTURES / 'talk.mp4'], 25)
    make(r, 'morning.nuzky', 'Morning run', [FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4'], 0.003)
    r.env.update(NUZKY_AGENT_CLAUDE=str(FAKE), NUZKY_AGENT_CODEX=str(r.work / 'no-codex'), NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


def home(r, page='projects'):
    close_all(r)
    r.s.run(f"window.__nuzky.library.setState({{page: '{page}', filter: 'all', selection: []}}); window.__nuzky.store.setState({{view: 'home'}})")
    time.sleep(1.2)


def palette(r, text):
    r.s.run("window.__nuzky.store.setState({launcherOpen: true})")
    wait(lambda: r.s.run("return document.activeElement?.getAttribute('role') === 'combobox'"), 5)
    r.s.run(TYPE, '[role=combobox]', text)
    time.sleep(0.9)


@flow('screens-home-palette', 'Home, Settings and the palette at 1440 x 900, 1512 x 945 and 1024 x 640: the home screen with an update and '
      'the account, search results, the drafts page, the palette over home and the editor, typed, locked by the AI, Settings › Account',
      before=setup, home=True)
def screens_home_palette(r):
    wait(lambda: r.s.run("return (window.__nuzky.library.getState().projects ?? []).length >= 5"), 20)
    paths = {p['name']: p['path'] for p in r.s.run("return window.__nuzky.library.getState().projects.map((p) => ({name: p.name, path: p.path}))")}
    r.s.call("""window.__nuzky.api.createCollection('Ski season').then((c) => window.__nuzky.api.setCollection(arguments[0], c.id))
        .then(() => window.__nuzky.api.createCollection('Tutorials')).then((c) => window.__nuzky.api.setCollection(arguments[1], c.id))
        .then(() => window.__nuzky.refreshLibrary())""", [paths['Summit push'], paths['Goggles teaser']], [paths['Carving tutorial']])
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    wait(lambda: r.s.run(EDITOR), 20)
    r.s.run(f"{ST}.edit({{type: 'addText', startUs: 1000000, text: 'AIRTIME', style: {{fontSize: 120, color: '#ffffff'}}}})")
    time.sleep(1)
    text = next((c['id'] for t in r.state()['tracks'] for c in t['clips'] if c.get('kind') == 'text' or 'text' in c), None)
    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        r.s.run(SIGNED_IN)
        r.s.run(UPDATE, None)
        step(r, f'{tag}-home-update', lambda: home(r))
        r.s.run(UPDATE, {'stage': 'ready'})
        step(r, f'{tag}-home-ready', lambda: time.sleep(0.5))
        r.s.run(NO_UPDATE)
        r.s.run(SIGNED_OUT)
        step(r, f'{tag}-home-plain', lambda: time.sleep(0.5))
        step(r, f'{tag}-home-results', lambda: (r.s.run("window.__nuzky.library.setState({handoffQuery: 'morning'})"), time.sleep(1)))
        r.s.run("document.activeElement?.blur()")
        r.key('Escape')
        step(r, f'{tag}-home-drafts', lambda: home(r, 'drafts'))
        home(r)
        step(r, f'{tag}-palette-home', lambda: (r.s.run("window.__nuzky.store.setState({launcherOpen: true})"), time.sleep(0.8)))
        close_all(r)
        step(r, f'{tag}-palette-home-typed', lambda: palette(r, 'new'))
        close_all(r)
        r.s.run(SIGNED_IN)
        step(r, f'{tag}-settings-account', lambda: (r.s.run("window.__nuzky.openSettings('account')"), time.sleep(1.2), r.s.run(SIGNED_IN), time.sleep(0.4)))
        close_all(r)
        step(r, f'{tag}-settings-general', lambda: (r.s.run("window.__nuzky.openSettings('general')"), time.sleep(0.8)))
        close_all(r)
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        wait(lambda: r.s.run(EDITOR), 10)
        if text:
            r.s.run(f'{ST}.select([arguments[0]])', text)
        step(r, f'{tag}-palette-editor', lambda: (r.s.run("window.__nuzky.store.setState({launcherOpen: true})"), time.sleep(0.8)))
        close_all(r)
        step(r, f'{tag}-palette-zoom', lambda: palette(r, 'zoom'))
        close_all(r)
        step(r, f'{tag}-palette-settings', lambda: palette(r, 'sign in'))
        close_all(r)
        r.s.run(f'{ST}.select([])')
        bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'))
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            step(r, f'{tag}-palette-locked', lambda: palette(r, 'split'))
            close_all(r)
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
            wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
        finally:
            bridge.close()
    close_all(r)

    # Typing on the home screen opens the palette with the letter typed; Ctrl+Enter there asks the agent in the editor.
    home(r)
    r.s.run('document.activeElement?.blur()')
    r.key('m')
    r.check('a letter typed on the home screen opens the palette with it',
            wait(lambda: r.s.run("return document.querySelector('[role=combobox]')?.value") == 'm', 3), r.s.run("return document.querySelector('[role=combobox]')?.value"))
    r.s.run(TYPE, '[role=combobox]', 'Tighten the opener')
    time.sleep(0.5)
    ask = "return [...document.querySelectorAll('#launcher-list [role=group][aria-label=Ask] [role=option]')].map((o) => o.textContent)"
    r.check('the last row asks the agent what was typed', (r.s.run(ask) or [''])[0].startswith('Ask Claude Code: “Tighten the opener”'), r.s.run(ask))
    r.key('Enter', ctrlKey=True)
    said = "return window.__nuzky.agent.getState().items.filter((i) => i.kind === 'user').map((i) => i.text)"
    r.check('Ctrl+Enter goes to the editor, opens the AI panel and sends it',
            wait(lambda: r.s.run(f'return {ST}.view') == 'editor' and r.s.run("return !!document.querySelector('aside[aria-label=AI]')")
                 and 'Tighten the opener' in (r.s.run(said) or []), 10), r.s.run(said))
    time.sleep(0.8)
    r.shot('asked')
