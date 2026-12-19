import time as clock

from e2e.harness import FIXTURES, MACOS, flow, swipe, wait
from e2e.timeline_select import PRESS, RECT, RELEASE

HEADER_W = 142
# The scroller and its lanes, the track headers' left edges and the ruler labels' left edges on screen.
VIEW = """const ruler = document.querySelector('[data-ruler]'); const el = ruler.closest('.overflow-auto'); const r = el.getBoundingClientRect();
return {left: r.left, right: r.left + el.clientWidth, scrollLeft: el.scrollLeft, scrollWidth: el.scrollWidth, content: ruler.parentElement.parentElement.offsetWidth,
  headers: [...el.querySelectorAll('[role=listbox]')].map((l) => l.previousElementSibling.getBoundingClientRect().left),
  labels: [...ruler.querySelectorAll('span.timecode')].map((s) => s.getBoundingClientRect().left),
  clipEnd: el.querySelector('[data-clip-id]').getBoundingClientRect().right};"""
# Ctrl + one wheel notch out, with the pointer arguments[0] px into the lanes; returns where the scroll and zoom ended up.
ZOOM_OUT = """const el = document.querySelector('[data-ruler]').closest('.overflow-auto'); const r = el.getBoundingClientRect();
el.dispatchEvent(new WheelEvent('wheel', {bubbles: true, cancelable: true, ctrlKey: true, deltaY: 100, deltaMode: 0, clientX: r.left + 142 + arguments[0], clientY: r.top + 60}));"""
SCROLL_ZOOM = "return [document.querySelector('[data-ruler]').closest('.overflow-auto').scrollLeft, window.__nuzky.store.getState().zoom]"
SCROLL_TO = "document.querySelector('[data-ruler]').closest('.overflow-auto').scrollLeft = arguments[0]"
TO_END = "const el = document.querySelector('[data-ruler]').closest('.overflow-auto'); el.scrollLeft = el.scrollWidth"
# The scroll and the first track header's left edge on every frame from now on.
WATCH_FRAMES = """const el = document.querySelector('[data-ruler]').closest('.overflow-auto'); window.__frames = [];
const header = () => el.querySelector('[role=listbox]').previousElementSibling.getBoundingClientRect().left;
const frame = () => { window.__frames.push([el.scrollLeft, header()]); if (window.__frames.length < 300) requestAnimationFrame(frame); };
requestAnimationFrame(frame);"""
# 200 px into the lanes, level with the first clip.
LANE_POINT = """const el = document.querySelector('[data-ruler]').closest('.overflow-auto'); const r = el.getBoundingClientRect();
const c = el.querySelector('[data-clip-id]').getBoundingClientRect(); return [r.left + 142 + 200, (c.top + c.bottom) / 2];"""


@flow('timeline_scroll', 'Scrolling the timeline to its end again and again stops where the lanes end: the ruler does not '
      'stretch it, the last clip ends in the middle of the lanes, the track headers stay put, the ruler has its times up to the right edge '
      'and zooming out there keeps the moment under the pointer; dragging two captions does not stretch it either. On macOS, '
      'a trackpad swipe that carries on past either end does not move the lanes and track headers off the edge')
def timeline_scroll(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.s.run('window.__nuzky.store.getState().setZoom(60)')
    clock.sleep(0.5)
    widths = []
    for _ in range(8):
        r.s.run(TO_END)
        clock.sleep(0.15)
        widths.append(r.s.run(VIEW)['scrollWidth'])
    v = r.s.run(VIEW)
    r.check('the timeline scrolls only as far as its lanes go', set(widths) == {v['content']}, (widths, v['content']))
    r.check('it reached the end', v['scrollLeft'] + v['right'] - v['left'] >= v['scrollWidth'] - 1, v)
    middle = v['left'] + HEADER_W + (v['right'] - v['left'] - HEADER_W) / 2
    r.check('the last clip ends in the middle of the lanes', abs(v['clipEnd'] + 1.5 - middle) < 2, (v['clipEnd'], middle))
    r.check('the track headers stay at the left edge', all(abs(h - v['left']) < 1 for h in v['headers']), (v['headers'], v['left']))
    # Ticks every 2 s at 60 px per second: one label within the last 120 px before the right edge.
    r.check('the ruler has its times up to the right edge', any(v['right'] - 130 <= x < v['right'] for x in v['labels']), (v['labels'], v['right']))
    r.shot('end')

    left, zoom = r.s.run(SCROLL_ZOOM)
    r.s.run(ZOOM_OUT, 100)
    clock.sleep(0.3)
    after, zoomed = r.s.run(SCROLL_ZOOM)
    r.check('zooming out at the end keeps the moment under the pointer',
            zoomed < zoom and abs((after + 100) / zoomed - (left + 100) / zoom) * zoomed < 1.5, (left, zoom, after, zoomed))

    # Two selected captions dragged 200 px right draw their ghosts as one shifted layer, which must not stretch the lanes.
    segment = lambda start, text: {'startUs': start, 'endUs': start + 600_000, 'text': text, 'words': []}
    r.s.call("window.__nuzky.store.getState().edit({type: 'addCaptions', segments: arguments[0], style: {fontSize: 60, color: '#ffffff'}})",
             [segment(1_000_000, 'One'), segment(2_000_000, 'Two')])
    ids = wait(lambda: [c['id'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']] or None, 5)
    r.s.run(SCROLL_TO, 0)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', ids)
    clock.sleep(0.3)
    b = r.s.run(RECT, ids[0])
    x, y = (b[0] + b[2]) / 2, (b[1] + b[3]) / 2
    r.s.run(PRESS, x, y, {}, [(x + 10, y), (x + 200, y)])
    widths = []
    for _ in range(6):
        r.s.run(TO_END)
        clock.sleep(0.15)
        widths.append(r.s.run(VIEW)['scrollWidth'])
    r.check('dragging two captions while scrolled to the end does not stretch the timeline', len(set(widths)) == 1, widths)
    r.s.run(SCROLL_TO, 0)
    r.s.run(RELEASE, x + 200, y, {})

    if MACOS:
        # Fast swipes that carry on past each end, fingers still on the trackpad so a stretch holds.
        r.s.run('window.__nuzky.store.getState().setZoom(200)')
        clock.sleep(0.3)
        v = r.s.run(VIEW)
        last = v['scrollWidth'] - (v['right'] - v['left'])
        for edge, start, dx, reached, inside in (
                ('start', 100, 25, lambda s: s <= 0, lambda s: s >= 0),
                ('end', last - 100, -25, lambda s: s >= last - 1, lambda s: s <= last)):
            r.s.run(SCROLL_TO, start)
            clock.sleep(0.3)
            x, y = r.s.run(LANE_POINT)
            r.s.run(WATCH_FRAMES)
            swipe('began', x, y, dx // 10, 0)
            for _ in range(10):
                swipe('changed', x, y, dx, 0)
                clock.sleep(0.016)
            clock.sleep(0.2)
            r.shot(f'pulled-past-{edge}')
            swipe('ended', x, y)
            clock.sleep(0.3)
            frames = r.s.run('return window.__frames')
            r.check(f'the swipe reached the {edge}', any(reached(s) for s, _ in frames), (last, frames))
            r.check(f'swiping past the {edge} does not move the timeline off its edge',
                    all(inside(s) and abs(h - v['left']) < 1 for s, h in frames), (v['left'], last, sorted({tuple(f) for f in frames})))
