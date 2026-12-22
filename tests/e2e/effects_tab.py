"""The Effects tab and looping animations: every tile is the user's own clip with the effect, drawn by the engine as the
export draws it, and plays while pointed at. A look goes on the whole clip and off again, a hit on the moment at the
playhead, a loop on a video, a picture and a text; each is one undo step, and none of it holds up the page."""
import json, time

from e2e.caption_style_tiles import CLICK, INSPECTOR, LIBRARY, OUT, OVER, differs, image, picture, shot, spread, window
from e2e.harness import FIXTURES, ROOT, export, flow, wait
from e2e.karaoke import export_frame, frame_at
from e2e.smooth_playback import RECORD, STOP

VIDEO = ROOT / 'assets/sample/spotlight-effect.mp4'
PROJECT = 'return window.__nuzky.store.getState().snap.project'
UNDO = 'window.__nuzky.store.getState().undo()'
TILES = """return [...document.querySelectorAll(arguments[0] + ' button[aria-pressed]:not([data-seg])')].map((b) => {
  const img = b.querySelector('img[data-tile-at]');
  return {label: b.textContent.trim(), drawn: !!(img && img.complete && img.naturalWidth), selected: b.getAttribute('aria-pressed') === 'true',
          disabled: b.getAttribute('aria-disabled') === 'true', title: b.title}; });"""
TAB = "[...document.querySelectorAll(arguments[0] + ' [role=tab]')].find((t) => t.textContent.trim() === arguments[1])?.click()"
SLOT = """const b = [...document.querySelectorAll(arguments[0] + ' [data-seg]')].find((b) => b.textContent.trim().startsWith(arguments[1]));
b?.click(); return !!b;"""
LOOKS = ['VHS', 'Glow', 'Old film', 'RGB split', 'Focus', 'Film grain', 'Mirror', 'Comic', 'Fisheye', 'Glitch', 'Shake',
         'Pixelate', 'Blur', 'Zoom blur']
ON = "return [...document.querySelectorAll(arguments[0] + ' [data-effects-on] button')].map((b) => b.textContent.trim())"
OFF = "document.querySelector(`${arguments[0]} [data-effects-on] button[aria-label='Remove ${arguments[1]}']`).click()"
HITS = ['Flash', 'Punch in', 'Light leak', 'Shake', 'Glitch', 'Zoom blur']
LOOPS = ['Pulse', 'Bounce', 'Float', 'Sway', 'Shake', 'Jelly', 'Blink', 'Spin']


def project(r):
    return r.s.run(PROJECT, retries=3)


def main_clip(r):
    return project(r)['tracks'][0]['clips'][0]


def tiles(r, place):
    return r.s.run(TILES, place) or []


def drawn(r, place, least):
    shown = [t for t in tiles(r, place) if t['label'] != 'None']
    return len(shown) >= least and all(t['drawn'] for t in shown) and shown


def played(r, from_us, seconds):
    """How the preview plays from `from_us`: the share of the video's frames it painted, and the page's longest frame."""
    r.seek(from_us)
    time.sleep(0.6)
    r.s.run(RECORD)
    r.s.run('window.__nuzky.store.getState().togglePlay()')
    time.sleep(seconds)
    r.s.run('window.__nuzky.store.getState().togglePlay()')
    data = json.loads(r.s.run(STOP))
    # The first frames wait for the sound to start.
    index = [round(us * 30 / 1e6) for _, us in data['paints']][10:]
    ticks = data['ticks']
    return len(set(index)) / (max(index) - min(index) + 1), max(b - a for a, b in zip(ticks, ticks[1:])), len(index)


@flow('effects-tab', 'The Effects tab draws every look on the clip under the playhead and every hit at the playhead with the '
      'engine; a tile is the frame the export draws and plays while pointed at; a look goes on and off and a hit is added '
      'as one undo step each; loops go on a video and a text, repeat in their tiles and are changed and removed; tiles never '
      'hold up the page or the playing preview')
def effects_tab(r):
    window(r, 1440, 900)
    r.s.run(TAB, LIBRARY, 'Effects')
    r.check('without a clip the tab says what to do', wait(lambda: 'No clips yet' in r.s.run('return document.body.innerText'), 5))
    shot(r, 'effects-empty')

    r.import_media(VIDEO, FIXTURES / 'talk.mp4')
    r.add_clip(VIDEO.name)
    clip = main_clip(r)
    cover = {'x': 0, 'y': 0, 'scale': 3.17, 'rotation': 0, 'opacity': 1}
    r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], transform: arguments[1]})", clip['id'], cover)
    r.seek(2_000_000)
    opened = time.time()
    shown = wait(lambda: drawn(r, LIBRARY, len(LOOKS)), 40, 0.1)
    print(f'  {len(LOOKS)} tiles drawn {time.time() - opened:.2f} s after the clip and the playhead were set', flush=True)
    r.check('every look has a picture', shown and [t['label'] for t in shown] == LOOKS, tiles(r, LIBRARY))
    crisp = picture(r, LIBRARY, 'VHS')
    r.check('the pictures are drawn at least twice as wide as they show', crisp['size'][0] >= 2 * crisp['box'][0] - 16, crisp)
    time.sleep(1.5)
    base = {n: picture(r, LIBRARY, n) for n in ('VHS', 'Mirror', 'Pixelate')}
    r.check('its picture is the user\'s video', spread(image(base['Mirror']['url'])) > 25)
    r.check('two looks draw it differently', differs(image(base['VHS']['url']), image(base['Mirror']['url'])) > 0.1)
    shot(r, 'effects-tab')
    window(r, 1024, 640)
    shot(r, 'effects-tab-1024')
    window(r, 1440, 900)

    # Playing its tile.
    r.s.run(OVER, LIBRARY, 'VHS')
    pointed = time.time()
    playing = wait(lambda: (p := picture(r, LIBRARY, 'VHS')) and p['motion'] and p, 15, 0.05)
    print(f'  VHS plays {time.time() - pointed:.2f} s after the pointer came', flush=True)
    if r.check('pointed at, a look\'s tile plays frames of the engine', playing and playing['motion']['frames'] >= 20, playing and playing['motion']):
        strip = image(playing['motion']['url'])
        w = strip.width // playing['motion']['frames']
        r.check('its frames move', differs(strip.crop((0, 0, w, strip.height)), strip.crop((w * 9, 0, w * 10, strip.height)), 12) > 0.005)
        shot(r, 'effects-tile-playing')
    r.s.run(OUT, LIBRARY, 'VHS')

    # The preview plays as smoothly while tiles nobody pointed at before are drawn, one after another, as without them.
    r.s.run('''document.querySelector('button[aria-label^="Mute the preview"]')?.click()''')
    alone, beside, motions = [], [], 0
    for i in range(5):
        start = 4_000_000 + i * 5_000_000
        alone.append(played(r, start, 3))
        r.seek(start)
        time.sleep(1.2)
        r.s.run(OVER, LIBRARY, LOOKS[i * 2])
        beside.append(played(r, start, 3))
        motions += bool(picture(r, LIBRARY, LOOKS[i * 2])['motion'])
        r.s.run(OUT, LIBRARY, LOOKS[i * 2])
    middle = lambda runs, k: sorted(run[k] for run in runs)[len(runs) // 2]
    for name, runs in (('alone', alone), ('with a tile drawn', beside)):
        print(f'  playing {name}: painted {[f"{run[0]:.1%}" for run in runs]} of the frames, longest page frame '
              f'{[round(run[1]) for run in runs]} ms, {sum(run[2] for run in runs)} frames', flush=True)
    r.check('the tiles were drawn while it played', motions == 5, motions)
    r.check('drawing tiles costs the playing preview no more than a frame in fifty', middle(beside, 0) > middle(alone, 0) - 0.02
            and middle(beside, 1) < 60, {'alone': alone, 'beside': beside})

    # A look on and off, one step each.
    r.seek(2_000_000)
    time.sleep(1.5)
    mirror = wait(lambda: (p := picture(r, LIBRARY, 'Mirror')) and p['url'] and p, 10)
    other = picture(r, LIBRARY, 'Pixelate')
    r.s.run(CLICK, LIBRARY, 'Mirror')
    r.check('a click puts the look on the clip with its default settings', wait(lambda: main_clip(r).get('effects') == [
        {'plugin': 'nuzky', 'effect': 'mirror', 'name': 'Mirror', 'version': '1', 'params': {'beside': True, 'position': 0.5}}], 5), main_clip(r).get('effects'))
    r.check('its tile is marked', wait(lambda: any(t['label'] == 'Mirror' and t['selected'] for t in tiles(r, LIBRARY)), 5))
    r.check('the inspector shows its settings', wait(lambda: r.s.run(f"return !!document.querySelector(`{INSPECTOR} [data-effect='nuzky/mirror']`)"), 5))
    r.check('in view', wait(lambda: r.s.run(f"""const e = document.querySelector(`{INSPECTOR} [data-effect='nuzky/mirror']`)?.getBoundingClientRect();
        const pane = document.querySelector('{INSPECTOR}').getBoundingClientRect(); return !!e && e.bottom <= pane.bottom + 1"""), 5))
    shot(r, 'effects-look-on')
    video = export(r, 'mirror.mp4')
    from PIL import Image
    n, at = frame_at(mirror['at'])
    frame = Image.open(export_frame(r, video, n, 'mirror-export')).convert('RGB')
    tile = image(mirror['url'])
    scaled = frame.resize(tile.size, Image.LANCZOS)
    same, against = differs(tile, scaled), differs(image(other['url']), scaled)
    r.check('the tile is the frame the export draws', same < 0.01 and same < against / 4, {'tile': same, 'another look': against})
    r.s.run(UNDO)
    r.check('one undo takes it off', wait(lambda: not main_clip(r).get('effects'), 5), main_clip(r).get('effects'))
    r.s.run(CLICK, LIBRARY, 'VHS')
    wait(lambda: len(main_clip(r).get('effects') or []) == 1, 5)
    r.s.run(CLICK, LIBRARY, 'VHS')
    r.check('a click on the marked tile takes it off', wait(lambda: not main_clip(r).get('effects'), 5), main_clip(r).get('effects'))
    for i, look in enumerate(['VHS', 'Glow', 'Focus', 'Fisheye']):
        r.s.run(CLICK, LIBRARY, look)
        wait(lambda: len(main_clip(r).get('effects') or []) == i + 1, 5)
    full = next(t for t in tiles(r, LIBRARY) if t['label'] == 'Comic')
    r.check('a clip with four effects takes no fifth and the tile says why', full['disabled'] and 'at most 4' in full['title'], full)
    r.check('the row over the tiles names what is on', wait(lambda: r.s.run(ON, LIBRARY) == ['VHS', 'Glow', 'Focus', 'Fisheye'], 5), r.s.run(ON, LIBRARY))
    shot(r, 'effects-four-on')
    r.s.run(f"const b = document.querySelector(`{LIBRARY} [data-effects-on] button[aria-label='Remove VHS']`); b.click(); b.click()")
    time.sleep(1)
    r.check('a double click on a cross takes off that effect alone', r.s.run(ON, LIBRARY) == ['Glow', 'Focus', 'Fisheye'], r.s.run(ON, LIBRARY))
    for look in ('Glow', 'Fisheye', 'Focus'):
        r.s.run(OFF, LIBRARY, look)
        r.check(f'its cross takes {look} off', wait(lambda: look not in r.s.run(ON, LIBRARY), 5), r.s.run(ON, LIBRARY))

    # A hit at the playhead.
    r.s.run(SLOT, LIBRARY, 'At the playhead')
    shown = wait(lambda: (t := drawn(r, LIBRARY, len(HITS))) and [x['label'] for x in t] == HITS and t, 30, 0.1)
    r.check('every hit has a picture', shown, tiles(r, LIBRARY))
    shot(r, 'effects-hits')
    r.s.run(CLICK, LIBRARY, 'Flash')
    layers = lambda: [c for t in project(r)['tracks'] for c in t['clips'] if c['content']['type'] == 'adjustment']
    hit = wait(layers, 5)
    r.check('Flash is a layer of half a second at the playhead', hit and (hit[0]['startUs'], hit[0]['durationUs']) == (2_000_000, 500_000)
            and hit[0]['effects'][0]['effect'] == 'flash', hit)
    r.check('the hit goes by its effect in the inspector', wait(lambda: r.s.run(f"return document.querySelector('{INSPECTOR}').innerText").startswith('Flash'), 5))
    r.seek(2_060_000)
    time.sleep(1)
    shot(r, 'effects-hit')
    r.s.run(SLOT, LIBRARY, 'Whole clip')
    r.check('with the hit selected, Whole clip still works on the video', wait(lambda: VIDEO.name in r.s.run(f"return document.querySelector('{LIBRARY} [data-effects-on]')?.innerText ?? ''"), 5))
    r.s.run(SLOT, LIBRARY, 'At the playhead')
    r.s.run(UNDO)
    r.check('one undo takes the hit away', wait(lambda: not layers(), 5), layers())

    # Under the AI lock nothing can be added.
    r.s.run("window.__nuzky.store.setState({aiRun: 'test', lockShown: true})")
    r.check('under the AI lock the tiles are off and say why', wait(lambda: (t := tiles(r, LIBRARY)) and all(x['disabled'] for x in t), 5), tiles(r, LIBRARY)[:2])
    shot(r, 'effects-locked')
    r.check('the switch still works then', r.s.run(SLOT, LIBRARY, 'Whole clip') and wait(lambda: any(t['label'] == 'VHS' for t in tiles(r, LIBRARY)), 5))
    r.s.run('window.__nuzky.store.setState({aiRun: null, lockShown: false})')

    # Loops on the video.
    r.focus_clip(clip['id'])
    r.s.run(TAB, INSPECTOR, 'Animation')
    r.check('the Animation tab has a Loop slot', wait(lambda: r.s.run(SLOT, INSPECTOR, 'Loop'), 5))
    shown = wait(lambda: (t := drawn(r, INSPECTOR, len(LOOPS))) and [x['label'] for x in t] == LOOPS and t, 30, 0.1)
    r.check('every loop has a picture', shown, tiles(r, INSPECTOR))
    shot(r, 'loops-video')
    r.s.run(CLICK, INSPECTOR, 'Sway')
    r.check('a click puts the loop on the clip', wait(lambda: main_clip(r).get('animLoop') == {'kind': 'sway', 'durationUs': 2_000_000}, 5), main_clip(r).get('animLoop'))
    r.s.run("""const i = [...document.querySelectorAll(arguments[0] + ' input[type=range]')].at(-1); i.focus();
        i.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowRight', bubbles: true, cancelable: true}));
        const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set; set.call(i, '3'); i.dispatchEvent(new Event('input', {bubbles: true}));""", INSPECTOR)
    r.check('its duration changes', wait(lambda: main_clip(r)['animLoop']['durationUs'] == 3_000_000, 5), main_clip(r).get('animLoop'))
    half = clip['durationUs'] // 2
    r.s.call("window.__nuzky.store.getState().edit({type: 'splitClip', clipId: arguments[0], atUs: arguments[1]})", clip['id'], half)
    second = wait(lambda: len(project(r)['tracks'][0]['clips']) == 2 and project(r)['tracks'][0]['clips'][1], 5)
    r.check('a split clip goes on where the loop was', second and second['animLoop'].get('offsetUs', 0) == half % 3_000_000, second and second['animLoop'])
    r.s.run(UNDO)
    wait(lambda: len(project(r)['tracks'][0]['clips']) == 1, 5)
    r.focus_clip(clip['id'])
    wait(lambda: r.s.run(SLOT, INSPECTOR, 'Loop'), 5)
    time.sleep(0.5)
    r.s.run(CLICK, INSPECTOR, 'None')
    r.check('None takes the loop off', wait(lambda: not main_clip(r).get('animLoop'), 5), main_clip(r).get('animLoop'))

    # A text enters, loops and leaves.
    r.seek(1_000_000)
    r.s.call("window.__nuzky.store.getState().edit({type: 'addText', startUs: 1000000, text: 'Three tips', style: arguments[0]})",
             {'fontSize': 120, 'color': '#ffffff', 'background': '#ff453a', 'strokeWidth': 0})
    text = wait(lambda: next((c for t in project(r)['tracks'] for c in t['clips'] if c['content']['type'] == 'text'), None), 5)
    r.focus_clip(text['id'])
    r.s.run(TAB, INSPECTOR, 'Animation')
    wait(lambda: r.s.run(SLOT, INSPECTOR, 'In'), 5)
    r.check('a text\'s entries have pictures', wait(lambda: drawn(r, INSPECTOR, 16), 30, 0.1), tiles(r, INSPECTOR))
    shot(r, 'text-in')
    r.s.run(CLICK, INSPECTOR, 'Rise')
    r.s.run(SLOT, INSPECTOR, 'Out')
    time.sleep(0.5)
    r.s.run(CLICK, INSPECTOR, 'Wipe')
    r.s.run(SLOT, INSPECTOR, 'Loop')
    time.sleep(0.5)
    r.s.run(CLICK, INSPECTOR, 'Jelly')
    now = lambda: next(c for t in project(r)['tracks'] for c in t['clips'] if c['id'] == text['id'])
    r.check('a text takes an entry, an exit and a loop together', wait(lambda: (c := now()) and (c['animIn'] or {}).get('kind') == 'rise'
            and (c['animOut'] or {}).get('kind') == 'wipe' and (c.get('animLoop') or {}).get('kind') == 'jelly', 5), now())
    wait(lambda: drawn(r, INSPECTOR, len(LOOPS)), 30, 0.1)
    shot(r, 'text-loop')
    window(r, 1024, 640)
    shot(r, 'text-loop-1024')
    window(r, 1440, 900)

    # Saved, read again by the CLI's renderer, and exported.
    saved = wait(lambda: (p := json.loads(r.saved_project().read_text()))['version'] == 5 and p, 10)
    r.check('a project with a loop says format 5', saved)
    video = export(r, 'all.mp4')
    r.check('the export is there', video.exists() and video.stat().st_size > 0)
    r.check('no error toast', not r.errors(), r.errors())
