"""How fast Nuzky is on a long project from a phone: ten minutes of HEVC talking head, recognised, cut by the
transcript, with captions, b-roll, pictures, titles and a song. The flow measures what a person waits for and writes
it to bench.json; docs/PERFORMANCE.md says how to read it and keeps the results.

    python3 scripts/repro.py long_project

The checks hold on any computer: they say the measured work happened and the export is whole. Times are only
reported, since they depend on the computer."""
import hashlib, json, math, random, shutil, statistics, subprocess, time

from e2e.harness import FIXTURES, MODELS, flow, link_models, press, wait
from e2e.smooth_playback import RECORD, STOP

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

MODEL = 'large-v3-turbo-q5_0'
MINUTES = 12
EDIT = 'return window.__nuzky.store.getState().edit(arguments[0]).then((s) => !!s)'
LIST = '[role=listbox][aria-label=Transcript]'
WORDS = f"return document.querySelectorAll('{LIST} [role=option][data-t]:not([aria-label])').length"
CALM = 'window.__nuzky.store.getState().select([]); document.activeElement?.blur()'
JOB = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === arguments[0]).map((j) => j.status)"

SENTENCES = (
    'Today I want to show you how I film a whole video with just my phone',
    'The first thing I do is find a window, because daylight from the side is the best light you can get for free',
    'Then I clean the lens, which sounds silly but it makes the picture sharper than any setting',
    'I lock the exposure on my face so the picture does not get brighter and darker while I move',
    'For sound I use a small microphone on my shirt, about a hand below my chin',
    'If you do not have one, film in a small room with a rug and curtains, it sounds much less like a bathroom',
    'I always record a few seconds of silence at the start, so I can match the room later',
    'Next I think about what I will say, but I never write the whole thing down word for word',
    'Three points on a sticky note next to the camera are enough to keep me going',
    'When I make a mistake I just pause, take a breath and say the sentence again',
    'That leaves pauses and repeated sentences in the recording, and cutting them by hand takes forever',
    'This is where the transcript helps, because I can read the video like a document',
    'I delete the words I do not want and the video follows',
    'Then I add b-roll over the parts where I talk about something you should see',
    'A shot of my hands, the street outside or the screen I am talking about keeps people watching',
    'Captions matter more than you think, most people watch on their phone without sound',
    'I keep them short, two lines at most, and big enough to read on a small screen',
    'Music goes under the voice, quiet enough that you only notice it when I stop talking',
    'Before I export I watch the whole thing once at normal speed and fix what feels slow',
    'Finally I export at the size the platform wants, vertical for reels and wide for YouTube',
)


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


def speech_ssml():
    """About ten minutes of a talk, MINUTES of words at 150 a minute less the pauses: paragraphs of three or four
    sentences with a breath between them, a long pause after each paragraph and now and then a sentence started, dropped
    and said again, as a take to camera has."""
    rng = random.Random(12)
    parts, words, k = [], 0, 0
    while words < MINUTES * 150 * 0.86:
        paragraph = []
        for _ in range(rng.choice((3, 4))):
            sentence = SENTENCES[k % len(SENTENCES)]
            k += 1
            if rng.random() < 0.12:
                start = ' '.join(sentence.split()[:rng.choice((3, 4, 5))])
                paragraph.append(f'{start} <break time="600ms"/> sorry. <break time="900ms"/>')
            paragraph.append(f'{sentence}. <break time="350ms"/>')
            words += len(sentence.split())
        parts.append(' '.join(paragraph) + f' <break time="{rng.choice((1400, 1800, 2400))}ms"/>')
    return '<speak>' + ' '.join(parts) + '</speak>'


def ff(*args):
    subprocess.run(['ffmpeg', '-v', 'error', '-y', *args], check=True)


def seconds(path):
    out = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', str(path)],
                         capture_output=True, text=True, check=True).stdout
    return float(out)


def make_media(folder):
    """The talk as a phone records it, HEVC 10 bit HLG stored landscape and shown portrait at a jittered frame rate with
    grain, so it decodes as hard as a real one; two landscape b-roll clips from another phone; a picture."""
    folder.mkdir(parents=True, exist_ok=True)
    ssml = folder / 'talk.ssml'
    ssml.write_text(speech_ssml())
    subprocess.run(['espeak-ng', '-m', '-v', 'en-us', '-s', '150', '-w', str(folder / 'speech.wav'), '-f', str(ssml)], check=True)
    talk = seconds(folder / 'speech.wav')
    stored = folder / 'talk.stored.mov'
    times = "settb=1/600,setpts='(N*20+eq(mod(N\\,4)\\,1)*7)/600/TB'"
    ff('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=30:d=60', '-vf',
       f'noise=alls=10:allf=t,{times},scale=out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le', '-fps_mode', 'vfr',
       '-enc_time_base', '1/600', '-c:v', 'libx265', '-preset', 'ultrafast', '-b:v', '8M', '-x265-params',
       'log-level=error:keyint=60:min-keyint=60:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc', '-tag:v', 'hvc1',
       '-video_track_timescale', '600', str(stored))
    ff('-stream_loop', str(int(talk // 60) + 1), '-display_rotation', '-90', '-i', str(stored), '-i', str(folder / 'speech.wav'),
       '-map', '0:v', '-map', '1:a', '-c:v', 'copy', '-c:a', 'aac', '-b:a', '128k', '-ar', '48000', '-ac', '2', '-t', f'{talk:.3f}',
       str(folder / 'talk.mov'))
    stored.unlink()
    # Without sound, as b-roll over a talk usually is: b-roll with sound would need a transcript of its own before the
    # transcript can cut.
    for name, hue in (('street.mov', 140), ('hands.mov', 260)):
        ff('-f', 'lavfi', '-i', f'testsrc2=s=1920x1080:r=30:d=15,hue=h={hue},noise=alls=10:allf=t', '-c:v', 'libx265', '-preset',
           'ultrafast', '-b:v', '8M', '-x265-params', 'log-level=error:keyint=60', '-tag:v', 'hvc1', '-pix_fmt', 'yuv420p', str(folder / name))
    ff('-f', 'lavfi', '-i', 'testsrc2=s=1080x1350,hue=h=40', '-frames:v', '1', str(folder / 'photo.png'))


def media():
    """Made once per recipe in tmp-test/long-project-<hash>/ and shared by later runs."""
    import inspect
    recipe = inspect.getsource(speech_ssml) + inspect.getsource(make_media) + repr(SENTENCES) + str(MINUTES)
    folder = FIXTURES / f'long-project-{hashlib.sha256(recipe.encode()).hexdigest()[:12]}'
    if not (folder / 'photo.png').exists():
        shutil.rmtree(folder, ignore_errors=True)
        make_media(folder)
    return folder


def setup(r):
    if not (MODELS / f'ggml-{MODEL}.bin').exists():
        raise RuntimeError('run scripts/fixtures.sh first: the speech model is missing')
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))
    r.media = media()


def stats(values):
    values = sorted(v for v in values if v is not None)
    if not values:
        return None
    # p95: the smallest value that at least 95 % of them reach.
    return {'n': len(values), 'median': round(statistics.median(values), 1), 'p95': round(values[math.ceil(0.95 * len(values)) - 1], 1),
            'worst': round(values[-1], 1)}


def timed(r, start_js, done, timeout):
    """Seconds from running `start_js` until `done()` holds."""
    began = time.monotonic()
    r.s.run(start_js)
    ok = wait(done, timeout, 0.1)
    return round(time.monotonic() - began, 2) if ok else None


# For each time in arguments[0]: the ms from asking for it until its frame painted, and the longest display frame
# meanwhile.
SEEKS = """(async () => {
const st = window.__nuzky.store, c = document.querySelector('canvas[data-preview-frame]');
const out = [];
for (const t of arguments[0]) {
  let painted = null, last = performance.now(), worst = 0;
  const start = performance.now();
  const seen = new MutationObserver(() => { if (painted === null && Math.abs(+c.dataset.us - t) < 50000) painted = performance.now() - start; });
  seen.observe(c, {attributes: true, attributeFilter: ['data-n']});
  st.getState().seek(t);
  while (painted === null && performance.now() - start < 15000) { const f = await new Promise(requestAnimationFrame); worst = Math.max(worst, f - last); last = f; }
  seen.disconnect();
  out.push({t, ms: painted, worst});
  await new Promise((d) => setTimeout(d, 250));
}
return JSON.stringify(out); })()"""

# Drags the playhead along the ruler from arguments[0] px, arguments[1] px further on each display frame for
# arguments[2] ms, then lets go: every time the drag asked for and when, every frame painted and when, and when it let go.
SCRUB = """(async () => {
const ruler = document.querySelector('[data-ruler]'), b = ruler.getBoundingClientRect(), st = window.__nuzky.store;
const c = document.querySelector('canvas[data-preview-frame]');
const paints = [], asked = [];
const seen = new MutationObserver(() => paints.push([performance.now(), +c.dataset.us]));
seen.observe(c, {attributes: true, attributeFilter: ['data-n']});
const seek = st.getState().seek;
st.setState({seek: (t) => { asked.push([performance.now(), t]); return seek(t); }});
const at = (type, x) => new PointerEvent(type, {bubbles: true, button: 0, buttons: 1, pointerId: 1, isPrimary: true, clientX: x, clientY: b.top + b.height / 2});
let x = b.left + arguments[0];
ruler.dispatchEvent(at('pointerdown', x));
const start = performance.now();
while (performance.now() - start < arguments[2]) {
  await new Promise(requestAnimationFrame);
  x += arguments[1];
  window.dispatchEvent(at('pointermove', x));
}
await new Promise(requestAnimationFrame);
window.dispatchEvent(at('pointerup', x));
const released = performance.now();
st.setState({seek});
await new Promise((d) => setTimeout(d, 2000));
seen.disconnect();
return JSON.stringify({paints, asked, released}); })()"""


# Selects the word arguments[0] of the transcript and arms a watch on the next Delete key, or with arguments[1] on the
# undo that follows: the ms from the key (or the undo) until the store has the new project and until the display frame
# after it, and the longest display frame meanwhile. CUT_RESULT reads it.
ARM_CUT = """(async () => {
const list = document.querySelector('""" + LIST + """'), st = window.__nuzky.store;
const frame = () => new Promise(requestAnimationFrame);
if (!arguments[1]) {
  const e = list.querySelector(`[data-t="${arguments[0]}"]`);
  e.scrollIntoView({block: 'center'});
  list.focus();
  e.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true, button: 0, isPrimary: true}));
  e.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, button: 0, isPrimary: true}));
  await frame(); await frame();
}
const w = window.__cut = {start: null, applied: null, drawn: null, worst: 0, selected: list.querySelectorAll('[aria-selected=true]').length};
const revision = st.getState().snap.revision;
const begin = () => { if (w.start === null) w.start = performance.now(); };
addEventListener('keydown', (e) => { if (e.key === 'Delete' || e.key === 'Backspace') begin(); }, {capture: true, once: true});
const off = st.subscribe((s) => { if (w.applied === null && w.start !== null && s.snap.revision !== revision) { w.applied = performance.now() - w.start; off(); } });
let last = null;
const look = (f) => {
  if (w.start !== null) { if (last !== null) w.worst = Math.max(w.worst, f - last); last = f; }
  if (w.applied !== null) { w.drawn = f - w.start; return; }
  if (!w.start || f - w.start < 15000) requestAnimationFrame(look);
};
requestAnimationFrame(look);
if (arguments[1]) { begin(); st.getState().undo(); }
return w.selected; })()"""
CUT_RESULT = "const w = window.__cut; return w.drawn === null && w.start !== null && performance.now() - w.start < 15000 ? null : w"
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => t.text)"


# The ms from opening the project at arguments[0] until the editor shows it with its clips drawn, until the preview
# paints its first frame, and until every clip on screen has its filmstrip.
OPEN = """(async () => {
const st = window.__nuzky.store, frame = () => new Promise(requestAnimationFrame);
const start = performance.now();
const painted = () => +(document.querySelector('canvas[data-preview-frame]')?.dataset.n ?? 0);
const before = painted();
window.__nuzky.openProject({path: arguments[0], name: arguments[1]});
let shown = null, first = null, strips = null;
while (performance.now() - start < 60000) {
  await frame();
  const s = st.getState(), now = performance.now() - start;
  const here = s.view === 'editor' && s.snap?.path === arguments[0];
  if (here && shown === null && document.querySelectorAll('[data-timeline] [data-clip-id]').length > 20) shown = now;
  if (here && first === null && painted() > before && shown !== null) first = now;
  if (here && strips === null && shown !== null && s.snap.project.assets.filter((a) => a.kind === 'video').every((a) => s.filmstrips[a.id])) strips = now;
  if (shown !== null && first !== null && strips !== null) break;
}
return JSON.stringify({shown, first, strips}); })()"""


def frame_stats(data, fps=30):
    """What 20 s of playing painted: frames skipped and shown twice, and display frames the page missed."""
    ticks, paints = data['ticks'], data['paints']
    refresh = sorted(b - a for a, b in zip(ticks, ticks[1:]))[len(ticks) // 2]
    frame = 1e6 / fps
    index = [round(p[1] / frame) for p in paints]
    return {'painted': len(paints), 'skipped': sum(b - a - 1 for a, b in zip(index, index[1:]) if b > a + 1),
            'repeated': sum(1 for a, b in zip(index, index[1:]) if b == a),
            'missed_refreshes': sum(1 for a, b in zip(ticks, ticks[1:]) if b - a > refresh * 1.5),
            'worst_refresh_ms': round(max(b - a for a, b in zip(ticks, ticks[1:])), 1), 'refresh_ms': round(refresh, 2)}


def scrub_stats(data):
    """While dragging: the frames of different times painted a second, and for each the ms from the first time the drag
    asked for it until it painted. After letting go: the ms until the last time asked for painted, 0 when it already
    showed. A paused preview paints exactly the time asked for."""
    asked, paints, released = data['asked'], data['paints'], data['released']
    span = (released - asked[0][0]) / 1000
    first_asked = {}
    for at, t in asked:
        first_asked.setdefault(t, at)
    firsts = {}
    for at, us in paints:
        if at < released:
            firsts.setdefault(us, at)
    lags = [at - first_asked[us] for us, at in firsts.items() if us in first_asked and first_asked[us] <= at]
    last = asked[-1][1]
    shown = next((us for at, us in reversed(paints) if at < released), None)
    settled = 0 if shown == last else next((at - released for at, us in paints if at >= released and us == last), None)
    return {'asked_per_s': round(len(asked) / span, 1), 'frames_per_s': round(len(firsts) / span, 1), 'lag_ms': stats(lags),
            'settled_ms': round(settled, 1) if settled is not None else None}


@flow('long_project', 'Measures a ten-minute phone project with captions, b-roll, pictures, titles and a song: import, '
      'preview copy, transcription, cutting by the transcript, captions, opening, seeking, scrubbing, playing, zooming '
      'and export, into bench.json (docs/PERFORMANCE.md)', before=setup, manual=True,
      needs=lambda: None if shutil.which('espeak-ng') else 'espeak-ng is missing, which speaks its talk')
def long_project(r):
    folder = r.media
    talk, street, hands, photo = (folder / n for n in ('talk.mov', 'street.mov', 'hands.mov', 'photo.png'))
    bench = {'talk_seconds': round(seconds(talk), 1)}

    began = time.monotonic()
    r.import_media(talk, street, hands, photo)
    bench['import_s'] = round(time.monotonic() - began, 2)
    r.add_clip(talk.name)
    began = time.monotonic()
    copies = wait(lambda: (s := r.s.run(JOB, 'proxy')) and len(s) >= 3 and all(x != 'running' for x in s) and s, 900, 0.5)
    bench['preview_copies_s'] = round(time.monotonic() - began, 1)
    r.check('the preview copies of the three phone videos are made', copies and all(x == 'done' for x in copies), copies)

    r.s.run("window.__nuzky.speech.setState({model: arguments[0], language: 'en'})", MODEL)
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    wait(lambda: r.s.run("return !!document.querySelector('[data-transcribe]')"), 10)
    # When each step the job names starts, as recognition and then measuring word times.
    phases, began = [], time.monotonic()
    def transcribed():
        job = r.s.run("return Object.values(window.__nuzky.store.getState().jobs).find((j) => j.kind === 'transcript') ?? null")
        step = job and job.get('phase')
        if step and (not phases or phases[-1][1] != step):
            phases.append((round(time.monotonic() - began, 1), step))
        return job and job['status'] != 'running' and (r.s.run(WORDS, retries=3) or 0) > 0
    r.s.run("document.querySelector('[data-transcribe]').click()")
    bench['transcribe_s'] = round(time.monotonic() - began, 1) if wait(transcribed, 1800, 0.5) else None
    bench['transcribe_phases'] = phases
    words = r.s.run(WORDS, retries=3)
    r.check('the transcript has the talk\'s words', words and words > 1000, words)
    time.sleep(1)

    # Remove retakes and pauses: one transcript cut of the whole talk.
    bench['remove_pauses_s'] = timed(r, "document.querySelector('[data-remove-retakes]').click()",
                                     lambda: len(r.track()) > 20, 60)
    pieces = len(r.track())
    r.check('removing pauses and retakes cuts the talk into pieces', pieces > 20, pieces)

    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    generate = "[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Generate captions') && !b.disabled)"
    wait(lambda: r.s.run(f'return !!{generate}'), 120, 0.5)
    captions = lambda: next((len(t['clips']) for t in r.state()['tracks'] if t['name'] == 'Captions'), 0)
    bench['captions_s'] = timed(r, f'{generate}.click()', lambda: captions() > 20, 120)
    r.check('captions are made from the transcript', captions() > 20, captions())

    assets = {a['name']: a['id'] for a in r.state()['assets']}
    length = r.s.run("return window.__nuzky.store.getState().snap.project.tracks[0].clips.reduce((s, c) => Math.max(s, c.startUs + c.durationUs), 0)")
    for k in range(12):
        at = int(length * (k + 0.5) / 12)
        name = (street.name, hands.name, photo.name)[k % 3]
        r.s.run(EDIT, {'type': 'addOverlay', 'assetId': assets[name], 'startUs': at, 'durationUs': 4_000_000})
    for at, text in ((500_000, 'How I film with just a phone'), (length // 2, 'Light and sound'), (length - 8_000_000, 'Follow for part two')):
        r.s.run(EDIT, {'type': 'addText', 'startUs': at, 'text': text, 'style': {'fontSize': 80, 'color': '#ffffff'}})
    r.s.call("window.__nuzky.api.soundAdd('nuzky:dancing', 0, window.__nuzky.store.getState().snap.sessionEpoch).then((s) => window.__nuzky.store.getState().setSnap(s))")
    wait(lambda: any(t['kind'] == 'audio' and t['clips'] for t in r.state()['tracks']), 20)
    tracks = r.state()['tracks']
    bench['project'] = {'minutes': round(length / 60e6, 1), 'main_clips': pieces, 'captions': captions(),
                        'clips': sum(len(t['clips']) for t in tracks), 'tracks': len(tracks), 'words': words}
    r.s.run(CALM)
    time.sleep(2)
    r.shot('project')

    # Opening: a copy of the saved project and the project itself, one after the other, each a full open.
    saved = r.saved_project()
    wait(lambda: r.s.run("return window.__nuzky.store.getState().saveState") == 'saved', 20)
    copy = saved.with_name('long-copy.nuzky')
    shutil.copyfile(saved, copy)
    opens = []
    for k in range(4):
        path, name = (copy, 'Long copy') if k % 2 == 0 else (saved, 'Long')
        opens.append(json.loads(r.s.call(OPEN, str(path), name)['value']))
        time.sleep(2)
    bench['open_ms'] = {key: stats([o[key] for o in opens]) for key in ('shown', 'first', 'strips')}
    r.check('the project opens with its clips and first frame each time', all(o['shown'] and o['first'] for o in opens), opens)
    r.s.run(CALM)
    settle(r)

    rng = random.Random(3)
    end = r.s.run("return window.__nuzky.store.getState().snap.project.tracks[0].clips.reduce((s, c) => Math.max(s, c.startUs + c.durationUs), 0)")
    targets = [rng.randrange(0, end - 1_000_000) for _ in range(24)]
    seeks = json.loads(r.s.call(SEEKS, targets)['value'])
    bench['seek_ms'] = stats([s['ms'] for s in seeks])
    bench['seek_worst_refresh_ms'] = stats([s['worst'] for s in seeks])
    r.check('every seek paints the frame asked for', all(s['ms'] is not None for s in seeks), seeks)

    r.s.run('window.__nuzky.store.getState().setZoom(30)')
    r.s.run("document.querySelector('[data-ruler]').closest('.overflow-auto').scrollLeft = 0")
    settle(r)
    drags = [json.loads(r.s.call(SCRUB, 80 + k * 40, 3, 3000)['value']) for k in range(3)]
    (r.work / 'scrub.json').write_text(json.dumps(drags))
    scrubs = [scrub_stats(d) for d in drags]
    bench['scrub'] = scrubs
    r.check('scrubbing paints frames and lands on the last one', all(s['frames_per_s'] and s['settled_ms'] is not None for s in scrubs), scrubs)

    # Playing 20 s where b-roll, a picture and captions come and go.
    r.s.run("""document.querySelector('button[aria-label^="Mute the preview"]')?.click()""")
    plays = []
    for k in range(2):
        r.seek(int(length * (2 + k * 6 + 0.3) / 12))
        time.sleep(1.5)
        r.s.run(RECORD)
        r.s.run('window.__nuzky.store.getState().togglePlay()')
        time.sleep(20)
        r.s.run('window.__nuzky.store.getState().togglePlay()')
        plays.append(frame_stats(json.loads(r.s.run(STOP))))
        time.sleep(1)
    bench['play'] = plays
    r.check('20 s of playing paint about 600 frames', all(p['painted'] > 500 for p in plays), plays)

    r.seek(0)
    settle(r)
    one = sweep(r, times=2)
    frames = [t for sweep_ in one['sweeps'] for _, t in sweep_['frames_ms']]
    bench['zoom'] = {'steps': one['steps'], 'refresh_ms': one['refresh_ms'], 'frame_ms': stats(frames), 'closest': one['closest'], 'widest': one['widest']}
    r.check('the zoom sweeps went from the widest zoom to the closest and back', one['closest'] == 600 and one['steps'] >= 60, bench['zoom'])

    r.s.run('window.__nuzky.store.getState().setZoom(60)')
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    wait(lambda: r.s.run(f"return !!document.querySelector('{LIST}')"), 10)
    time.sleep(1)
    tokens = r.s.run(f"return [...document.querySelectorAll('{LIST} [role=option][data-t]:not([aria-label])')].map((e) => +e.dataset.t)")
    cuts, undos = [], []
    for k in range(5):
        t = tokens[int(len(tokens) * (k + 0.5) / 5)]
        selected = r.s.call(ARM_CUT, t, False)['value']
        press('Delete')
        time.sleep(0.3)
        toasts = r.s.run(TOASTS)
        cut = wait(lambda: r.s.run(CUT_RESULT), 20, 0.1) or {}
        cuts.append(dict(cut, selected=selected, toasts=toasts))
        time.sleep(0.8)
        r.s.call(ARM_CUT, t, True)
        undos.append(wait(lambda: r.s.run(CUT_RESULT), 20, 0.1) or {})
        time.sleep(0.8)
    bench['transcript_cut_ms'] = {key: stats([c.get(key) for c in cuts]) for key in ('applied', 'drawn', 'worst')}
    bench['transcript_undo_ms'] = {key: stats([c.get(key) for c in undos]) for key in ('applied', 'drawn', 'worst')}
    r.check('each word cut from the transcript and each undo reaches the project', all(c.get('applied') is not None for c in cuts + undos), [cuts, undos])

    r.s.run(CALM)
    out = r.work / 'export.mp4'
    began = time.monotonic()
    started = r.s.call('window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], arguments[3])',
                       str(out), {'resolution': 1080, 'fps': 30, 'quality': 'recommended'}, r.state()['epoch'], True)
    job = started['ok'] and wait(lambda: (j := r.s.run("return window.__nuzky.store.getState().jobs[arguments[0]] ?? null", started['value']))
                                 and j['status'] != 'running' and j, 3600, 0.5)
    bench['export_s'] = round(time.monotonic() - began, 1)
    exported = seconds(out) if out.exists() else 0
    r.check('the export finishes and is as long as the project', job and job['status'] == 'done' and abs(exported - length / 1e6) < 0.2,
            {'job': job, 'exported_s': exported, 'project_s': length / 1e6})
    for k in range(6):
        ff('-ss', f'{length / 1e6 * (k + 0.5) / 6:.3f}', '-i', str(out), '-frames:v', '1', str(r.work / f'export-{k}.png'))
    bench['export_realtime'] = round(exported / bench['export_s'], 2) if bench['export_s'] else None

    (r.work / 'bench.json').write_text(json.dumps(bench, indent=1) + '\n')
    print(json.dumps(bench, indent=1), flush=True)
