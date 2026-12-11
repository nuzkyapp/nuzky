"""Relink missing media. A project cut from three videos and a song in one folder, whose folder is then renamed, opens
with every file missing: Media, Audio and the clips say so and the preview has no picture. A file of another kind or too
short is refused with the reason. Relink… on the first video, pressed with the keyboard, finds the other three in the
renamed folder and its subfolders, as one undo step: every clip, cut and trim stays, the preview shows the pictures again
and the export matches the one made before the rename."""
import json, shutil, subprocess, time as clock

from e2e.harness import export, ffprobe, flow, leave_editor, preview_crop, preview_rect, press, wait

PROJECT = 'return window.__nuzky.store.getState().snap.project'
MISSING = 'return window.__nuzky.store.getState().snap.missing ?? []'
EDIT = 'window.__nuzky.store.getState().edit(arguments[0])'
# The native file dialog cannot be driven, so it answers with the given path. Tauri's `invoke` cannot be replaced, so
# the answer comes from the fetch that carries the call to the app.
ANSWER_FILE_DIALOG = """const fetch = window.__realFetch ?? (window.__realFetch = window.fetch), picked = arguments[0];
window.fetch = (url, init) => decodeURIComponent(String(url)).includes('plugin:dialog|open')
  ? Promise.resolve(new Response(JSON.stringify(picked), {headers: {'Content-Type': 'application/json', 'Tauri-Response': 'ok'}}))
  : fetch(url, init);"""
RELINK_BUTTON = "document.querySelector(`[aria-label='Relink ${arguments[0]}']`)"
CHIPS = "return document.querySelectorAll(`[data-clip-id][aria-label$='file missing'] .text-warn`).length"
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => t.text)"
CLIP_MENU = """const c = document.querySelector(`[data-clip-id='${arguments[0]}']`), b = c.getBoundingClientRect();
c.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: b.left + 20, clientY: b.top + 20}));"""


def video(path, colour, seconds):
    path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', f'color=c={colour}:s=640x360:r=30:d={seconds}',
                    '-f', 'lavfi', '-i', f'sine=frequency=440:duration={seconds}', '-shortest', '-c:v', 'libx264',
                    '-pix_fmt', 'yuv420p', '-c:a', 'aac', str(path)], check=True)


def colour_of(rgb):
    """The one strong channel of a pixel, or none for black and mixed colours."""
    strong = [name for name, value in zip(('red', 'green', 'blue'), rgb[:3]) if value > 120]
    weak = [value for value in rgb[:3] if value < 90]
    return strong[0] if len(strong) == 1 and len(weak) == 2 else 'none'


def preview_colour(r, name):
    clock.sleep(1)
    r.shot(name)
    crop = preview_crop(r.work / f'{name}.png', preview_rect(r))
    return colour_of(crop.getpixel((crop.width // 2, crop.height // 2)))


def export_colours(path, times):
    """The colour in the middle of the exported picture at each time."""
    colours = []
    for t in times:
        raw = subprocess.run(['ffmpeg', '-v', 'error', '-ss', str(t), '-i', str(path), '-frames:v', '1', '-vf', 'crop=8:8',
                              '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], capture_output=True, check=True).stdout
        colours.append(colour_of(tuple(raw[96:99])))
    return colours


@flow('relink', 'Media missing after its folder was renamed shows as missing and relinks from one file: the rest is '
      'found in the renamed folder, clips, cuts and trims stay, one undo step, and the export matches the one before')
def relink_flow(r):
    trip = r.work / 'Trip'
    shutil.rmtree(trip, ignore_errors=True)
    shutil.rmtree(r.work / 'Trip 2024', ignore_errors=True)
    video(trip / 'a.mp4', 'red', 3)
    video(trip / 'b.mp4', 'green', 4)
    video(trip / 'day 2' / 'c.mp4', 'blue', 3)
    video(r.work / 'Elsewhere' / 'short.mp4', 'red', 1)
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'sine=frequency=220:duration=8', '-c:a', 'aac',
                    str(trip / 'song.m4a')], check=True)
    r.import_media(trip / 'a.mp4', trip / 'b.mp4', trip / 'day 2' / 'c.mp4', trip / 'song.m4a')
    for name in ('a.mp4', 'b.mp4', 'c.mp4'):
        r.add_clip(name)
    assets = {a['name']: a['id'] for a in r.s.run(PROJECT)['assets']}
    main = lambda: r.s.run(PROJECT)['tracks'][0]['clips']
    green = main()[1]
    r.s.call(EDIT, {'type': 'splitClip', 'clipId': green['id'], 'atUs': green['startUs'] + 2_000_000})
    wait(lambda: len(main()) == 4, 10)
    r.s.call(EDIT, {'type': 'deleteClips', 'clipIds': [main()[2]['id']]})
    wait(lambda: len(main()) == 3, 10)
    blue = main()[2]
    r.s.call(EDIT, {'type': 'trimClip', 'clipId': blue['id'], 'startUs': blue['startUs'], 'durationUs': 2_000_000,
                    'sourceInUs': 1_000_000})
    r.s.call(EDIT, {'type': 'addClip', 'assetId': assets['song.m4a'], 'startUs': 0, 'trackId': None})
    cut = wait(lambda: len(r.s.run(PROJECT)['tracks']) == 2 and [c['durationUs'] for c in main()] == [3_000_000, 2_000_000, 2_000_000], 10)
    if not r.check('three videos cut to 3, 2 and 2 s and a song are on the timeline', cut, r.s.run(PROJECT)['tracks']):
        return
    tracks = r.s.run(PROJECT)['tracks']
    times = [1.5, 4.0, 6.0]
    before = export(r, 'before.mp4')
    r.check('the export before the rename shows red, green and blue', export_colours(before, times) == ['red', 'green', 'blue'],
            export_colours(before, times))

    leave_editor(r)
    trip.rename(r.work / 'Trip 2024')
    moved = r.work / 'Trip 2024'
    r.s.run("window.__nuzky.openProject({path: arguments[0], name: 'Trip'})", str(r.saved_project()))
    gone = wait(lambda: r.s.run("return window.__nuzky.store.getState().view") == 'editor' and len(r.s.run(MISSING)) == 4, 20)
    r.check('reopened after the rename, all four files are missing', gone, r.s.run(MISSING))
    r.s.run('window.__nuzky.store.getState().setZoom(60); window.__nuzky.store.getState().select([])')
    r.s.run("document.querySelector('[data-tab=\"media\"]')?.click()")
    # A decoder the preview opened before the rename keeps reading the renamed file, so this looks where none was open.
    r.seek(6_000_000)
    r.check('the timeline marks every clip Missing', wait(lambda: r.s.run(CHIPS) == 4, 5), r.s.run(CHIPS))
    r.check('Media offers Relink… on each missing file', all(r.s.run(f'return !!{RELINK_BUTTON}', n) for n in assets), assets)
    r.check('the preview has no picture where the blue clip is', preview_colour(r, 'missing') == 'none')
    r.s.run(CLIP_MENU, r.s.run(PROJECT)['tracks'][0]['clips'][0]['id'])
    item = wait(lambda: r.s.run("return [...document.querySelectorAll('[role=menuitem]')].some((m) => m.textContent === 'Relink media…')"), 5)
    r.check('the menu of a missing clip has Relink media…', item)
    clock.sleep(0.5)
    r.shot('clip-menu')
    r.key('Escape')
    r.check('Esc closes the menu', wait(lambda: not r.s.run("return !!document.querySelector('[role=menuitem]')"), 5))
    r.s.run("document.querySelector('[data-tab=\"audio\"]')?.click()")
    r.check('Audio offers Relink… on the missing song', wait(lambda: r.s.run(f'return !!{RELINK_BUTTON}', 'song.m4a'), 5))
    clock.sleep(0.5)
    r.shot('audio-missing')
    r.check('and no menu is left open', not r.s.run("return document.querySelectorAll('[role=menu], [role=menuitem]').length"))
    r.s.run("document.querySelector('[data-tab=\"media\"]')?.click()")
    wait(lambda: r.s.run(f'return !!{RELINK_BUTTON}', 'a.mp4'), 5)

    r.s.run("window.__nuzky.store.setState({aiRun: 'AI edit'})")
    locked = wait(lambda: r.s.run(f'return {RELINK_BUTTON}.getAttribute("aria-disabled")', 'a.mp4') == 'true', 5)
    r.check('while the AI edits, Relink… is disabled with the reason', locked,
            r.s.run(f'return {RELINK_BUTTON}.title', 'a.mp4'))
    r.s.run("window.__nuzky.store.setState({aiRun: null})")

    project = r.s.run(PROJECT)
    r.s.run(ANSWER_FILE_DIALOG, str(r.work / 'Elsewhere' / 'short.mp4'))
    r.s.run(f'{RELINK_BUTTON}.click()', 'a.mp4')
    short = wait(lambda: any(t.startswith('short.mp4 is 1.0 s and the clips of a.mp4 need 3.0 s') for t in r.errors()), 10)
    r.check('a 1 s file for a 3 s clip is refused with both lengths', short, r.errors())
    r.s.run(ANSWER_FILE_DIALOG, str(moved / 'song.m4a'))
    r.s.run(f'{RELINK_BUTTON}.click()', 'a.mp4')
    kind = wait(lambda: any(t.startswith('song.m4a is a sound file and a.mp4 was a video') for t in r.errors()), 10)
    r.check('a sound file for a video is refused with the reason', kind, r.errors())
    r.shot('refused')
    r.check('and nothing changed', r.s.run(PROJECT) == project and len(r.s.run(MISSING)) == 4)
    r.s.run('window.__nuzky.store.setState({toasts: []})')

    r.s.run(ANSWER_FILE_DIALOG, str(moved / 'a.mp4'))
    r.s.run(f'{RELINK_BUTTON}.focus()', 'a.mp4')
    press('Return')
    found = wait(lambda: r.s.run(MISSING) == [], 20)
    r.check('Return on Relink… of a.mp4 relinks it and finds the other three in the renamed folder', found, r.s.run(MISSING))
    toasts = r.s.run(TOASTS)
    r.check('the toast says one was picked and three found', 'Relinked a.mp4 and found 3 more missing files there.' in toasts, toasts)
    relinked = r.s.run(PROJECT)
    r.check('every clip, cut and trim stays as it was', relinked['tracks'] == tracks, relinked['tracks'])
    paths = {a['name']: a['path'] for a in relinked['assets']}
    r.check('the media points into the renamed folder, c.mp4 in its subfolder',
            paths.get('c.mp4', '').endswith('Trip 2024/day 2/c.mp4') and all('Trip 2024' in p for p in paths.values()), paths)
    r.check('the timeline marks no clip Missing', wait(lambda: r.s.run(CHIPS) == 0, 5), r.s.run(CHIPS))
    r.check('the preview shows the blue clip again', wait(lambda: preview_colour(r, 'relinked') == 'blue', 15))
    saved = lambda: [a['path'] for a in json.loads(r.saved_project().read_text())['assets']]
    r.check('the saved project has the new places', wait(lambda: all('Trip 2024' in p for p in saved()), 10), saved())
    after = export(r, 'after.mp4')
    r.check('the export after relinking matches the one before', export_colours(after, times) == ['red', 'green', 'blue']
            and ffprobe(after) == ffprobe(before), [export_colours(after, times), ffprobe(after), ffprobe(before)])

    r.key('z', ctrlKey=True)
    r.check('one undo makes all four missing again', wait(lambda: len(r.s.run(MISSING)) == 4, 10), r.s.run(MISSING))
    r.key('z', ctrlKey=True, shiftKey=True)
    r.check('redo relinks them again', wait(lambda: r.s.run(MISSING) == [], 10), r.s.run(MISSING))
    r.check('nothing in the app failed', not r.errors(), r.errors())
