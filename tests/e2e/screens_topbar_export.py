import subprocess, time

from e2e.harness import CLI, FIXTURES, Bridge, flow, wait
from e2e.screens import EDITOR, SIZES, close_all, resize, set_ai, step

ST = 'window.__nuzky.store.getState()'
SET_NAME = """const i = document.getElementById('export-file-name');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, arguments[0]);
    i.dispatchEvent(new Event('input', {bubbles: true}));"""
COVER_DONE = "[...document.querySelectorAll('[data-testid=cover-bar] button')].find((b) => b.textContent.trim() === 'Done').click()"
DIALOG = '[role=dialog][aria-labelledby=export-title]'
HOVER_EXPORT = f"""const b = [...document.querySelectorAll('{DIALOG} [data-tips-end] button')].find((b) => b.textContent.trim() === 'Export');
b.dispatchEvent(new PointerEvent(arguments[0] ? 'pointerover' : 'pointerout', {{bubbles: true, pointerType: 'mouse'}}));"""


def setup(r):
    projects = r.work / 'data/nuzky/projects'
    # The app opens the project made last.
    subprocess.run([str(CLI), 'new', str(projects / 'empty.nuzky')], env=r.env, check=True, capture_output=True)
    subprocess.run([str(CLI), 'new', str(projects / 'morning.nuzky'), str(FIXTURES / 'talk.mp4'), str(FIXTURES / 'wide.mp4'),
                    str(FIXTURES / 'portrait.mp4')], env=r.env, check=True, capture_output=True)


def open_dialog(r, what='video'):
    close_all(r)
    r.s.run("window.__nuzky.store.setState({exportOpen: true})")
    wait(lambda: r.s.run(f"return !!document.querySelector('{DIALOG}')"), 5)
    if what != 'video':
        r.s.run(f"[...document.querySelectorAll('{DIALOG} [role=group][aria-label=\"What to export\"] button')].find((b) => b.dataset.seg === arguments[0]).click()", what)
    time.sleep(0.7)


def fake_export(r, out, on):
    if on:
        r.s.run("""const s = window.__nuzky.store, st = s.getState();
            s.setState({jobs: {...st.jobs, 'export:screens': {id: 'export:screens', kind: 'export', label: 'Exporting Morning run.mp4', status: 'running',
                                                             progress: 0.64, phase: 'Rendering', message: null, output: null}},
                        exportStarted: {...st.exportStarted, 'export:screens': {projectPath: st.snap.path, path: arguments[0] + '/Morning run.mp4',
                            name: 'Morning run.mp4', folder: arguments[0], w: 1920, h: 1080, fps: 30, durationUs: 12000000, startedAtMs: Date.now() - 14000,
                            image: window.__nuzky.api.exportPicture(st.snap.timelines.find((t) => t.open).id, st.snap.sessionEpoch)}}});""",
              str(out))
    else:
        r.s.run("""const s = window.__nuzky.store, st = s.getState(); const jobs = {...st.jobs}; delete jobs['export:screens'];
            s.setState({jobs, exportPopover: false});""")
    time.sleep(0.5)


@flow('screens-topbar-export', 'The top bar, the Export dialog, the export capsule and its popover, and the way into the cover and back at 1440 x 900, '
      '1512 x 945 and 1024 x 640, after exporting through the dialog for real', before=setup)
def screens_topbar_export(r):
    wait(lambda: r.s.run(EDITOR), 20)
    r.s.run(f"{ST}.edit({{type: 'addText', startUs: 1000000, text: 'AIRTIME', style: {{fontSize: 120, color: '#ffffff'}}}})")
    r.import_media(FIXTURES / 'music.mp3')
    out = r.work / 'out'
    out.mkdir()
    r.s.run("localStorage.setItem('nuzky.exportFolders', JSON.stringify({'': arguments[0]}))", str(out))
    morning = r.s.run(f'return {ST}.snap.path')

    # Export through the dialog: it closes once the export starts, the file lands in Save to, and the export is the last one.
    resize(r, 1440, 900)
    r.s.run("document.querySelector('header [data-spot=export]').click()")
    r.check('Export opens the dialog', wait(lambda: r.s.run(f"return !!document.querySelector('{DIALOG}')"), 5))
    time.sleep(0.6)
    r.check('the file name starts as the project', r.s.run(f"return document.getElementById('export-file-name').value === {ST}.snap.project.name"),
            r.s.run("return document.getElementById('export-file-name').value"))
    r.check('the file name has focus', r.s.run("return document.activeElement?.id") == 'export-file-name')
    r.s.run(SET_NAME, 'First')
    r.s.run("const i = document.getElementById('export-file-name'); i.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}))")
    r.check('Enter in File name starts the export and closes the dialog', wait(lambda: not r.s.run(f'return {ST}.exportOpen'), 10))
    r.check('the export writes into Save to', wait(lambda: (out / 'First.mp4').exists() and r.s.run(f'return {ST}.lastExport?.bytes > 0'), 120),
            r.s.run(f'return {ST}.lastExport'))
    r.check('the export capsule gives Export back once done', wait(lambda: r.s.run("return !!document.querySelector('header button[aria-label=Export]')"), 10))
    refused = r.s.call('window.__nuzky.api.openExport(arguments[0])', str(r.work / 'app.log'))
    r.check('Open opens only a file an export wrote', not refused['ok'] and 'only the files it exported' in refused['error'], refused)

    open_dialog(r)
    r.s.run(SET_NAME, 'First')
    replace = wait(lambda: r.s.run(f"return document.querySelector('{DIALOG}').textContent.includes('First.mp4 is already in out')"), 5)
    r.check('an existing file is named before Export', replace)
    r.check('Export waits for Replace to be allowed',
            r.s.run(f"return [...document.querySelectorAll('{DIALOG} button')].find((b) => b.textContent.trim() === 'Export')?.getAttribute('aria-disabled')") == 'true')
    r.s.run(SET_NAME, 'a/b')
    time.sleep(0.3)
    r.check('a name with a separator is refused', 'cannot hold' in r.s.run(f"return document.querySelector('{DIALOG}').textContent"))
    close_all(r)

    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        set_ai(r, False)
        close_all(r)
        r.s.run(f'{ST}.select([]); {ST}.seek(1500000)')
        step(r, f'{tag}-topbar', lambda: time.sleep(0.6))
        step(r, f'{tag}-topbar-ai-open', lambda: set_ai(r, True))
        set_ai(r, False)
        step(r, f'{tag}-export', lambda: open_dialog(r))
        step(r, f'{tag}-export-replace', lambda: (r.s.run(SET_NAME, 'First'), time.sleep(0.8)))
        step(r, f'{tag}-export-replace-reason', lambda: (r.s.run(HOVER_EXPORT, True), time.sleep(0.9)))
        r.s.run(HOVER_EXPORT, False)
        step(r, f'{tag}-export-replace-allowed', lambda: (r.s.run(f"document.querySelector('{DIALOG} [role=alert] input[type=checkbox], {DIALOG} [role=alert] [role=checkbox]').click()"), time.sleep(0.4)))
        step(r, f'{tag}-export-bad-name', lambda: (r.s.run(SET_NAME, 'Morning: run?'), time.sleep(0.4)))
        step(r, f'{tag}-export-audio', lambda: open_dialog(r, 'audio'))
        step(r, f'{tag}-export-timeline', lambda: (open_dialog(r, 'timeline'), time.sleep(0.8)))
        step(r, f'{tag}-export-recap', lambda: open_dialog(r, 'recap'))
        step(r, f'{tag}-export-cover', lambda: open_dialog(r, 'cover'))
        close_all(r)
        fake_export(r, out, True)
        step(r, f'{tag}-capsule', lambda: time.sleep(0.3))
        step(r, f'{tag}-popover', lambda: (r.s.run("document.querySelector('header [data-export-capsule]').click()"), time.sleep(0.5)))
        r.check(f'{tag}: Ctrl+E while exporting opens the popover',
                (r.s.run(f"{ST}; window.__nuzky.store.setState({{exportPopover: false}})"), r.key('e', ctrlKey=True), time.sleep(0.3),
                 r.s.run(f'return {ST}.exportPopover && !{ST}.exportOpen'))[-1])
        step(r, f'{tag}-home-exporting', lambda: (r.s.run("window.__nuzky.store.setState({exportPopover: false, view: 'home'})"), time.sleep(1)))
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        fake_export(r, out, False)
        step(r, f'{tag}-cover-mode', lambda: (r.s.run("document.querySelector('[data-testid=cover-tile]').click()"), time.sleep(0.8)))
        r.check(f'{tag}: Done leaves the cover editor', (r.s.run(COVER_DONE), time.sleep(0.4), r.s.run('return !window.__nuzky.cover.getState().open'))[-1])
        r.check(f'{tag}: a short video has no switch to Reels', r.s.run("return !document.querySelector('header [aria-label=Deliver]')"))
        bridge = Bridge(r, morning)
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            step(r, f'{tag}-locked', lambda: time.sleep(0.6))
            r.s.run("document.querySelector('[data-testid=cover-tile]').click()")
            step(r, f'{tag}-cover-locked', lambda: time.sleep(0.8))
            r.check(f'{tag}: the cover opens and Done leaves it while the AI edits', r.s.run('return !!window.__nuzky.cover.getState().open')
                    and (r.s.run(COVER_DONE), time.sleep(0.4), r.s.run('return !window.__nuzky.cover.getState().open'))[-1])
            r.check(f'{tag}: Export stays usable while the AI edits',
                    r.s.run("return document.querySelector('header [data-spot=export]').getAttribute('aria-disabled') !== 'true'"))
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
            wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
        finally:
            bridge.close()
        r.s.run("window.__nuzky.openProject({path: arguments[0], name: 'empty'})", str(r.work / 'data/nuzky/projects/empty.nuzky'))
        wait(lambda: r.s.run(f"return {ST}.snap?.path?.endsWith('empty.nuzky') && {ST}.view === 'editor'"), 20)
        step(r, f'{tag}-empty', lambda: time.sleep(1))
        r.check(f'{tag}: an empty timeline disables Export and Cover',
                r.s.run("return document.querySelector('header [data-spot=export]').getAttribute('aria-disabled') === 'true' && document.querySelector('[data-testid=cover-tile]').getAttribute('aria-disabled') === 'true'"))
        r.s.run("window.__nuzky.openProject({path: arguments[0], name: 'morning'})", morning)
        wait(lambda: r.s.run(f"return {ST}.snap?.path === arguments[0] && {ST}.view === 'editor'", morning), 20)
        time.sleep(0.8)
