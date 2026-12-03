import json, statistics, subprocess, time

import numpy as np
from PIL import Image

from e2e.beat_cuts import reveal
from e2e.harness import flow, wait
from e2e.layout import drag

EDIT = 'return window.__nuzky.store.getState().edit(arguments[0]).then((s) => !!s)'
SCROLLER = "document.querySelector('[data-ruler]').closest('.overflow-auto')"
# Ctrl + wheel, one notch on every display frame, in to the closest zoom for -1 in arguments[1] and out to the widest for
# +1, the pointer arguments[0] px into the lanes; when each of those frames started and the zoom it showed.
SWEEP = f"""(async () => {{
const el = {SCROLLER}; const r = el.getBoundingClientRect(); const store = window.__nuzky.store;
const frame = () => new Promise(requestAnimationFrame);
const idle = [];
let last = await frame();
for (let i = 0; i < 30; i++) {{ const t = await frame(); idle.push(t - last); last = t; }}
const steps = [];
for (const dir of arguments[1]) {{
  for (let n = 0; n < 80; n++) {{
    const z = store.getState().zoom;
    if (dir < 0 ? z >= 600 : z <= 4) break;
    const at = await frame();
    el.dispatchEvent(new WheelEvent('wheel', {{bubbles: true, cancelable: true, ctrlKey: true, deltaY: 100 * dir, deltaMode: 0,
      clientX: r.left + 152 + arguments[0], clientY: r.top + 60}}));
    steps.push({{at, zoom: store.getState().zoom}});
  }}
}}
const end = await frame();
await frame();
return JSON.stringify({{idle, steps, end}});
}})()"""
STORE = 'return window.__nuzky.store.getState()'
VIEWS = ((8, 0), (60, 1200), (300, 9000))
TIMELINE = """const b = document.querySelector('section[aria-label=Timeline]').getBoundingClientRect();
return [b.left, b.top, b.right, b.bottom].map((v) => v * devicePixelRatio);"""
WORDS = ('so today I want to show you five things I learned about filming outside in the snow with just a phone and '
         'why the light in winter is the best light you will ever get for free').split()


def make_media(r):
    """A two-minute phone video whose sound swells and fades, a b-roll video and a still picture."""
    ff = lambda *args: subprocess.run(['ffmpeg', '-v', 'error', '-y', *args], check=True)
    ff('-f', 'lavfi', '-i', 'testsrc2=s=1080x1920:r=30:d=120', '-f', 'lavfi', '-i',
       'aevalsrc=0.6*sin(2*PI*220*t)*abs(sin(2*PI*0.7*t))*(0.2+0.8*abs(sin(2*PI*0.09*t))):s=48000:d=120',
       '-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '32', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', str(r.work / 'talk-2min.mp4'))
    ff('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=30:d=12,hue=h=140', '-f', 'lavfi', '-i', 'sine=frequency=500:duration=12',
       '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', str(r.work / 'broll.mp4'))
    ff('-f', 'lavfi', '-i', 'testsrc2=s=1080x1350,hue=h=260', '-frames:v', '1', str(r.work / 'photo.png'))


def sweep(r, x=400, times=3):
    """Zooms from the widest view to the closest and back with Ctrl + wheel, a notch per display frame, `times` times,
    and says how long those frames took to show: the median p95 of the sweeps and the worst frame of all."""
    sweeps = []
    for _ in range(times):
        r.s.run('window.__nuzky.store.getState().setZoom(4)')
        r.s.run(f'{SCROLLER}.scrollLeft = 0')
        time.sleep(1)
        data = json.loads(r.s.call(SWEEP, x, [-1, 1])['value'])
        at = [s['at'] for s in data['steps']] + [data['end']]
        took = [b - a for a, b in zip(at, at[1:])]
        frames = sorted(took)
        zooms = [s['zoom'] for s in data['steps']]
        sweeps.append({'steps': len(frames), 'refresh_ms': round(statistics.median(data['idle']), 1),
                       'median_ms': round(statistics.median(frames), 1), 'p95_ms': round(frames[int(0.95 * (len(frames) - 1))], 1),
                       'worst_ms': round(frames[-1], 1), 'over_50ms': sum(f > 50 for f in frames),
                       'closest': round(max(zooms)), 'widest': round(min(zooms)),
                       'frames_ms': [[round(s['zoom'], 1), round(t, 1)] for s, t in zip(data['steps'], took)]})
    pick = lambda key, how: how(s[key] for s in sweeps)
    return {'steps': pick('steps', min), 'refresh_ms': pick('refresh_ms', statistics.median), 'median_ms': pick('median_ms', statistics.median),
            'p95_ms': pick('p95_ms', statistics.median), 'worst_ms': pick('worst_ms', max), 'over_50ms': pick('over_50ms', sum),
            'closest': pick('closest', min), 'widest': pick('widest', max), 'sweeps': sweeps}


def settle(r):
    """Waits until the timeline has drawn its filmstrips, sound and beats and nothing still slides."""
    time.sleep(0.5)
    wait(lambda: r.s.run("return ![...document.querySelectorAll('[data-clip-id]')].some((c) => c.getAnimations().some((a) => a.playState === 'running'))"), 5, 0.05)
    time.sleep(0.5)


def show(r, zoom, left):
    """Zooms to `zoom` px a second, then scrolls `left` px in, once the lanes are that wide, and says where it got to."""
    r.s.run(f'window.__nuzky.store.getState().setZoom({zoom})')
    wait(lambda: r.s.run(f'const el = {SCROLLER}; return el.scrollWidth >= {left} + el.clientWidth'), 5)
    r.s.run(f'{SCROLLER}.scrollLeft = {left}')
    settle(r)
    return r.s.run(f'return {SCROLLER}.scrollLeft')


def timeline_crop(r, name):
    r.shot(name)
    box = [round(v) for v in r.s.run(TIMELINE)]
    return np.asarray(Image.open(r.work / f'{name}.png').convert('RGB').crop(box)).astype(np.int16)


def setup(r):
    make_media(r)


def build(r):
    """The talk cut into 24 pieces with b-roll, pictures, titles, word-timed captions and a song with its beats over it."""
    assets = {a['name']: a['id'] for a in r.state()['assets']}
    # A piece every 5 s, as cutting pauses and retakes out of a talk leaves it.
    ranges = [{'startUs': 4_400_000 + k * 5_000_000, 'endUs': 5_000_000 + k * 5_000_000} for k in range(23)]
    r.s.run(EDIT, {'type': 'rippleDeleteRanges', 'ranges': ranges, 'keepTrackIds': None})
    wait(lambda: len(r.track()) == 24, 10)
    for at, name, seconds in ((6, 'broll.mp4', 4), (30, 'photo.png', 3), (44, 'broll.mp4', 5), (62, 'photo.png', 3), (80, 'broll.mp4', 4)):
        r.s.run(EDIT, {'type': 'addOverlay', 'assetId': assets[name], 'startUs': at * 1_000_000, 'durationUs': seconds * 1_000_000})
    for at, text in ((1, 'Five things I learned filming in the snow'), (50, 'Subscribe for part two')):
        r.s.run(EDIT, {'type': 'addText', 'startUs': at * 1_000_000, 'text': text, 'style': {'fontSize': 80, 'color': '#ffffff'}})
    segments = []
    for k in range(42):
        start, words = k * 2_500_000, WORDS[k % 20:k % 20 + 6]
        step = 2_400_000 // len(words)
        segments.append({'startUs': start, 'endUs': start + 2_400_000, 'text': ' '.join(words),
                         'words': [{'text': w, 'startUs': start + i * step, 'endUs': start + (i + 1) * step} for i, w in enumerate(words)]})
    r.s.call("window.__nuzky.store.getState().edit({type: 'addCaptions', segments: arguments[0], style: {fontSize: 60, color: '#ffffff'}})", segments)
    r.s.call("window.__nuzky.api.soundAdd('nuzky:dancing', 0, window.__nuzky.store.getState().snap.sessionEpoch).then((s) => window.__nuzky.store.getState().setSnap(s))")
    wait(lambda: any(t['kind'] == 'audio' and t['clips'] for t in r.state()['tracks']), 20)
    # Project status › Music › Cut to beat finds the song's beat, which its clip then draws.
    reveal(r)
    beats = wait(lambda: r.s.run("return !!document.querySelector('[data-beat-ticks]')"), 90)
    r.s.run('window.__nuzky.store.getState().select([]); document.activeElement?.blur()')
    wait(lambda: all(r.s.run(STORE + '.filmstrips[arguments[0]]', assets[n]) for n in ('talk-2min.mp4', 'broll.mp4')), 30)
    r.seek(0)
    settle(r)
    return beats


@flow('timeline_zoom', 'Zooming the timeline of a two-minute talk cut into 24 pieces, with b-roll, pictures, titles, '
      'word-timed captions and a song with its beats over it, from the widest view to the closest and back with Ctrl + wheel '
      'is about as smooth as zooming one clip, and after zooming in and out the timeline looks the same as before, '
      'filmstrips, waveforms, beats and labels included. The frame times go to frames.json', before=setup)
def timeline_zoom(r):
    r.import_media(r.work / 'talk-2min.mp4', r.work / 'broll.mp4', r.work / 'photo.png')
    r.add_clip('talk-2min.mp4')
    drag(r, 'timeline', 0, -200)
    assets = {a['name']: a['id'] for a in r.state()['assets']}
    wait(lambda: r.s.run(STORE + '.filmstrips[arguments[0]]', assets['talk-2min.mp4']), 30)
    settle(r)
    one_clip = sweep(r)

    beats = build(r)
    tracks = r.state()['tracks']
    main = next(t for t in tracks if t['id'] == 'main')['clips']
    over = [c for t in tracks if t['id'] != 'main' for c in t['clips']]
    r.check('the project has 24 clips on the main track and b-roll, pictures, titles, captions and a song over it',
            len(main) == 24 and len(over) >= 6 + 42, {'main': len(main), 'over': len(over), 'tracks': [(t['kind'], len(t['clips'])) for t in tracks]})
    r.check('the song shows its beats', beats)

    # Three zooms: the whole talk, 20 s in at the default and 30 s in close up.
    looks = {}
    for zoom, left in VIEWS:
        r.check(f'at {zoom} px a second the timeline scrolls {left} px in', show(r, zoom, left) == left)
        looks[zoom] = timeline_crop(r, f'zoom-{zoom}')

    many = sweep(r)
    (r.work / 'frames.json').write_text(json.dumps({'one clip': one_clip, 'many clips': many}, indent=1) + '\n')
    brief = lambda m: {k: v for k, v in m.items() if k != 'sweeps'}
    print(f'  one clip:   {brief(one_clip)}', flush=True)
    print(f'  many clips: {brief(many)}', flush=True)
    r.check('the sweeps went from the widest zoom to the closest and back', many['widest'] == 4 and many['closest'] == 600 and many['steps'] >= 60, brief(many))
    # Before, each clip drew its hairline and its top and bottom edges through shadow layers and each waveform laid the
    # page out again and redrew on the GPU: 33 ms against 18 ms on one clip on a Mac, the worst frame 42 to 64 ms. Compared with one
    # clip in the same run, the check holds on a slower computer; the worst frame, which one busy moment of the
    # computer decides, is only reported.
    r.check('zooming 74 clips is about as smooth as zooming one: 95 % of its frames take at most 5 ms longer',
            many['p95_ms'] <= one_clip['p95_ms'] + 5, {'many clips': brief(many), 'one clip': brief(one_clip)})

    for zoom, left in VIEWS:
        show(r, zoom, left)
        after = timeline_crop(r, f'zoom-{zoom}-after')
        differ = int(np.count_nonzero(np.abs(after - looks[zoom]).max(axis=2)))
        r.check(f'at {zoom} px a second the timeline looks the same after zooming as before', differ == 0, differ)
