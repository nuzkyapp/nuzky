import json, time as clock

from e2e.harness import FIXTURES, flow, wait

TIME = 'return window.__nuzky.store.getState().timeUs'
FPS = 'return window.__nuzky.store.getState().snap.project.canvas.fps'
ADD_CAPTION = """window.__nuzky.store.getState().edit({type: 'addText', startUs: arguments[0], text: 'Caption',
  style: {fontSize: 64, color: '#ffffff', bold: false, strokeWidth: 0, strokeColor: '#000000'}})"""
# Plays for 0.8 s from the start and records, on every display frame, where the playhead line is drawn (in µs of the
# timeline) and the time of the last frame the preview drew.
SAMPLE = """(async () => { const st = window.__nuzky.store; const zoom = st.getState().zoom;
const line = document.querySelector('[data-playhead]'); const x = () => new DOMMatrix(getComputedStyle(line).transform).m41;
st.getState().seek(0); await new Promise((d) => setTimeout(d, 500)); st.getState().togglePlay();
await new Promise((d) => setTimeout(d, 300)); const seen = [];
// From one frame on the preview runs 40 ms behind, each frame's time coming that much later, as when it stalls a moment.
const real = st.setState; let late = false;
st.setState = (patch, replace) => {
  if (!(patch && typeof patch === 'object' && 'timeUs' in patch && st.getState().playing)) return real(patch, replace);
  late ||= seen.length >= 20;
  if (late) setTimeout(() => real(patch, replace), 40); else real(patch, replace);
};
const end = performance.now() + 800;
while (performance.now() < end) { await new Promise(requestAnimationFrame); seen.push([Math.round(x() / zoom * 1e6), st.getState().timeUs]); }
st.setState = real; st.getState().togglePlay(); return JSON.stringify(seen); })()"""
CALM = 'window.__nuzky.store.getState().select([]); document.activeElement?.blur()'
# Clicks the ruler `arguments[1]` px right of where the clip `arguments[0]` starts on screen.
SCRUB = """const ruler = document.querySelector('[data-ruler]').getBoundingClientRect();
const clip = document.querySelector(`[data-clip-id='${arguments[0]}']`).getBoundingClientRect();
const at = (type) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1,
  clientX: clip.left - 1 + arguments[1], clientY: ruler.top + ruler.height / 2});
document.querySelector('[data-ruler]').dispatchEvent(at('pointerdown'));
window.dispatchEvent(at('pointerup'));"""


@flow('playhead', 'The playhead sits on frames: arrows step onto the next frame, scrubbing lands on a frame or snaps to a '
      'caption edge, ↑/↓ jump to clip and caption edges, and Q there cuts the video exactly where the caption starts')
def playhead(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    fps = r.s.run(FPS)
    frames = [round(i * 1_000_000 / fps) for i in range(10 * fps)]
    # A caption starts where its word was heard, between two frames.
    caption_at = 1_015_000
    r.check('the caption start is not on a frame', caption_at not in frames, caption_at)
    added = r.s.call(ADD_CAPTION, caption_at)
    caption = wait(lambda: next((t['clips'][0] for t in r.state()['tracks'] if t['kind'] == 'text' and t['clips']), None))
    r.check('a caption is added between two frames', added['ok'] and caption and caption['startUs'] == caption_at, caption)
    r.s.run(CALM)
    time = lambda: r.s.run(TIME)
    # The engine echoes every seek back a moment later, so a check waits for the time it expects and for it to stay.
    def settles(ok):
        if not wait(lambda: ok(time()), 5):
            return False
        clock.sleep(0.3)
        return ok(time())

    between = 512_345
    r.seek(between)
    r.key('ArrowRight')
    after = min(f for f in frames if f > between)
    r.check('→ from between two frames lands on the next frame', settles(lambda t: t == after), (time(), after))
    r.key('ArrowLeft')
    r.check('← steps back one frame', settles(lambda t: t == frames[frames.index(after) - 1]), time())

    r.s.run(SCRUB, caption['id'], 3)
    r.check('clicking the ruler 3 px from where the caption starts snaps to it', settles(lambda t: t == caption_at), time())
    r.s.run(SCRUB, caption['id'], 40)
    r.check('clicking the ruler away from any edge lands on a frame', settles(lambda t: t in frames and t > caption_at), time())

    r.key('ArrowUp')
    r.check('↑ jumps back to where the caption starts', settles(lambda t: t == caption_at), time())
    r.key('ArrowUp')
    r.check('↑ again jumps to the start of the video', settles(lambda t: t == 0), time())
    r.key('ArrowDown')
    r.check('↓ jumps to where the caption starts', settles(lambda t: t == caption_at), time())

    video = r.track()[0]
    r.key('q')
    cut = wait(lambda: (c := r.track()[0]) and c['durationUs'] != video['durationUs'] and c)
    moved = next(t['clips'][0] for t in r.state()['tracks'] if t['kind'] == 'text')
    r.check('Q deletes the video exactly up to where the caption starts',
            cut and cut['durationUs'] == video['durationUs'] - caption_at and moved['startUs'] == cut['startUs'] == 0, (cut, moved))
    r.check('after Q the playhead sits on the cut', settles(lambda t: t == 0), time())
    r.shot('cut-at-caption')

    r.seek(10_000)
    r.focus_clip(cut['id'])
    r.key('q')
    said = wait(lambda: [t['text'] for t in r.state()['toasts'] if 'edge' in t['text']], 5)
    r.check('Q less than a frame from the edge says to move a frame away',
            said == ["Move the playhead at least a frame away from the clip's edge to delete one side of it."], r.state()['toasts'])
    r.check('and changes nothing', r.track()[0] == cut, r.track())

    # A video that ends between two frames: → stops on its last frame, ↓ and End reach the end itself.
    end_at = cut['durationUs'] + 5_000
    r.s.call(ADD_CAPTION, end_at)
    end = wait(lambda: max(c['startUs'] + c['durationUs'] for t in r.state()['tracks'] for c in t['clips']) == end_at + 3_000_000 and end_at + 3_000_000)
    r.s.run(CALM)
    last = max(f for f in [round(i * 1_000_000 / fps) for i in range(30 * fps)] if f <= end)
    r.check('the video ends between two frames', end and end != last, (end, last))
    r.key('End')
    r.check('End goes to the very end', settles(lambda t: t == end), time())
    r.key('ArrowRight')
    r.check('→ at the end stays there', settles(lambda t: t == end), time())
    r.key('ArrowLeft')
    r.check('← from the end lands on the last frame', settles(lambda t: t == last), time())
    r.key('ArrowRight')
    r.check('→ from the last frame does not leave the frames', settles(lambda t: t == last), time())

    r.s.call("(() => { const st = window.__nuzky.store.getState(); const c = st.snap.project.canvas;"
             "return st.edit({type: 'setCanvas', width: c.width, height: c.height, background: null, backgroundBlur: null, fps: 15}); })()")
    r.check('the project draws 15 frames a second, fewer than a busy display', wait(lambda: r.s.run(FPS) == 15, 5), r.s.run(FPS))
    # While playing, the line moves on every display frame rather than only when the preview draws a new frame, and never
    # runs more than 100 ms past the picture.
    r.s.run(CALM)
    played = r.s.call(SAMPLE)
    seen = json.loads(played['value']) if played['ok'] else []
    drawn, frames = len({x for x, _ in seen}), len({t for _, t in seen})
    lead = max((x - t for x, t in seen), default=None)
    r.check('while playing, the playhead line takes a new place on most display frames, more often than the preview draws one',
            seen and drawn > frames * 1.3 and drawn >= len(seen) * 0.7, {'display frames': len(seen), 'line places': drawn, 'preview frames': frames})
    r.check('and it never runs more than 100 ms ahead of the frame shown', lead is not None and lead <= 101_000, lead)
    back = [(a, b) for (a, _), (b, _) in zip(seen, seen[1:]) if b < a]
    r.check('and never steps back while playing on, even when a frame comes late', seen and not back, back[:5])
