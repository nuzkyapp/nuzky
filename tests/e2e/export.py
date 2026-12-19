import json
import subprocess
import time

from e2e.harness import CLI, FIXTURES, MACOS, changed_share, close_window, close_window_and_confirm, ffprobe, flow, wait, webdriver


@flow('export', 'Export refuses to overwrite, replaces only when asked, matches the rendered frame, offers the presets that fit '
      'a 16:9 video and writes YouTube 1080p, and quitting mid-export cleans up')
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
    """A 16:9 video: the YouTube presets fit it, the others stay listed but cannot be picked, and YouTube 1080p
    writes 1920x1080 at the frame rate chosen in the dialog with the sound at -14 LUFS."""
    edited = r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080})")
    r.check('the canvas turns 16:9', edited['ok'] and wait(
        lambda: r.s.run('return window.__nuzky.store.getState().snap.project.canvas.width') == 1920, 10), edited)
    r.key('e', ctrlKey=True)
    r.check('Ctrl+E opens the export dialog', wait(lambda: r.s.run(DIALOG), 5))
    time.sleep(0.5)  # the dialog fades in over 200 ms
    items = open_presets(r)
    usable = [i['text'] for i in items if not i['disabled']]
    r.check('the preset menu offers Custom and the YouTube presets first, with their sizes',
            usable == ['Custom', 'YouTube 1080p1920×1080', 'YouTube 4K3840×2160'], usable)
    blocked = {i['text']: i['reason'] for i in items if i['disabled']}
    r.check('the presets for other formats are listed after them, disabled, each saying what it needs',
            [i['disabled'] for i in items] == [False] * 3 + [True] * 4
            and blocked.get('Reels & TikTokNeeds 9:16') == 'Reels & TikTok needs a 9:16 video. Switch Ratio under the preview to 9:16.'
            and 'Instagram feedNeeds 4:5' in blocked and 'SquareNeeds 1:1' in blocked and 'YouTube ShortsNeeds 9:16' in blocked,
            blocked)
    time.sleep(0.3)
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
            'YouTube 1080p' in dialog and '1920 × 1080' in dialog and 'Loudness −14 LUFS' in dialog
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
    target = r.work / 'youtube.mp4'
    started = r.s.call(start_export, str(target), options, epoch, True)
    job = started['ok'] and wait(lambda: (j := r.s.run("return window.__nuzky.store.getState().jobs[arguments[0]] ?? null", started['value']))
                                 and j['status'] != 'running' and j, 300)
    r.check('the YouTube 1080p export finishes', job and job['status'] == 'done', [started, job])
    probe = json.loads(subprocess.run(['ffprobe', '-v', 'error', '-select_streams', 'v', '-show_entries',
                                       'stream=width,height,r_frame_rate,profile', '-of', 'json', str(target)],
                                      capture_output=True, text=True, check=True).stdout)['streams'][0]
    r.check('the file is 1920x1080 H.264 High at 25 fps', probe == {'width': 1920, 'height': 1080, 'profile': 'High',
                                                                    'r_frame_rate': '25/1'}, probe)
    log = subprocess.run(['ffmpeg', '-nostdin', '-hide_banner', '-i', str(target), '-vn', '-af', 'ebur128=peak=true', '-f', 'null', '-'],
                         capture_output=True, text=True).stderr
    summary = log[log.rfind('Summary:'):].split()
    lufs, peak = float(summary[summary.index('I:') + 1]), float(summary[summary.index('Peak:') + 1])
    r.check('the sound is levelled to -14 LUFS with true peak at most -1 dBTP', abs(lufs + 14) <= 1 and peak <= -1, [lufs, peak])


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
    told = wait(lambda: "macOS didn't show the window for choosing a file. Quit Nuzky, open it again" in r.s.run(toasts), 5)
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
EXPORTS = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === 'export').map((j) => j.id)"
CAPSULE = "return document.querySelector('header [data-export-capsule]')?.textContent ?? ''"
WAV_STREAM = 'stream=codec_name,sample_rate,channels,duration_ts:format=format_name'


def export_now(r, timeout=300):
    """Presses Export in the open dialog and returns the export's job once it ends. The job is the export the press
    added: the dialog forgets its job as soon as the export ends, which a short sound alone does between two polls."""
    before = r.s.run(EXPORTS)
    r.s.run(f'{EXPORT}.click()')
    job_id = wait(lambda: next((i for i in r.s.run(EXPORTS) if i not in before), None), 15)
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


@flow('export_audio', 'Audio in the export dialog saves the timeline\'s sound alone as a 24-bit 48 kHz WAV as long as the '
      'timeline, the same sound the video export has, with the cut, volumes, Match loudness and ducked music, or as an '
      'MP3 levelled for a podcast; a file already there is said before Export; with nothing heard it says why it cannot, and '
      'while it runs Ctrl+E opens the export capsule\'s popover, where Cancel stops it')
def export_audio(r):
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'music.mp3')
    r.add_clip('talk.mp4')
    talk = r.track()[0]
    edit = 'window.__nuzky.store.getState().edit(arguments[0])'
    for cmd in [{'type': 'updateClip', 'clipId': talk['id'], 'volume': 0.7, 'normalize': True},
                {'type': 'rippleDeleteRanges', 'ranges': [{'startUs': 2_000_000, 'endUs': 3_500_000}]}]:
        r.check(f"{cmd['type']} applies", r.s.call(edit, cmd)['ok'])
    length = sum(c['durationUs'] for c in r.track())
    music = r.s.run("return window.__nuzky.store.getState().snap.project.assets.find((a) => a.name === 'music.mp3').id")
    r.s.call(edit, {'type': 'addClip', 'assetId': music, 'startUs': 0, 'trackId': None})
    song = wait(lambda: next((c for t in r.state()['tracks'] for c in t['clips'] if c['assetId'] == music), None), 10)
    for cmd in [{'type': 'trimClip', 'clipId': song['id'], 'startUs': 0, 'durationUs': length, 'sourceInUs': None},
                {'type': 'updateClip', 'clipId': song['id'], 'volume': 0.5, 'duckDb': 12}]:
        r.check(f"music {cmd['type']} applies", r.s.call(edit, cmd)['ok'])
    duration = r.s.run('return window.__nuzky.store.getState().snap.project.tracks'
                       '.flatMap((t) => t.clips).reduce((end, c) => Math.max(end, c.startUs + c.durationUs), 0)')
    r.check('the timeline is the cut talk with the music under it', duration == length, [duration, length])

    r.key('e', ctrlKey=True)
    r.check('Ctrl+E opens the export dialog', wait(lambda: r.s.run(DIALOG), 5))
    time.sleep(0.5)  # the dialog fades in over 200 ms
    r.s.run("document.querySelector('[role=dialog] [data-seg=audio]').click()")
    dialog = wait(lambda: 'Export audio' in (d := r.s.run(DIALOG)) and d, 5)
    r.check('Audio says it writes a 24-bit 48 kHz WAV of the timeline\'s length, without the video\'s settings',
            dialog and 'WAV · 24-bit · 48 kHz stereo' in dialog and 'Resolution' not in dialog and 'Preset' not in dialog
            and r.s.run(f"return {EXPORT}.getAttribute('aria-disabled')") != 'true', dialog)
    time.sleep(0.3)
    r.shot('export-audio-dialog')

    target = r.work / 'talk sound.wav'
    save_as(r, target)
    r.s.run(f'{EXPORT}.click()')
    r.check('starting the export closes the dialog', wait(lambda: not r.s.run(DIALOG), 10))
    job = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'export' and j['status'] != 'running'), None), 180)
    r.check('the audio export finishes', job and job['status'] == 'done' and target.exists(), job)
    time.sleep(0.4)
    r.shot('export-audio-done')
    probe = json.loads(subprocess.run(['ffprobe', '-v', 'error', '-show_entries', WAV_STREAM, '-of', 'json', str(target)],
                                      capture_output=True, text=True, check=True).stdout)
    samples = duration * 48_000 // 1_000_000
    r.check('the file is a WAV of 24-bit PCM, 48 kHz stereo, exactly as many samples as the timeline lasts',
            probe['format']['format_name'] == 'wav' and probe['streams'] == [
                {'codec_name': 'pcm_s24le', 'sample_rate': '48000', 'channels': 2, 'duration_ts': samples}],
            [probe, samples])

    # An MP3 for a podcast: the format and the loudness are picked in the dialog and remembered.
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)
    r.s.run("document.querySelector('[role=dialog] [data-seg=audio]').click()")
    wait(lambda: 'Export audio' in r.s.run(DIALOG), 5)
    r.s.run("document.querySelector('[role=dialog] [aria-label=Format] [data-seg=mp3]').click()")
    r.s.run("document.querySelector('[role=dialog] [aria-label=Loudness] [data-seg=podcast]').click()")
    picked = wait(lambda: 'MP3 · 192 kbps · 48 kHz stereo' in (d := r.s.run(DIALOG)) and d, 5)
    time.sleep(0.3)
    r.shot('export-audio-mp3-podcast')
    podcast = r.work / 'talk podcast.mp3'
    save_as(r, podcast)
    job = export_now(r, 180)
    codecs = job and job['status'] == 'done' and ffprobe(podcast)[1]
    log = subprocess.run(['ffmpeg', '-nostdin', '-hide_banner', '-i', str(podcast), '-af', 'ebur128=peak=true', '-f', 'null', '-'],
                         capture_output=True, text=True).stderr
    summary = log[log.rfind('Summary:'):].split()
    lufs, peak = float(summary[summary.index('I:') + 1]), float(summary[summary.index('Peak:') + 1])
    remembered = json.loads(r.s.run("return localStorage.getItem('nuzky.export.audio')") or '{}')
    r.check('MP3 with Podcast writes an MP3 at -16 LUFS with true peak at most -1 dBTP, and the choice is remembered',
            picked and codecs == {'mp3'} and abs(lufs + 16) <= 0.5 and peak <= -1
            and remembered == {'format': 'mp3', 'loudness': 'podcast'}, [job, codecs, lufs, peak, remembered])

    # A file already at the name is said before Export, which waits until replacing it is allowed; another format is
    # another file, and the notice goes.
    taken = r.work / 'taken.mp3'
    taken.write_bytes(b'kept')
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)
    r.s.run("document.querySelector('[role=dialog] [data-seg=audio]').click()")
    wait(lambda: 'Export audio' in r.s.run(DIALOG), 5)
    save_as(r, taken)
    asked = wait(lambda: 'taken.mp3 is already in' in r.s.run(DIALOG), 5)
    held = r.s.run(f"return {EXPORT}.getAttribute('aria-disabled') === 'true' && {EXPORT}.title") == 'Rename the file or allow replacing'
    r.s.run("document.querySelector('[role=dialog] [aria-label=Format] [data-seg=wav]').click()")
    fresh = wait(lambda: 'already in' not in (d := r.s.run(DIALOG)) and 'WAV · 24-bit' in d
                 and r.s.run(f"return {EXPORT}.getAttribute('aria-disabled') !== 'true'"), 5)
    r.check('a file already there is named before Export, which waits; another format drops the notice and allows Export',
            asked and held and fresh and taken.read_bytes() == b'kept', r.s.run(DIALOG))
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)

    # Allowing the replace writes the video over the file there.
    clash = r.work / 'clash.mp4'
    clash.write_bytes(b'a video kept here')
    r.s.run("localStorage.setItem('nuzky.export', JSON.stringify({resolution: 720, quality: 'small'}))")
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)
    save_as(r, clash)
    asked = wait(lambda: 'clash.mp4 is already in' in r.s.run(DIALOG), 5)
    r.s.run("document.querySelector('[role=dialog] [role=alert] input[type=checkbox]').click()")
    allowed = wait(lambda: r.s.run(f"return {EXPORT}.getAttribute('aria-disabled') !== 'true'"), 5)
    job = export_now(r, 300)
    replaced = job and job['status'] == 'done' and ffprobe(clash)[1]
    r.check('Replace the existing file, then Export, writes the video over it',
            asked and allowed and replaced == {'h264', 'aac'}, [asked, allowed, job, replaced])

    # The video export of the same timeline carries the same sound, in AAC.
    video = r.work / 'talk.mp4'
    started = r.s.call('window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], arguments[3])', str(video),
                       {'resolution': 720, 'fps': 30, 'quality': 'small'}, r.state()['epoch'], True)
    job = started['ok'] and wait(lambda: (j := r.s.run("return window.__nuzky.store.getState().jobs[arguments[0]] ?? null",
                                                        started['value'])) and j['status'] != 'running' and j, 180)
    r.check('the video export finishes', job and job['status'] == 'done', [started, job])
    wav, aac = sound_of(target), sound_of(video)
    n = min(len(wav), len(aac))
    dot = sum(a * b for a, b in zip(wav[:n], aac[:n]))
    norm = (sum(a * a for a in wav[:n]) * sum(b * b for b in aac[:n])) ** 0.5
    loud = max(abs(v) for v in wav)
    r.check('the WAV is the sound of the video export, sample for sample', norm > 0 and dot / norm > 0.99 and loud > 0.05,
            [dot / norm if norm else None, loud, len(wav), len(aac)])

    # Nothing heard: every track muted.
    tracks = [t['id'] for t in r.state()['tracks'] if t['kind'] != 'text']
    for track in tracks:
        r.s.call(edit, {'type': 'updateTrack', 'trackId': track, 'muted': True})
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)
    r.s.run("document.querySelector('[role=dialog] [data-seg=audio]').click()")
    reason = 'Nothing on the timeline makes a sound. Unmute a track or add a clip with sound.'
    r.check('with every track muted Audio says why and Export is disabled with that reason',
            wait(lambda: reason in r.s.run(DIALOG), 5)
            and r.s.run(f"const b = {EXPORT}; return b.getAttribute('aria-disabled') === 'true' && b.title") == reason,
            r.s.run(DIALOG))
    time.sleep(0.3)
    r.shot('export-audio-nothing-heard')
    r.key('Escape')
    wait(lambda: not r.s.run(DIALOG), 5)
    for track in tracks:
        r.s.call(edit, {'type': 'updateTrack', 'trackId': track, 'muted': False})

    # Preparing the sound of an hour-long file takes long enough to close the dialog while it runs and come back to it.
    r.import_media(FIXTURES / 'hour.m4a')
    hour = r.s.run("return window.__nuzky.store.getState().snap.project.assets.find((a) => a.name === 'hour.m4a').id")
    r.s.call(edit, {'type': 'addClip', 'assetId': hour, 'startUs': 0, 'trackId': None})
    r.key('e', ctrlKey=True)
    wait(lambda: r.s.run(DIALOG), 5)
    time.sleep(0.5)
    r.s.run("document.querySelector('[role=dialog] [data-seg=audio]').click()")
    long = r.work / 'hour.wav'
    save_as(r, long)
    r.s.run(f'{EXPORT}.click()')
    running = wait(lambda: 'Exporting' in r.s.run(CAPSULE), 30)
    job_id = r.s.run('return window.__nuzky.store.getState().exportJobId')
    closed = not r.s.run(DIALOG)
    r.key('e', ctrlKey=True)
    back = wait(lambda: 'hour.wav' in (d := r.s.run(DIALOG)) and 'Cancel' in d and d, 5)
    r.check('the export runs in the top bar, and Ctrl+E opens its popover with the audio file and its progress',
            running and closed and back, [r.s.run(CAPSULE), r.s.run(DIALOG)])
    time.sleep(0.3)
    r.shot('export-audio-running')
    r.s.run("[...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent === 'Cancel').click()")
    job = wait(lambda: (j := r.s.run('return window.__nuzky.store.getState().jobs[arguments[0]] ?? null', job_id))
               and j['status'] != 'running' and j, 30)
    r.check('Cancel stops it and leaves no file', job and job['status'] == 'cancelled' and not long.exists()
            and not list(r.work.glob('.nuzky-part-*')), job)
