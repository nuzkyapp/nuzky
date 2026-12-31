import json
import subprocess
import time

from e2e.harness import CLI, FIXTURES, MACOS, changed_share, close_window, close_window_and_confirm, ffprobe, flow, wait, webdriver


@flow('export', 'Export refuses to overwrite, replaces only when asked, matches the rendered frame, offers the presets that fit '
      'a 16:9 video, and quitting mid-export cleans up')
def export(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    epoch = r.state()['epoch']
    target = r.work / 'existing.mp4'
    target.write_bytes(b'not a video')
    start_export = 'window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], arguments[3])'
    options = {'resolution': 720, 'fps': 30, 'quality': 'small'}
    refused = r.s.call(start_export, str(target), options, epoch, False)
    r.check('an existing file is not replaced without asking', not refused['ok'] and target.read_bytes() == b'not a video', refused)
    started = r.s.call(start_export, str(target), options, epoch, True)
    r.check('export starts once replacing is confirmed', started['ok'], started)
    job = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'export' and j['status'] != 'running'), None), 180)
    r.check('export finishes', job and job['status'] == 'done', job)
    duration, codecs = ffprobe(target)
    timeline = r.track()[0]['durationUs'] / 1e6
    r.check('the file has H.264 video and AAC sound', codecs == {'h264', 'aac'}, codecs)
    r.check('the file lasts as long as the timeline', abs(duration - timeline) < 0.1, [duration, timeline])
    # The preview renderer draws this frame from the saved project; the export must show the same picture.
    engine, exported = r.work / 'frame-engine.png', r.work / 'frame-export.png'
    subprocess.run([str(CLI), 'frame', str(r.saved_project()), '5', str(engine), '720'], env=r.env, check=True,
                   capture_output=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(target), '-vf', 'select=eq(n\\,150)', '-frames:v', '1',
                    '-update', '1', str(exported)], check=True)
    changed = changed_share(engine, exported)
    r.check('exported frame 150 (5 s at 30 fps) matches the rendered one', changed < 0.002, f'{changed:.3%} of pixels differ')
    r.check('no unfinished file is left', not list(r.work.glob('.nuzky-part-*')))
    youtube(r, start_export)
    # Closing the window during an export goes home first; closing it there asks, then removes the unfinished file.
    quit_target = r.work / 'quit.mp4'
    started = r.s.call(start_export, str(quit_target), {'resolution': 2160, 'fps': 60, 'quality': 'high'}, epoch, True)
    r.check('a long export runs into an unfinished file', started['ok'] and wait(lambda: list(r.work.glob('.nuzky-part-*')), 10))
    close_window()
    r.check('closing the window in the editor shows the projects and leaves the export running',
            wait(lambda: r.s.run('return window.__nuzky.store.getState().view') == 'home', 10)
            and r.s.run("return Object.values(window.__nuzky.store.getState().jobs).some((j) => j.kind === 'export' && j.status === 'running')"),
            r.s.run('return window.__nuzky.store.getState().jobs'))
    r.check('closing it on the home screen asks before quitting', close_window_and_confirm(r))
    gone = wait(lambda: not list(r.work.glob('.nuzky-part-*')) and not quit_target.exists(), 15)
    r.check('quitting removes the unfinished export', gone, [p.name for p in r.work.glob('.nuzky-part-*')])


DIALOG = "return (document.querySelector('[role=dialog]')?.textContent ?? '').replace(/\\s*·\\s*/g, ' · ')"
PRESETS = """return [...document.querySelectorAll('[role=menu][aria-label=Preset] [role=menuitemradio]')]
  .map((i) => ({text: i.textContent, disabled: i.getAttribute('aria-disabled') === 'true', reason: i.title}))"""
PICK = """[...document.querySelectorAll('[role=menu][aria-label=Preset] [role=menuitemradio]')]
  .find((i) => i.textContent.startsWith(arguments[0])).click()"""
PRESSED = """return document.querySelector(`[role=dialog] [aria-label='${arguments[0]}'] [aria-pressed=true]`)?.textContent"""


def open_presets(r):
    r.s.run("document.querySelector('[role=dialog] button[aria-haspopup=menu]').click()")
    return wait(lambda: r.s.run(PRESETS), 5)


def youtube(r, start_export):
    """A 16:9 video: the YouTube presets fit it, the others stay listed but cannot be picked, and YouTube 1080p sets
    its size and loudness and keeps the frame rate chosen in the dialog."""
    edited = r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080})")
    r.check('the canvas turns 16:9', edited['ok'] and wait(
        lambda: r.s.run('return window.__nuzky.store.getState().snap.project.canvas.width') == 1920, 10), edited)
    r.key('e', ctrlKey=True)
    r.check('Ctrl+E opens the export dialog', wait(lambda: r.s.run(DIALOG), 5))
    time.sleep(0.5)  # the dialog fades in over 200 ms
    items = open_presets(r)
    usable = [i['text'] for i in items if not i['disabled']]
    r.check('the preset menu offers Custom and the YouTube presets first, with their sizes',
            usable == ['Custom', 'YouTube 1080p1920 × 1080', 'YouTube 4K3840 × 2160'], usable)
    blocked = {i['text']: i['reason'] for i in items if i['disabled']}
    r.check('the presets for other formats are listed after them, disabled, each saying what it needs',
            [i['disabled'] for i in items] == [False] * 3 + [True] * 4
            and blocked.get('Reels & TikTokNeeds 9:16') == 'Reels & TikTok needs a 9:16 video. Switch Ratio under the preview to 9:16.'
            and 'Instagram feedNeeds 4:5' in blocked and 'SquareNeeds 1:1' in blocked and 'YouTube ShortsNeeds 9:16' in blocked,
            blocked)
    r.shot('export-presets-16x9')
    r.key('Escape')
    r.check('Esc closes the preset menu and keeps the dialog', wait(lambda: not r.s.run(PRESETS), 5) and r.s.run(DIALOG))
    open_presets(r)
    r.s.run(PICK, 'YouTube 1080p')
    # YouTube keeps the frame rate free: another one stays YouTube 1080p.
    r.s.run("[...document.querySelectorAll(\"[role=dialog] [aria-label='Frame rate'] button\")].find((b) => b.textContent === '25').click()")
    time.sleep(0.3)
    # .click() carries no pointer, as Enter on the button: the menu opens on the current preset, so Enter keeps it.
    open_presets(r)
    active = r.s.run("const m = document.querySelector('[role=menu][aria-label=Preset]');"
                     "return document.getElementById(m.getAttribute('aria-activedescendant'))?.textContent ?? null")
    r.check('the preset menu opened from the keyboard starts on the current preset', (active or '').startswith('YouTube 1080p'), active)
    r.key('Enter')
    r.check('Enter on the current preset keeps the chosen frame rate', wait(lambda: not r.s.run(PRESETS), 5)
            and r.s.run(PRESSED, 'Frame rate') == '25', r.s.run(PRESSED, 'Frame rate'))
    open_presets(r)
    r.s.run("document.querySelector('[data-scrim]').dispatchEvent(new PointerEvent('pointerdown', {bubbles: true}))")
    r.check('a click beside the menu closes only the menu', wait(lambda: not r.s.run(PRESETS), 5) and r.s.run(DIALOG))
    dialog = r.s.run(DIALOG)
    options = {'resolution': int(r.s.run(PRESSED, 'Resolution').rstrip('p').replace('4K', '2160')),
               'fps': int(r.s.run(PRESSED, 'Frame rate')), 'quality': 'recommended',
               'preset': json.loads(r.s.run("return localStorage.getItem('nuzky.export')"))['preset']}
    r.check('YouTube 1080p sets 1920x1080 with -14 LUFS and keeps 25 fps, ready to export',
            'YouTube 1080p' in dialog and '1920 × 1080' in dialog and 'Loudness up to −14 LUFS' in dialog
            and options == {'resolution': 1080, 'fps': 25, 'quality': 'recommended', 'preset': 'youtube_1080p'}
            and r.s.run(f"return {EXPORT}.getAttribute('aria-disabled') !== 'true'"), [options, dialog[:300]])
    r.shot('export-youtube-1080p')
    r.key('Escape')
    r.check('Esc then closes the dialog', wait(lambda: not r.s.run(DIALOG), 5))

    epoch = r.state()['epoch']
    reel = r.work / 'wide-reel.mp4'
    refused = r.s.call(start_export, str(reel), {'resolution': 1080, 'fps': 30, 'quality': 'small', 'preset': 'reels'}, epoch, True)
    r.check('the engine refuses Reels for a 16:9 video', not refused['ok'] and 'needs a 9:16 video' in refused['error']
            and not reel.exists(), refused)


def file_dialog(r):
    sheet = r.s.path + '/nuzky/sheet'
    toasts = "return document.querySelector('[aria-label=Notifications]').textContent"
    export = "[...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === 'Change…').click()"
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.key('e', ctrlKey=True)
    r.check('Ctrl+E opens the export dialog', wait(lambda: r.s.run(DIALOG), 5))
    time.sleep(0.5)  # the dialog fades in over 200 ms
    r.s.run(export)
    shown = wait(lambda: webdriver('GET', sheet), 5)
    time.sleep(4)  # longer than Nuzky waits for a dialog to show
    r.check('a save dialog macOS shows stays open', shown and shown['onScreen'] and webdriver('GET', sheet)
            and not r.s.run(toasts), [shown, r.s.run(toasts)])
    webdriver('POST', sheet + '/cancel')
    r.check('Cancel closes it and keeps the export dialog', wait(lambda: webdriver('GET', sheet) is None, 5) and r.s.run(DIALOG))
    # A dialog closed soon and opened again: the first one's check must leave the second alone. The first began
    # after `clicked` and before `first`, so its check runs between `clicked` + 3 s and `first` + 3 s; the second
    # begins after the Cancel at `first` + 0.6 s, so its own check runs after `first` + 3.6 s. The second is hidden
    # before the first check and must still be open after it.
    clicked = time.monotonic()
    r.s.run(export)
    r.check('Change… opens the folder dialog again', wait(lambda: webdriver('GET', sheet), 5))
    first = time.monotonic()
    time.sleep(0.6)
    webdriver('POST', sheet + '/cancel')
    wait(lambda: webdriver('GET', sheet) is None, 5)
    r.s.run(export)
    r.check('and once more right after Cancel', wait(lambda: (webdriver('GET', sheet) or {}).get('onScreen'), 5))
    time.sleep(0.8)  # AppKit orders the sheet in again until it has slid in
    webdriver('POST', sheet + '/hide')
    hid = time.monotonic() - clicked
    time.sleep(0.3)
    hidden = webdriver('GET', sheet)
    r.check('hidden, it still darkens the window but is off the screen', hidden and not hidden['onScreen'], hidden)
    time.sleep(max(0, first + 3.2 - time.monotonic()))
    still = webdriver('GET', sheet)
    seen = time.monotonic() - first
    r.check('the check of the closed dialog leaves the new one alone', hid < 2.9 and seen < 3.6 and still, [hid, seen])
    closed = wait(lambda: webdriver('GET', sheet) is None, 6)
    told = wait(lambda: "macOS didn't show the window for choosing a file. Quit Nuzky and open it again" in r.s.run(toasts), 5)
    r.check('Nuzky closes it within seconds and a toast says to reopen Nuzky', closed and told, r.s.run(toasts))
    r.check('the export dialog stays open and nothing is exported', r.s.run(DIALOG)
            and not any(j['kind'] == 'export' for j in r.state()['jobs']), r.state()['jobs'])
    r.shot('file-dialog-hidden')


if MACOS:
    flow('file_dialog', 'On macOS a file dialog macOS leaves off the screen, here Save to\'s Change… in the export dialog, closes '
         'within seconds and a toast says to reopen Nuzky, while one it shows stays open')(file_dialog)


EXPORT = "[...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent.trim() === 'Export')"
SET_NAME = """const i = document.getElementById('export-file-name');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, arguments[0]);
    i.dispatchEvent(new Event('input', {bubbles: true}));"""
CAPSULE = "return document.querySelector('header [data-export-capsule]')?.textContent ?? ''"
EXPORTS = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === 'export').map((j) => j.id)"


def press_export(r):
    """Presses Export in the open dialog and returns the id of the export the press added: the dialog forgets its job as
    soon as the export ends, which a short sound alone does between two polls."""
    before = r.s.run(EXPORTS)
    r.s.run(f'{EXPORT}.click()')
    return wait(lambda: next((i for i in r.s.run(EXPORTS) if i not in before), None), 15)


def start_export(r, path):
    """Exports from the open dialog to `path`, over a file already there, and returns the export's id."""
    save_as(r, path)
    r.s.run("document.querySelector('[role=dialog] [role=alert] input[type=checkbox]:not(:checked)')?.click()")
    wait(lambda: r.s.run(f"return {EXPORT}.getAttribute('aria-disabled') !== 'true'"), 5)
    return press_export(r)


def export_now(r, timeout=300):
    """Presses Export in the open dialog and returns the export's job once it ends."""
    job_id = press_export(r)
    return job_id and wait(lambda: (j := r.s.run('return window.__nuzky.store.getState().jobs[arguments[0]] ?? null', job_id))
                           and j['status'] != 'running' and j, timeout)


def save_as(r, path):
    """Points the open Export dialog at `path`: Save to its folder through Change…, File name its name without the extension."""
    r.s.run('window.__nuzky.answerNextFolder(arguments[0])', str(path.parent))
    r.s.run("[...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === 'Change…').click()")
    wait(lambda: r.s.run("return [...document.querySelectorAll('[role=dialog] [title]')].some((e) => e.title === arguments[0])", str(path.parent)), 5)
    r.s.run(SET_NAME, path.stem)
    time.sleep(0.4)  # what is already there is looked up once the name rests


def sound_of(path):
    """Interleaved 48 kHz stereo samples of a file's sound, as floats."""
    import array
    raw = subprocess.run(['ffmpeg', '-v', 'error', '-i', str(path), '-vn', '-ac', '2', '-ar', '48000', '-f', 'f32le', '-'],
                         capture_output=True, check=True).stdout
    return array.array('f', raw)
