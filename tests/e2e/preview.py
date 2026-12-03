import subprocess, time

import numpy as np
from PIL import Image

from e2e.harness import CLI, flow, wait, webdriver

BUTTON = "document.querySelector(`section[aria-label=Preview] button[aria-label^='${arguments[0]}']`)"
LAYOUT = """const s = document.querySelector('section[aria-label=Preview]').getBoundingClientRect();
const c = document.querySelector('section[aria-label=Preview] canvas');
return {section: [s.left, s.top, s.width, s.height], window: [innerWidth, innerHeight], frame: [c.width, c.height]};"""
# Records what the app asks of its window instead of doing it: full screen would take over the screen of whoever
# runs the flows, and on macOS bring out the window the run keeps off every screen.
STUB = """const win = window.__nuzky.previewWindow;
window.__fullscreen = [];
win.isFullscreen = () => Promise.resolve(false);
win.setFullscreen = (on) => { window.__fullscreen.push(on); return Promise.resolve(); };"""
# A window already in full screen, answering only after a moment, as a real window may.
SLOW_FULL = """window.__fullscreen = [];
window.__nuzky.previewWindow.isFullscreen = () => new Promise((done) => setTimeout(() => done(true), 1000));"""
# Records what the preview tells the engine; the sound card's silence itself cannot be heard from a run.
SPY = """const api = window.__nuzky.api, send = api.setPreviewMuted;
window.__muted = [];
api.setPreviewMuted = (on) => { window.__muted.push(on); return send(on); };"""
FOCUS_IN_PREVIEW = "return document.activeElement?.matches('section[aria-label=Preview]')"
# The transport's three parts, left to right, and whether each fits in the bar beside the next.
TRANSPORT = """const bar = document.querySelector('section[aria-label=Preview] .bar'), b = bar.getBoundingClientRect();
const parts = [...bar.children].map((e) => e.getBoundingClientRect());
return {fits: parts.every((p, i) => p.left >= b.left && p.right <= (parts[i + 1]?.left ?? b.right)),
        parts: parts.map((p) => [Math.round(p.left), Math.round(p.right)]), bar: [b.left, b.right]};"""
# Notes every painted frame whose video is not the size its box gives it, as the frame that blinked in the middle of
# the screen before full screen filled it. A ResizeObserver made after the preview's runs after it, just before the paint.
STALE = """const c = document.querySelector('[data-preview-frame]'), box = c.parentElement.parentElement.parentElement.parentElement;
const p = window.__nuzky.store.getState().snap.project.canvas;
window.__stale = [];
window.__staleProbe?.disconnect();
window.__staleProbe = new ResizeObserver(() => {
  const b = box.getBoundingClientRect(), f = c.getBoundingClientRect();
  if (Math.abs(f.width - Math.min(b.width, b.height * p.width / p.height)) > 1) window.__stale.push([b.width, b.height, f.width, f.height].map(Math.round));
});
window.__staleProbe.observe(box);"""
# The video's place on screen, and the AI run's beside the transport.
RUN_LAYOUT = """const rect = (e) => e && (({left, top, right, bottom}) => [left, top, right, bottom].map(Math.round))(e.getBoundingClientRect());
const s = document.querySelector('section[aria-label=Preview]');
return {frame: rect(s.querySelector('[data-preview-frame]')), run: rect(s.querySelector('[role=status]')),
        transport: rect(s.querySelector('.bar.grid')), window: [innerWidth, innerHeight]};"""
SOUND = """const p = window.__nuzky.store.getState().snap.project;
return {muted: p.tracks[0].muted, volume: p.tracks[0].clips[0].content.volume};"""
CAPTION = {'type': 'addCaptions', 'segments': [{'startUs': 0, 'endUs': 6_000_000, 'text': 'Poslední dva', 'words': []}],
           'style': {'fontFamily': None, 'fontSize': 110, 'color': '#ffffff', 'bold': True, 'strokeWidth': 11,
                     'strokeColor': '#000000', 'background': None}}


def setup(r):
    video = r.work / 'tone.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=1080x1920:r=30:d=6', '-f', 'lavfi',
                    '-i', 'sine=f=440:d=6', '-shortest', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac',
                    str(video)], check=True)
    project = r.work / 'data/nuzky/projects/preview.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(video)], env=r.env, check=True, capture_output=True)


def glow(r, name):
    """The mean colour 40 px beside the full screen video halfway down it, and at the screen's four edges: 60 px in
    from the left and right, 3 px from the top and bottom in the middle."""
    image = np.asarray(Image.open(r.work / f'{name}.png').convert('RGB')).astype(int)
    at = r.s.run(RUN_LAYOUT)
    left, top, right, bottom = at['frame']
    scale = image.shape[1] / at['window'][0]
    width, height = at['window']

    def patch(x, y, rows=10):
        x, y = round(x * scale), round(y * scale)
        return image[y - rows:y + rows, x - 10:x + 10].reshape(-1, 3).mean(0).round().tolist()
    middle = (top + bottom) / 2
    return {'beside': [patch(left - 40, middle), patch(right + 40, middle)],
            'edges': [patch(60, middle), patch(width - 60, middle), patch(width / 2, 3, 2), patch(width / 2, height - 3, 2)]}


def layout(r):
    return r.s.run(LAYOUT, retries=3)


def pressed(r, label):
    return r.s.run(f'const b = {BUTTON}; return b && b.getAttribute("aria-pressed")', label)


def time_us(r):
    return r.s.run('return window.__nuzky.store.getState().timeUs')


@flow('preview', 'Mute silences the preview on this computer only: the picture plays on, the project keeps its sound '
      'and the choice outlives a restart. F or the button shows the preview over the whole screen in more pixels, and '
      'Esc brings the editor back', before=setup)
def preview(r):
    added = r.s.call('window.__nuzky.store.getState().edit(arguments[0])', CAPTION)
    r.check('a caption is on the video', added['ok'] and wait(lambda: len(r.state()['tracks']) == 2, 5), added)

    r.s.run(SPY)
    r.key('m')
    r.check('M mutes the preview: its button shows it and the engine is told',
            pressed(r, 'Unmute') == 'true' and r.s.run('return window.__muted') == [True], r.s.run('return window.__muted'))
    start = time_us(r)
    r.key(' ')
    moved = wait(lambda: time_us(r) > start + 1_000_000, 8)
    r.key(' ')
    r.check('muted, the preview still plays: the playhead moves on with the sound card', moved, [start, time_us(r)])
    sound = r.s.run(SOUND)
    r.check('the project keeps its sound: the track is not muted and the clip is at full volume',
            sound == {'muted': False, 'volume': 1}, sound)
    r.s.run('window.__oldPage = true; location.reload()')
    wait(lambda: r.s.run("const c = window.__nuzky; if (window.__oldPage || !c?.store.getState().snap) return false; "
                         "c.store.setState({view: 'editor'}); return true", retries=3), 30)
    r.check('after a restart the preview is still muted', wait(lambda: pressed(r, 'Unmute') == 'true', 10))
    r.s.run(SPY)
    r.s.run(BUTTON + '.click()', 'Unmute')
    r.check('clicking the button turns the sound back on',
            pressed(r, 'Mute') == 'false' and r.s.run('return window.__muted') == [False], r.s.run('return window.__muted'))

    normal = wait(lambda: (lambda l: l if l['frame'][1] > 100 else None)(layout(r)), 10) or layout(r)
    time.sleep(0.3)  # The button's colour fades for 120 ms.
    r.shot('editor')
    allowed = r.s.call("window.__TAURI_INTERNALS__.invoke('plugin:window|set_fullscreen', {label: 'main', value: false})")
    r.check('the app may take its window to full screen and back', allowed['ok'], allowed)
    r.s.run(STUB)
    r.s.run(STALE)
    r.key('f')
    full = wait(lambda: (lambda l: l if l['frame'][1] > normal['frame'][1] else None)(layout(r)), 10) or layout(r)
    r.check('F shows the preview over the whole window', full['section'] == [0, 0, *full['window']], full)
    r.check('the larger preview is drawn in more pixels, not stretched', full['frame'][1] > normal['frame'][1] * 1.4,
            [normal['frame'], full['frame']])
    r.check('the window is asked to go full screen', r.s.run('return window.__fullscreen') == [True])
    time.sleep(0.5)  # The glow fades in over 300 ms.
    r.shot('full-screen')
    sides = glow(r, 'full-screen')
    (left, right), edges = sides['beside'], sides['edges']
    r.check('beside the video a dim glow of its own edges lights the black: red from the red bar at its left edge, cyan '
            'from the cyan bar at its right edge, both far darker than the video, and it fades to black before the '
            "screen's edges", 15 < left[0] < 128 and left[0] > 2 * max(left[1:]) and min(right[1:]) > 15 and max(right) < 128
            and min(right[1:]) > 2 * right[0] and max(sum(edges, [])) <= 6, sides)
    r.key('Escape')
    back = wait(lambda: (lambda l: l if l['section'] == normal['section'] else None)(layout(r)), 5) or layout(r)
    r.check('Esc brings the editor back as it was and the window out of full screen',
            back['section'] == normal['section'] and r.s.run('return window.__fullscreen') == [True, False], back)
    r.check('going into full screen and back, no frame shows the video at the size it had before',
            r.s.run('window.__staleProbe.disconnect(); return window.__stale') == [], r.s.run('return window.__stale'))

    r.s.run(BUTTON + '.click()', 'Full screen')
    r.check('the button opens full screen too', wait(lambda: layout(r)['section'] == [0, 0, *normal['window']], 5), layout(r))
    r.s.run(BUTTON + '.click()', 'Exit full screen')
    r.check('and closes it', wait(lambda: layout(r)['section'] == normal['section'], 5), layout(r))

    r.s.run(SLOW_FULL)
    r.key('f')
    r.key('f')
    time.sleep(2.5)
    r.check('a window already in full screen stays in it, even after F pressed twice quickly',
            r.s.run('return window.__fullscreen') == [] and layout(r)['section'] == normal['section'],
            [r.s.run('return window.__fullscreen'), layout(r)])
    r.s.run(STUB)

    clip = r.track()[0]['id']
    r.focus_clip(clip)
    r.key('f')
    r.check('full screen takes the keyboard from the editor hidden behind it', wait(lambda: r.s.run(FOCUS_IN_PREVIEW), 5))
    r.key('Delete')
    time.sleep(0.3)
    alone = r.s.run(RUN_LAYOUT)
    r.s.run("window.__nuzky.store.setState({aiRun: 'Cutting pauses'})")
    run_bar = r.s.run("return document.querySelector('section[aria-label=Preview] [role=status]')?.textContent")
    r.check('an AI run shows what it does and its Stop in the full screen preview', 'Stop and edit' in (run_bar or ''), run_bar)
    time.sleep(0.2)
    run = r.s.run(RUN_LAYOUT)
    r.check('the run sits left of the transport, so the video keeps the size it has without it',
            run['frame'] == alone['frame'] and run['run'][2] <= run['transport'][0] and run['run'][1] >= run['transport'][1]
            and run['run'][3] <= run['transport'][3], [alone, run])
    r.shot('full-screen-ai-run')
    r.s.run("window.__nuzky.store.setState({aiRun: null})")
    r.key('Escape')
    r.check('Delete does not cut the clip selected on the hidden timeline, and Esc gives the keyboard back to that clip',
            wait(lambda: layout(r)['section'] == normal['section'], 5) and [c['id'] for c in r.track()][:1] == [clip]
            and r.s.run('return document.activeElement?.dataset.clipId') == clip, r.track())

    r.s.run("window.__nuzky.openSettings()")
    wait(lambda: r.s.run("return !!document.querySelector('[aria-modal=true]')"), 5)
    r.key('m')
    r.key('f')
    time.sleep(0.3)
    r.check('with a dialog open, M and F leave the preview alone',
            pressed(r, 'Mute') == 'false' and layout(r)['section'] == normal['section'], layout(r))
    r.s.run("window.__nuzky.settings.setState({open: false})")

    size = layout(r)['window']
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    if r.check('the window gets to 1024 x 640', wait(lambda: layout(r)['window'] == [1024, 640], 5)):
        narrow = wait(lambda: (lambda t: t if t['fits'] else None)(r.s.run(TRANSPORT)), 5) or r.s.run(TRANSPORT)
        time_width = narrow['parts'][0][1] - narrow['parts'][0][0]
        r.check('in the smallest window the transport shows the current time and every control it keeps without overlap',
                narrow['fits'] and time_width > 40, narrow)
        time.sleep(0.3)
        r.shot('small-window')
        r.key('f')
        r.s.run("window.__nuzky.store.setState({aiRun: 'Cutting pauses'})")
        time.sleep(0.3)
        small = r.s.run(RUN_LAYOUT)
        overlap = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]
        r.check('on a small screen the run and its Stop still show whole, clear of the transport and the video',
                small['run'] and small['run'][0] >= 0 and small['run'][2] <= small['window'][0]
                and not overlap(small['run'], small['transport']) and not overlap(small['run'], small['frame']), small)
        r.shot('small-full-screen-ai-run')
        r.s.run("window.__nuzky.store.setState({aiRun: null})")
        r.key('Escape')
        wait(lambda: layout(r)['window'] == [1024, 640] and layout(r)['section'][0] > 0, 5)
        webdriver('POST', r.s.path + '/window/rect', {'width': size[0], 'height': size[1]})
    r.check('no error toast', not r.errors(), r.errors())
