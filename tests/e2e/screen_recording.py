"""Record screen in Media on macOS and Linux, with a stand-in for `screencapture` and the Linux desktop's question that
records nothing (fake_screencapture): nothing records until the user asks, on macOS by picking the whole screen or a
window, the top bar shows the recording with Stop and Discard, Stop
adds it to Media as one undo step, Discard leaves nothing behind, and a recording the system ends lands in Media too.
On Windows a real window is recorded and clicked (click_target)."""
import json, subprocess, sys, time
from pathlib import Path

from e2e.harness import CLI, LINUX, MACOS, WINDOWS, Bridge, export, flow, wait, webdriver

MENU = "document.querySelector('[role=menu][aria-label=\"Record screen\"]')"
INDICATOR = "document.querySelector('[data-screen-recording]')"



def small_window(r, name):
    """A screenshot in the smallest window, 1024 × 640, then back to 1440 × 900."""
    for width, height, shot in ((1024, 640, name), (1440, 900, None)):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        if shot:
            time.sleep(0.5)
            r.shot(shot)


def setup(r):
    video = r.work / 'screen.mov'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=30:d=3', '-c:v', 'libx264',
                    '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-an', str(video)], check=True)
    r.env.update(NUZKY_SCREENCAPTURE=str(Path(__file__).with_name('fake_screencapture')),
                 NUZKY_FAKE_SCREENCAPTURE_LOG=str(r.work / 'screencapture.log'), NUZKY_FAKE_SCREENCAPTURE_VIDEO=str(video),
                 NUZKY_FAKE_SCREENCAPTURE_END=str(r.work / 'system-stop'))
    (r.work / 'screencapture.log').write_text('')


def runs(r):
    return [json.loads(line) for line in (r.work / 'screencapture.log').read_text().splitlines()]


def recordings(r):
    return sorted((r.work / 'data/nuzky/recordings').glob('*.mov')) if (r.work / 'data/nuzky/recordings').is_dir() else []


def assets(r):
    return r.s.run('return window.__nuzky.store.getState().snap.project.assets', retries=3)


def canvas(r):
    return r.s.run('const c = window.__nuzky.store.getState().snap.project.canvas; return [c.width, c.height]', retries=3)


def open_menu(r):
    if LINUX:
        return None  # the desktop asks what to record, once the button is pressed
    r.s.run("document.querySelector('[data-record-screen]').click()")
    return wait(lambda: r.s.run(f"const m = {MENU}; return m && [...m.querySelectorAll('[role=menuitem]')].map((i) => i.textContent)"), 10)


def choose(r, index):
    if LINUX:
        r.s.run("document.querySelector('[data-record-screen]').click()")
    else:
        r.s.run(f"{MENU}.querySelectorAll('[role=menuitem]')[arguments[0]].click()", index)
    return wait(lambda: r.s.run(f'return {INDICATOR}?.textContent ?? null'), 10)


def record_screen(r):
    time.sleep(2)
    r.check('nothing records the screen before the user asks', runs(r) == [] and not r.s.run(f'return !!{INDICATOR}'), runs(r))
    tile = r.s.run("const b = document.querySelector('[data-record-screen]'); return b && [b.getAttribute('aria-label'), b.getAttribute('aria-disabled')]")
    r.check('Media offers Record screen', tile and tile[0] == 'Record screen' and tile[1] != 'true', tile)
    r.shot('media')

    items = open_menu(r)
    if MACOS:
        r.check('its menu offers the whole screen and the windows of other apps', items and items[0] == 'Whole screen', items)
        time.sleep(0.3)
        r.shot('menu')
    shown = choose(r, 0)
    r.check('the top bar shows the recording with Stop', shown and shown.startswith('Recording screen') and 'Stop' in shown, shown)
    started = runs(r)
    target = started and Path(started[-1][-1])
    r.check('screencapture records video of the whole screen into Nuzky\'s own folder',
            len(started) == 1 and started[0][:2] == ['-x', '-v'] and not any(a.startswith('-l') for a in started[0])
            and target.parent.resolve() == (r.work / 'data/nuzky/recordings').resolve(), started)
    tile = r.s.run("const b = document.querySelector('[data-record-screen]'); return [b.getAttribute('aria-disabled'), b.title]")
    r.check('Record screen waits, saying where to stop the recording', tile == ['true', 'Stop the recording in the top bar first'], tile)
    time.sleep(1.2)
    r.shot('recording')

    count = len(assets(r))
    r.s.run(f"[...{INDICATOR}.querySelectorAll('button')].find((b) => b.textContent === 'Stop').click()")
    stopped = time.monotonic()
    added = wait(lambda: (a := assets(r)) and len(a) == count + 1 and a[-1], 20)
    took = round(time.monotonic() - stopped, 1)
    r.check('Stop ends the recording at once', took < 5, f'{took} s')
    r.check('Stop adds the recording to Media as a silent video', added and added['kind'] == 'video' and not added['hasAudio']
            and Path(added['path']).resolve() == target.resolve() and target.is_file(), added)
    r.check('the first recording gives the empty project its shape, and the toast says so', canvas(r) == [1920, 1080]
            and r.s.run("return document.body.textContent.includes('is in Media, and the project has its shape')"), canvas(r))
    r.check('it is named after what it showed', added and added['name'].strip() != '', added and added['name'])
    r.check('the top bar no longer shows a recording', wait(lambda: not r.s.run(f'return !!{INDICATOR}'), 5))
    r.check('nothing is placed on the timeline', all(not t['clips'] for t in r.state()['tracks']), r.state()['tracks'])
    time.sleep(0.5)
    r.shot('added')
    small_window(r, 'added-1024')
    r.key('z', ctrlKey=True)
    r.check('one undo takes it out of Media and the shape back', wait(lambda: len(assets(r)) == count and canvas(r) == [1080, 1920], 5),
            [[a['name'] for a in assets(r)], canvas(r)])

    # A format picked in Ratio, also the one the project has, stays.
    r.s.run("[...document.querySelectorAll('button')].find((b) => b.title === 'Canvas ratio').click()")
    wait(lambda: r.s.run("const i = [...document.querySelectorAll('[role=menuitemradio]')].find((b) => b.textContent.startsWith('9:16')); i?.click(); return !!i"), 5)
    open_menu(r)
    choose(r, 0)
    r.s.run(f"[...{INDICATOR}.querySelectorAll('button')].find((b) => b.textContent === 'Stop').click()")
    r.check('a format the user picked stays', wait(lambda: len(assets(r)) == count + 1, 20) and canvas(r) == [1080, 1920], canvas(r))
    r.key('z', ctrlKey=True)
    wait(lambda: len(assets(r)) == count, 5)

    # A window, then Discard: nothing is added and the file is gone.
    items = open_menu(r)
    windows = items[2:] if items and len(items) > 2 else []
    if MACOS and r.check('the menu lists at least one window to record', windows, items):
        shown = choose(r, 2)
        args = runs(r)[-1]
        r.check('a window is recorded by its id', shown and any(a.startswith('-l') and a[2:].isdigit() for a in args), [shown, args])
        r.check('the top bar names the window\'s app', shown and windows[0].split(' · ')[0] in shown, [shown, windows[0]])
        r.s.run(f"[...{INDICATOR}.querySelectorAll('button')].find((b) => b.textContent === 'Discard').click()")
        r.check('Discard stops it without adding anything', wait(lambda: not r.s.run(f'return !!{INDICATOR}'), 20)
                and len(assets(r)) == count, [a['name'] for a in assets(r)])
        r.check('and deletes what it recorded', wait(lambda: not Path(args[-1]).exists(), 5), recordings(r))

    # The system's own Stop in the menu bar ends screencapture; the recording lands in Media all the same.
    open_menu(r)
    choose(r, 0)
    (r.work / 'system-stop').touch()
    r.check('a recording the system ends by itself is added to Media', wait(lambda: len(assets(r)) == count + 1, 20)
            and not r.s.run(f'return !!{INDICATOR}'), [a['name'] for a in assets(r)])
    r.check('no error toast', not r.errors(), r.errors())

    # While the AI edits, the project refuses the recording the system ended: it stays, with Add and Discard, until added.
    (r.work / 'system-stop').unlink()
    open_menu(r)
    choose(r, 0)
    count = len(assets(r))
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Edit'})['run_id']
        wait(lambda: r.state()['aiRun'], 10)
        (r.work / 'system-stop').touch()
        kept = wait(lambda: r.s.run(f'return {INDICATOR}?.textContent ?? null') if 'not added' in (r.s.run(f'return {INDICATOR}?.textContent ?? ""') or '') else None, 20)
        path = Path(runs(r)[-1][-1])
        r.check('a recording refused while the AI edits stays, with Add', kept and 'Add' in kept and path.is_file()
                and len(assets(r)) == count, [kept, path.is_file()])
        r.shot('not-added')
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
        wait(lambda: not r.state()['aiRun'], 10)
    finally:
        bridge.close()
    r.s.run(f"[...{INDICATOR}.querySelectorAll('button')].find((b) => b.textContent === 'Add').click()")
    added = wait(lambda: (a := assets(r)) and len(a) == count + 1 and a[-1], 20)
    r.check('Add then puts it in Media', added and Path(added['path']).resolve() == path.resolve()
            and not r.s.run(f'return !!{INDICATOR}'), added)


def click_at(x, y):
    """Moves the computer's own pointer to a pixel of the desktop and clicks there, as a mouse does."""
    import ctypes
    user32 = ctypes.windll.user32
    before = user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
    user32.SetCursorPos(x - 1, y)
    # Windows hides the pointer until the mouse itself moves.
    user32.mouse_event(1, 1, 0, 0, 0)
    time.sleep(0.3)
    user32.mouse_event(2, 0, 0, 0, 0)
    time.sleep(0.08)
    user32.mouse_event(4, 0, 0, 0, 0)
    user32.SetThreadDpiAwarenessContext(ctypes.c_void_p(before))


def colour(video, at, x, y):
    """The colour just above and left of a place of a video's picture, in fractions of it, as the pointer covers the place."""
    crop = f'crop=2:2:iw*{x:.5f}-10:ih*{y:.5f}-10'
    out = subprocess.run(['ffmpeg', '-v', 'error', '-ss', f'{max(at, 0):.3f}', '-i', str(video), '-vf', crop, '-frames:v', '1',
                          '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], check=True, capture_output=True).stdout
    red, _, blue = out[:3]
    return 'red' if red > 180 > 80 > blue else 'blue' if blue > 180 > 80 > red else f'rgb{tuple(out[:3])}'


def open_target(r):
    told = r.work / 'target.json'
    told.unlink(missing_ok=True)
    process = subprocess.Popen([sys.executable, str(Path(__file__).with_name('click_target')), str(told), '200', '150', '800', '500'],
                               stdin=subprocess.PIPE, text=True)
    r.helpers.append(process)
    wait(told.exists, 20)
    time.sleep(1)
    return process


def clicked_recording(r, name, index):
    """Records what the menu lists at `index`, clicks the target twice and returns the asset and its pointer."""
    told, process = r.work / 'target.json', open_target(r)
    items = open_menu(r)
    at = index if index is not None else next((i for i, item in enumerate(items or []) if item.endswith('Click target')), None)
    if not r.check(f'{name}: the menu offers it', at is not None, items):
        return None
    r.shot(f'{name}-menu')
    count = len(assets(r))
    shown = choose(r, at)
    r.check(f'{name}: the top bar shows the recording', shown and shown.startswith('Recording'), shown)
    time.sleep(1.5)
    click_at(*json.loads(told.read_text()))
    time.sleep(1.5)
    process.stdin.write('move\n')
    process.stdin.flush()
    time.sleep(1)
    click_at(*json.loads(told.read_text()))
    time.sleep(1.5)
    r.shot(f'{name}-recording')
    r.s.run(f"[...{INDICATOR}.querySelectorAll('button')].find((b) => b.textContent === 'Stop').click()")
    asset = wait(lambda: (a := assets(r)) and len(a) == count + 1 and a[-1], 30)
    process.stdin.close()
    process.wait(10)
    if not r.check(f'{name}: Stop adds it to Media', asset and asset['kind'] == 'video', [asset, r.errors()]):
        return None
    pointer = json.loads(Path(asset['path'] + '.pointer.json').read_text())
    r.check(f'{name}: it kept both clicks and nothing else', len(pointer['clicks']) == 2, pointer['clicks'])
    for (at, x, y), (before, after) in zip(pointer['clicks'], (('red', 'blue'), ('blue', 'red'))):
        seen = [colour(asset['path'], at / 1e6 + offset, x, y) for offset in (-0.1, 0.25)]
        r.check(f'{name}: the picture changes where and when it was clicked', seen == [before, after], [at, x, y, seen])
    return asset, pointer


def record_clicks(r):
    window = clicked_recording(r, 'window', None)
    if window:
        asset, pointer = window
        r.check('the recording is named after the window', asset['name'].endswith('Click target'), asset['name'])
        r.s.run("[...document.querySelectorAll('button')].find((b) => b.ariaLabel?.startsWith('Add ') && b.title === 'Add at playhead').click()")
        zoomed = wait(lambda: any(t['text'] == 'Zoomed in on 2 clicks' for t in r.state()['toasts']), 20)
        r.check('on the timeline it zooms in on both clicks at once', zoomed and len(r.track()) == 1, r.state()['toasts'])
        r.shot('timeline')
        r.wait_saved()
        frame = r.work / 'zoomed.png'
        t = pointer['clicks'][0][0] / 1e6 - 0.1
        subprocess.run([str(CLI), 'frame', str(r.saved_project()), f'{t:.3f}', str(frame), '720'], env=r.env, check=True, capture_output=True)
        r.shots.append('zoomed.png')
        video = export(r, 'clicks.mp4')
        r.check('the video exports', video and Path(video).is_file(), str(video))
    clicked_recording(r, 'screen', 0)
    process = open_target(r)
    items = open_menu(r)
    choose(r, next(i for i, item in enumerate(items) if item.endswith('Click target')))
    count = len(assets(r))
    time.sleep(1)
    process.stdin.close()
    r.check('closing the recorded window ends the recording, which lands in Media', wait(lambda: len(assets(r)) == count + 1, 20)
            and not r.s.run(f'return !!{INDICATOR}'), r.errors())
    r.check('no error toast', not r.errors(), r.errors())


if WINDOWS:
    flow('screen_recording', 'Record screen records a window and the whole screen with their clicks, which land on the picture '
         'where and when they were made, and the clip zooms in on them', alone=True)(record_clicks)
else:
    flow('screen_recording', 'Record screen in Media records nothing until the user asks; the '
         'top bar shows it with Stop and Discard, Stop adds it to Media as one undo step, Discard leaves nothing, and a '
         'recording the system ends lands in Media', before=setup)(record_screen)
