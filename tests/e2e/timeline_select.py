import time as clock

from e2e.harness import FIXTURES, flow, wait

SELECTION = 'return window.__nuzky.store.getState().selection'
TIME = 'return window.__nuzky.store.getState().timeUs'
FPS = 'return window.__nuzky.store.getState().snap.project.canvas.fps'
RECT = """const b = document.querySelector(`[data-clip-id='${arguments[0]}']`).getBoundingClientRect();
return [b.left, b.top, b.right, b.bottom];"""
# What a press at a point of the page lands on: empty lane space or something else.
EMPTY = 'return document.elementFromPoint(arguments[0], arguments[1])?.hasAttribute("data-lane") ?? false'
# Presses at (arguments[0], arguments[1]) with the modifier keys in arguments[2] and moves through the points of
# arguments[3], without letting go.
PRESS = """const [x, y, keys, path] = arguments;
const at = (type, x, y) => new PointerEvent(type, Object.assign({bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y}, keys));
document.elementFromPoint(x, y).dispatchEvent(at('pointerdown', x, y));
for (const [px, py] of path) window.dispatchEvent(at('pointermove', px, py));"""
RELEASE = """const [x, y, keys] = arguments;
window.dispatchEvent(new PointerEvent('pointerup', Object.assign({bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y}, keys)));"""
BOX = "return !!document.querySelector('[data-box]')"
# The timeline scroller's client box and scroll position, and a way to scroll it.
VIEW = """const el = document.querySelector('[data-ruler]').closest('.overflow-auto'); const r = el.getBoundingClientRect();
return [r.left, r.top, r.left + el.clientWidth, r.top + el.clientHeight, el.scrollLeft];"""
SCROLL_TO = "document.querySelector('[data-ruler]').closest('.overflow-auto').scrollLeft = arguments[0]"
CUT = 'return window.__nuzky.store.getState().cut'
HOVER_UNDO = """document.querySelector('[data-peek-button=undo]').dispatchEvent(new PointerEvent(arguments[0] ? 'pointerover' : 'pointerout',
  {bubbles: true, pointerId: 1, relatedTarget: arguments[0] ? null : document.body}));"""
PEEK = "return document.querySelector('[data-testid=history-peek]')?.innerText ?? null"
CAPTION = """window.__nuzky.store.getState().edit({type: 'addText', startUs: arguments[0], text: 'Caption',
  style: {fontSize: 64, color: '#ffffff', bold: false, strokeWidth: 0, strokeColor: '#000000'}})"""


@flow('timeline_select', 'A click on empty timeline space, below the tracks too, moves the playhead there and clears the '
      'selection; a drag from empty space selects the clips its box touches, Shift adds to the selection, Esc puts it back')
def timeline_select(r):
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4')
    for name in ('talk.mp4', 'wide.mp4'):
        r.add_clip(name)
    r.s.call(CAPTION, 500_000)
    caption = wait(lambda: next((t['clips'][0]['id'] for t in r.state()['tracks'] if t['kind'] == 'text' and t['clips']), None))
    first, second = (c['id'] for c in r.track())
    r.s.run('window.__nuzky.store.getState().setZoom(60)')
    clock.sleep(0.5)
    fps = r.s.run(FPS)
    rect = lambda clip: r.s.run(RECT, clip)
    a, b = rect(first), rect(second)
    below = a[3] + 20
    r.check('the space below the last track is empty lane space', r.s.run(EMPTY, a[0] + 30, below), below)

    # A click below the tracks, 1.2 s into the first clip.
    r.s.run('window.__nuzky.store.getState().select([arguments[0]])', caption)
    x = a[0] + 72
    r.s.run(PRESS, x, below, {}, [])
    r.s.run(RELEASE, x, below, {})
    expected = (x - a[0]) / 60 * 1_000_000
    landed = wait(lambda: abs(r.s.run(TIME) - expected) < 1_000_000 / fps + 20_000, 5)
    r.check('a click below the tracks moves the playhead to that point', landed, (r.s.run(TIME), expected))
    r.check('and lands on a frame', r.s.run(TIME) in [round(i * 1_000_000 / fps) for i in range(5 * fps)], r.s.run(TIME))
    r.check('and clears the selection', r.s.run(SELECTION) == [], r.s.run(SELECTION))

    # A click on a clip selects it and leaves the playhead alone.
    before = r.s.run(TIME)
    r.s.run(PRESS, a[0] + 20, (a[1] + a[3]) / 2, {}, [])
    r.s.run(RELEASE, a[0] + 20, (a[1] + a[3]) / 2, {})
    r.check('a click on a clip selects it', wait(lambda: r.s.run(SELECTION) == [first], 5), r.s.run(SELECTION))
    r.check('and does not move the playhead', r.s.run(TIME) == before, r.s.run(TIME))

    # A box from below the tracks up into both main-track clips, short of the caption track.
    start = (a[0] + 10, below)
    path = [(start[0] + 20, below - 10), (b[0] + 30, a[1] + 10)]
    r.s.run(PRESS, *start, {}, path)
    r.check('dragging from empty space draws a box', wait(lambda: r.s.run(BOX), 5))
    r.check('the box selects both video clips it touches, not the caption above it',
            wait(lambda: sorted(r.s.run(SELECTION)) == sorted([first, second]), 5), r.s.run(SELECTION))
    r.shot('box')
    r.s.run(RELEASE, *path[-1], {})
    clock.sleep(0.3)
    r.check('letting go hides the box and keeps the selection',
            not r.s.run(BOX) and sorted(r.s.run(SELECTION)) == sorted([first, second]), r.s.run(SELECTION))
    r.check('a box drag does not move the playhead', r.s.run(TIME) == before, r.s.run(TIME))

    # Shift adds what the box touches; Esc in the middle puts the selection back.
    c = rect(caption)
    lane = (c[2] + 40, (c[1] + c[3]) / 2)
    r.check('the caption track has empty space after the caption', r.s.run(EMPTY, *lane), lane)
    r.s.run(PRESS, *lane, {'shiftKey': True}, [(lane[0] - 20, lane[1]), (c[2] - 5, lane[1] + 2)])
    r.check('Shift and a box over the caption add it to the selection',
            wait(lambda: sorted(r.s.run(SELECTION)) == sorted([first, second, caption]), 5), r.s.run(SELECTION))
    r.key('Escape')
    r.s.run(RELEASE, c[2] - 5, lane[1] + 2, {})
    clock.sleep(0.3)
    r.check('Esc in the middle of a box puts the selection back',
            not r.s.run(BOX) and sorted(r.s.run(SELECTION)) == sorted([first, second]), r.s.run(SELECTION))

    # A selected transition comes back too: it is selected apart from the clips.
    r.s.run('window.__nuzky.store.getState().selectCut(arguments[0])', second)
    r.s.run(PRESS, *start, {}, path)
    r.key('Escape')
    r.s.run(RELEASE, *path[-1], {})
    clock.sleep(0.3)
    r.check('Esc in the middle of a box keeps a selected transition selected', r.s.run(CUT) == second, r.s.run(CUT))
    # A box that replaces the selection takes a selected transition out of it too, even when it touches no clip.
    r.s.run(PRESS, start[0], below - 10, {}, [(start[0] + 40, below + 6)])
    r.s.run(RELEASE, start[0] + 40, below + 6, {})
    clock.sleep(0.3)
    r.check('a box over empty space clears a selected transition', r.s.run(CUT) is None and r.s.run(SELECTION) == [],
            [r.s.run(CUT), r.s.run(SELECTION)])

    # Undo's preview draws an earlier project, whose clips a box would select; it waits while a box is drawn.
    r.s.run(PRESS, *start, {}, path)
    r.s.run(HOVER_UNDO, True)
    clock.sleep(1)
    r.check('resting on Undo during a box shows no preview', r.s.run(PEEK) is None, r.s.run(PEEK))
    r.s.run(HOVER_UNDO, False)
    r.s.run(RELEASE, *path[-1], {})

    # Zoomed in, the second clip is out of view; holding the box at the right edge scrolls the timeline on to it.
    r.s.run('window.__nuzky.store.getState().select([]); window.__nuzky.store.getState().setZoom(200)')
    clock.sleep(0.5)
    r.s.run(SCROLL_TO, 0)
    view = r.s.run(VIEW)
    a = rect(first)
    r.check('zoomed in, the second clip starts past the right edge', rect(second)[0] > view[2], (rect(second), view))
    edge = (view[2] - 4, a[1] + 10)
    r.s.run(PRESS, a[0] + 100, a[3] + 16, {}, [(a[0] + 120, a[3] + 16), edge])
    reached = wait(lambda: second in r.s.run(SELECTION), 15)
    r.check('holding the box at the right edge scrolls the timeline until it reaches the second clip', reached,
            (r.s.run(SELECTION), r.s.run(VIEW)))
    r.shot('box-scrolled')
    r.s.run(RELEASE, *edge, {})

    # While playing the playhead keeps itself in view, but not during a box, which would then jerk back and forth.
    r.s.run(SCROLL_TO, 0)
    r.seek(0)
    r.s.run('window.__nuzky.store.getState().togglePlay()')
    r.check('playback runs', wait(lambda: r.s.run('return window.__nuzky.store.getState().playing'), 5))
    r.s.run(PRESS, a[0] + 100, a[3] + 16, {}, [(a[0] + 300, a[1] + 10)])
    wait(lambda: r.s.run(BOX), 5)
    r.seek(16_000_000)
    clock.sleep(0.6)
    r.check('during a box the playing playhead does not scroll the timeline to itself', r.s.run(VIEW)[4] == 0, r.s.run(VIEW))
    r.s.run(RELEASE, a[0] + 300, a[1] + 10, {})
    r.s.run('window.__nuzky.store.getState().togglePlay()')
    r.check('nothing in the app failed', not r.errors(), r.errors())


@flow('timeline_move', 'Dragging one of several selected captions moves them all by the same time as one undo step and keeps '
      'them selected; when one would land on another caption they all go onto one new track right above, and a selected '
      'main-track clip stays in its place')
def timeline_move(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    segment = lambda start, text: {'startUs': start, 'endUs': start + 600_000, 'text': text, 'words': []}
    r.s.call("window.__nuzky.store.getState().edit({type: 'addCaptions', segments: arguments[0],"
             " style: {fontSize: 60, color: '#ffffff'}})",
             [segment(1_000_000, 'One'), segment(1_600_000, 'Two'), segment(2_200_000, 'Three'), segment(4_000_000, 'Four')])
    captions = lambda: {c['text']: (t['id'], c['startUs']) for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']}
    wait(lambda: len(captions()) == 4, 5)
    ids = {c['text']: c['id'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']}
    track = captions()['One'][0]
    video = r.track()[0]
    r.s.run('window.__nuzky.store.getState().setZoom(100)')
    r.s.run("document.querySelector('[aria-label=\"Snapping on\"]').click()")
    r.check('snapping turns off', wait(lambda: r.s.run("return !!document.querySelector('[aria-label=\"Snapping off\"]')"), 5))
    clock.sleep(0.5)
    middle = lambda clip: (lambda b: ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2))(r.s.run(RECT, clip))
    click = lambda clip, keys: (r.s.run(PRESS, *middle(clip), keys, []), r.s.run(RELEASE, *middle(clip), keys))

    click(ids['One'], {})
    click(ids['Two'], {'shiftKey': True})
    click(ids['Three'], {'shiftKey': True})
    picked = sorted(ids[t] for t in ('One', 'Two', 'Three'))
    r.check('Shift-clicks select three captions', wait(lambda: sorted(r.s.run(SELECTION)) == picked, 5), r.s.run(SELECTION))

    # Grabbing the middle one and moving it 50 px, half a second at this zoom, takes the other two along.
    x, y = middle(ids['Two'])
    r.s.run(PRESS, x, y, {}, [(x + 10, y), (x + 50, y)])
    clock.sleep(0.3)
    r.shot('group-move')
    r.s.run(RELEASE, x + 50, y, {})
    moved = {'One': (track, 1_500_000), 'Two': (track, 2_100_000), 'Three': (track, 2_700_000), 'Four': (track, 4_000_000)}
    r.check('every selected caption moves half a second on its track, the one not selected stays',
            wait(lambda: captions() == moved, 5), captions())
    r.check('the three captions stay selected', sorted(r.s.run(SELECTION)) == picked, r.s.run(SELECTION))

    # With the video selected too, a drag a second on would put Three over Four: the three go onto one new track
    # right above the captions, keeping their offsets, and the magnetic main track stays as it was.
    click(video['id'], {'shiftKey': True})
    wait(lambda: video['id'] in r.s.run(SELECTION), 5)
    x, y = middle(ids['Three'])
    r.s.run(PRESS, x, y, {}, [(x + 10, y), (x + 100, y)])
    r.s.run(RELEASE, x + 100, y, {})
    wait(lambda: captions()['One'][1] == 2_500_000, 5)
    tracks = [t['id'] for t in r.state()['tracks']]
    now = captions()
    r.check('a group that would overlap a caption goes together onto a new track right above, a second later',
            [now[t][1] for t in ('One', 'Two', 'Three')] == [2_500_000, 3_100_000, 3_700_000]
            and len({now[t][0] for t in ('One', 'Two', 'Three')}) == 1
            and tracks.index(now['One'][0]) == tracks.index(track) + 1 and now['Four'] == (track, 4_000_000), (now, tracks))
    r.check('the selected main-track clip stays where it was', r.track()[0]['startUs'] == video['startUs'] and len(r.track()) == 1,
            r.track())
    r.check('and everything stays selected', sorted(r.s.run(SELECTION)) == sorted(picked + [video['id']]), r.s.run(SELECTION))

    r.key('z', ctrlKey=True)
    r.check('one undo puts the three back on the captions track', wait(lambda: captions() == moved, 5), captions())

    # With only the main-track clip selected beside it, a caption dragged up past the tracks goes onto a new track as
    # it would alone, and the main-track clip stays; dragged along its track it moves in time only.
    click(ids['Four'], {})
    click(video['id'], {'shiftKey': True})
    pair = sorted([ids['Four'], video['id']])
    wait(lambda: sorted(r.s.run(SELECTION)) == pair, 5)
    x, y = middle(ids['Four'])
    r.s.run(PRESS, x, y, {}, [(x + 10, y), (x + 30, y - 80)])
    r.s.run(RELEASE, x + 30, y - 80, {})
    r.check('a caption selected with the main-track clip and dropped above the tracks goes onto a new track 0.3 s later',
            wait(lambda: captions()['Four'][0] not in (track, video['id']) and captions()['Four'][1] == 4_300_000, 5), captions())
    r.check('the main-track clip stays where it was', [(c['id'], c['startUs']) for c in r.track()] == [(video['id'], video['startUs'])],
            r.track())
    r.key('z', ctrlKey=True)
    wait(lambda: captions()['Four'] == (track, 4_000_000), 5)
    x, y = middle(ids['Four'])
    r.s.run(PRESS, x, y, {}, [(x + 10, y), (x + 30, y)])
    r.s.run(RELEASE, x + 30, y, {})
    r.check('dragged along its track it moves 0.3 s on it',
            wait(lambda: captions()['Four'] == (track, 4_300_000), 5), captions())
    r.check('and both stay selected', sorted(r.s.run(SELECTION)) == pair, r.s.run(SELECTION))

    # Alt+→ on one of several selected captions moves them all a frame, as a drag does.
    trio = sorted(ids[t] for t in ('One', 'Two', 'Three'))
    r.s.call('window.__nuzky.store.getState().select(arguments[0])', trio)
    r.s.run("document.querySelector(`[data-clip-id='${arguments[0]}']`).focus()", ids['Two'])
    frame = round(1_000_000 / r.s.run(FPS))
    r.key('ArrowRight', altKey=True)
    nudged = {'One': (track, 1_500_000 + frame), 'Two': (track, 2_100_000 + frame), 'Three': (track, 2_700_000 + frame),
              'Four': (track, 4_300_000)}
    r.check('Alt+→ moves every selected caption a frame on its track', wait(lambda: captions() == nudged, 5), captions())
    r.check('and they stay selected', sorted(r.s.run(SELECTION)) == trio, r.s.run(SELECTION))

    # Alone, a caption stops at its neighbour: a second to the right takes Three only up to Four.
    r.s.call('window.__nuzky.store.getState().select(arguments[0])', [ids['Three']])
    r.s.run("document.querySelector(`[data-clip-id='${arguments[0]}']`).focus()", ids['Three'])
    r.key('ArrowRight', altKey=True, shiftKey=True)
    r.check('Alt+Shift+→ on one caption stops it where Four starts',
            wait(lambda: captions()['Three'] == (track, 3_700_000), 5), captions())
    r.check('nothing in the app failed', not r.errors(), r.errors())


@flow('timeline_move_main', 'Dragging one of several selected main-track clips moves them all: they go in together, back to '
      'back in their order, where the grabbed one is dropped, the selected caption keeps its place over them, everything '
      'stays selected and one undo puts it back')
def timeline_move_main(r):
    r.import_media(FIXTURES / 'wide.mp4', FIXTURES / 'talk.mp4')
    for name in ('wide.mp4', 'talk.mp4', 'wide.mp4'):
        r.add_clip(name)
    talk = r.track()[1]
    r.s.call("window.__nuzky.store.getState().edit({type: 'splitClip', clipId: arguments[0], atUs: arguments[1]})",
             talk['id'], talk['startUs'] + talk['durationUs'] // 2)
    wait(lambda: len(r.track()) == 4, 5)
    first, second, third, fourth = (c['id'] for c in r.track())
    starts = {c['id']: c['startUs'] for c in r.track()}
    r.s.call(CAPTION, starts[third] + 200_000)
    caption = wait(lambda: next((c['id'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']), None))
    caption_at = lambda: next(c['startUs'] for t in r.state()['tracks'] for c in t['clips'] if c['id'] == caption)
    order = lambda: [c['id'] for c in r.track()]
    r.s.run('window.__nuzky.store.getState().setZoom(28)')
    r.seek(0)
    clock.sleep(0.5)
    middle = lambda clip: (lambda b: ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2))(r.s.run(RECT, clip))
    click = lambda clip, keys: (r.s.run(PRESS, *middle(clip), keys, []), r.s.run(RELEASE, *middle(clip), keys))

    click(third, {})
    click(fourth, {'shiftKey': True})
    click(caption, {'shiftKey': True})
    picked = sorted([third, fourth, caption])
    r.check('Shift-clicks select the last two main-track clips and the caption over the first of them',
            wait(lambda: sorted(r.s.run(SELECTION)) == picked, 5), r.s.run(SELECTION))
    r.shot('selected')

    # Grabbing the third clip and dropping it at the start takes the fourth along right behind it.
    x, y = middle(third)
    to = x - starts[third] / 1_000_000 * 28 - 10
    r.s.run(PRESS, x, y, {}, [(x - 10, y), (to, y)])
    clock.sleep(0.3)
    r.shot('dragging')
    r.s.run(RELEASE, to, y, {})
    r.check('the two selected clips go in together at the start, in their order',
            wait(lambda: order() == [third, fourth, first, second], 5), order())
    r.check('the selected caption moves by the same time and stays over the clip it was on',
            wait(lambda: caption_at() == 200_000, 5), (caption_at(), r.track()))
    r.check('everything stays selected', sorted(r.s.run(SELECTION)) == picked, r.s.run(SELECTION))
    r.shot('dropped')
    r.s.run(HOVER_UNDO, True)
    r.check('Undo names the move', wait(lambda: 'Move clips' in (r.s.run(PEEK) or ''), 5), r.s.run(PEEK))
    r.s.run(HOVER_UNDO, False)

    r.key('z', ctrlKey=True)
    r.check('one undo puts the clips and the caption back',
            wait(lambda: order() == [first, second, third, fourth] and caption_at() == starts[third] + 200_000, 5),
            (order(), caption_at()))

    # Clips apart from each other gather: the first and the third, the third grabbed and dropped past the end.
    click(first, {})
    click(third, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == sorted([first, third]), 5)
    x, y = middle(third)
    end = middle(fourth)[0] + 400
    r.s.run(PRESS, x, y, {}, [(x + 10, y), (end, y)])
    r.s.run(RELEASE, end, y, {})
    r.check('clips apart from each other go in together at the end, in their order',
            wait(lambda: order() == [second, fourth, first, third], 5), order())
    r.check('and the caption, not selected, stays', caption_at() == starts[third] + 200_000, caption_at())
    r.key('z', ctrlKey=True)
    wait(lambda: order() == [first, second, third, fourth], 5)

    # A selected caption 8 s in can move only 8 s earlier, so the two clips dropped at the start go in right after the
    # first clip, and the caption moves by the same time.
    r.s.call(CAPTION, 8_000_000)
    early = wait(lambda: next((c['id'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips'] if c['id'] != caption), None))
    click(third, {})
    click(fourth, {'shiftKey': True})
    click(early, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == sorted([third, fourth, early]), 5)
    x, y = middle(third)
    to = x - starts[third] / 1_000_000 * 28 - 10
    r.s.run(PRESS, x, y, {}, [(x - 10, y), (to, y)])
    r.s.run(RELEASE, to, y, {})
    early_at = lambda: next(c['startUs'] for t in r.state()['tracks'] for c in t['clips'] if c['id'] == early)
    r.check('with a selected caption near the start, the clips go in as early as the caption can follow them',
            wait(lambda: order() == [first, third, fourth, second]
                 and early_at() == 8_000_000 + starts[second] - starts[third], 5), (order(), early_at()))
    r.key('z', ctrlKey=True)
    wait(lambda: order() == [first, second, third, fourth], 5)

    click(fourth, {})
    click(second, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == sorted([second, fourth]), 5)
    x, y = middle(third)
    to = middle(first)[0] - 40
    r.s.run(PRESS, x, y, {}, [(x - 10, y), (to, y)])
    r.s.run(RELEASE, to, y, {})
    r.check('a clip outside the selection moves alone and becomes the selection',
            wait(lambda: order() == [third, first, second, fourth] and r.s.run(SELECTION) == [third], 5),
            (order(), r.s.run(SELECTION)))

    # A transition between the moved clips keeps its length, also when a short clip sits before the second one while
    # they go in one by one.
    end = next(c for c in r.track() if c['id'] == first)
    r.s.call("window.__nuzky.store.getState().edit({type: 'splitClip', clipId: arguments[0], atUs: arguments[1]})",
             first, end['startUs'] + end['durationUs'] - 300_000)
    wait(lambda: len(r.track()) == 5, 5)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setTransition', clipId: arguments[0],"
             " transition: {kind: 'dissolve', durationUs: 1000000}})", fourth)
    transition = lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks"
                                 ".find((t) => t.id === 'main').clips.find((c) => c.id === arguments[0]).transitionIn", fourth)
    wait(lambda: transition() is not None, 5)
    click(second, {})
    click(fourth, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == sorted([second, fourth]), 5)
    x, y = middle(second)
    to = x - next(c['startUs'] for c in r.track() if c['id'] == second) / 1_000_000 * 28 - 10
    r.s.run(PRESS, x, y, {}, [(x - 10, y), (to, y)])
    r.s.run(RELEASE, to, y, {})
    r.check('the two clips go in together at the start', wait(lambda: order()[:2] == [second, fourth], 5), order())
    r.check('and the transition between them stays 1 s long', (transition() or {}).get('durationUs') == 1_000_000, transition())
    r.check('nothing in the app failed', not r.errors(), r.errors())


ROW = """const b = document.querySelector(arguments[0]).getBoundingClientRect();
return [b.left, b.top, b.right, b.bottom];"""


@flow('timeline_lift_main', 'Dragging one of several selected main-track clips onto the lane above the main track or onto '
      'an overlay track takes them all there, keeping their times apart, the main track closes up, the selected caption '
      'moves with them, everything stays selected and one undo puts it back')
def timeline_lift_main(r):
    r.import_media(FIXTURES / 'wide.mp4', FIXTURES / 'talk.mp4')
    for name in ('wide.mp4', 'talk.mp4', 'wide.mp4'):
        r.add_clip(name)
    talk = r.track()[1]
    r.s.call("window.__nuzky.store.getState().edit({type: 'splitClip', clipId: arguments[0], atUs: arguments[1]})",
             talk['id'], talk['startUs'] + talk['durationUs'] // 2)
    wait(lambda: len(r.track()) == 4, 5)
    first, second, third, fourth = (c['id'] for c in r.track())
    starts = {c['id']: c['startUs'] for c in r.track()}
    durations = {c['id']: c['durationUs'] for c in r.track()}
    r.s.call(CAPTION, starts[third] + 200_000)
    caption = wait(lambda: next((c['id'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']), None))
    where = lambda: {c['id']: (t['id'], c['startUs']) for t in r.state()['tracks'] for c in t['clips']}
    order = lambda: [c['id'] for c in r.track()]
    r.s.run('window.__nuzky.store.getState().setZoom(28)')
    r.s.run("document.querySelector('[aria-label=\"Snapping on\"]').click()")
    r.check('snapping turns off', wait(lambda: r.s.run("return !!document.querySelector('[aria-label=\"Snapping off\"]')"), 5))
    r.seek(0)
    clock.sleep(0.5)
    middle = lambda clip: (lambda b: ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2))(r.s.run(RECT, clip))
    click = lambda clip, keys: (r.s.run(PRESS, *middle(clip), keys, []), r.s.run(RELEASE, *middle(clip), keys))

    click(first, {})
    click(third, {'shiftKey': True})
    click(caption, {'shiftKey': True})
    picked = sorted([first, third, caption])
    r.check('Shift-clicks select the first and third main-track clips and the caption over the third',
            wait(lambda: sorted(r.s.run(SELECTION)) == picked, 5), r.s.run(SELECTION))

    # The third clip dragged a second later onto the lane above the main track takes the first along, a second later
    # too, with the second clip's time still between them.
    x, y = middle(third)
    lane = r.s.run(ROW, '[data-testid=overlay-lane]')
    to = (x + 28, (lane[1] + lane[3]) / 2)
    r.s.run(PRESS, x, y, {}, [(x, y - 10), to])
    clock.sleep(0.3)
    r.shot('lift-dragging')
    bar = r.s.run("const b = document.querySelector('[data-testid=track-gap]')?.getBoundingClientRect(); return b && b.width")
    span = (starts[third] + durations[third] - starts[first]) / 1_000_000 * 28
    r.check('while dragging, the bar where the new track goes spans both clips with the time between them',
            bar is not None and abs(bar - span) < 2, (bar, span))
    r.s.run(RELEASE, *to, {})
    lifted = lambda: where().get(first, ('main',))[0] != 'main' and where().get(third, ('main',))[0] != 'main'
    r.check('both clips leave the main track for one new track', wait(lifted, 5), where())
    now = where()
    tracks = [t['id'] for t in r.state()['tracks']]
    layer = now[first][0]
    r.check('the new track sits right above the main track and holds both clips a second later',
            now[third][0] == layer and tracks.index(layer) == tracks.index('main') + 1
            and now[first][1] == starts[first] + 1_000_000 and now[third][1] == starts[third] + 1_000_000, (now, tracks))
    r.check('the main track closes up behind them', order() == [second, fourth]
            and [c['startUs'] for c in r.track()] == [0, durations[second]], r.track())
    r.check('the selected caption moves a second later with them', now[caption][1] == starts[third] + 1_200_000, now[caption])
    r.check('everything stays selected', sorted(r.s.run(SELECTION)) == picked, r.s.run(SELECTION))
    r.shot('lifted')
    r.s.run(HOVER_UNDO, True)
    r.check('Undo names the move', wait(lambda: 'Move clips' in (r.s.run(PEEK) or ''), 5), r.s.run(PEEK))
    r.s.run(HOVER_UNDO, False)
    r.key('z', ctrlKey=True)
    r.check('one undo puts the clips and the caption back',
            wait(lambda: order() == [first, second, third, fourth] and where()[caption][1] == starts[third] + 200_000, 5),
            (order(), where()))

    # With an overlay track there, the second and the fourth dropped on its row go onto it, where it is free.
    r.s.call("window.__nuzky.store.getState().edit({type: 'addOverlay', assetId: arguments[0], startUs: arguments[1]})",
             next(a['id'] for a in r.state()['assets'] if a['name'].startswith('wide')), 60_000_000)
    overlay = wait(lambda: next((t['id'] for t in r.state()['tracks'] if t['kind'] == 'video' and t['id'] != 'main'), None), 5)
    r.seek(0)
    clock.sleep(0.5)
    click(second, {})
    click(fourth, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == sorted([second, fourth]), 5)
    x, y = middle(second)
    row = r.s.run(ROW, f"[data-track-id='{overlay}']")
    r.s.run(PRESS, x, y, {}, [(x, y - 10), (x, (row[1] + row[3]) / 2)])
    r.s.run(RELEASE, x, (row[1] + row[3]) / 2, {})
    r.check('dropped on an overlay track, the two clips go onto it at their own times',
            wait(lambda: where()[second] == (overlay, starts[second]) and where()[fourth] == (overlay, starts[fourth]), 5),
            where())
    r.check('and the main track closes up', order() == [first, third], order())
    r.check('nothing in the app failed', not r.errors(), r.errors())


TOP_ROW = """const el = document.querySelector('[data-timeline]');
const top = document.querySelector(`[data-track-id='${arguments[0]}']`).getBoundingClientRect().top;
el.scrollTop += top - el.getBoundingClientRect().top - 32;"""
GHOSTS = "return document.querySelectorAll(`[data-track-id='${arguments[0]}'] .opacity-85`).length"


@flow('timeline_move_layer', 'Several selected clips of an upper layer, picked with Shift-clicks or a box, dragged onto another '
      'layer, above the tracks or between two layers go there together at their times, the ghost shows each of them, the '
      'selected caption follows in time, everything stays selected, one undo puts it back, and Alt+↑ moves them a layer')
def timeline_move_layer(r):
    r.import_media(FIXTURES / 'wide.mp4', FIXTURES / 'talk.mp4')
    for name in ('wide.mp4', 'talk.mp4', 'wide.mp4'):
        r.add_clip(name)
    first, second, third = (c['id'] for c in r.track())
    starts = {c['id']: c['startUs'] for c in r.track()}
    tracks = lambda: [t['id'] for t in r.state()['tracks']]
    where = lambda: {c['id']: (t['id'], c['startUs']) for t in r.state()['tracks'] for c in t['clips']}
    # Duplicate as layer: the first and third clips onto one layer, then the second onto a layer under it.
    r.s.call("window.__nuzky.store.getState().edit({type: 'duplicateAsLayer', clipIds: arguments[0]})", [first, third])
    wait(lambda: len(tracks()) == 2, 5)
    r.s.call("window.__nuzky.store.getState().edit({type: 'duplicateAsLayer', clipIds: arguments[0]})", [second])
    wait(lambda: len(tracks()) == 3, 5)
    upper, lower = tracks()[2], tracks()[1]
    one, three = (c['id'] for c in r.track(upper))
    two = r.track(lower)[0]['id']
    r.s.call(CAPTION, starts[third] + 200_000)
    caption = wait(lambda: next((c['id'] for t in r.state()['tracks'] if t['kind'] == 'text' for c in t['clips']), None))
    r.s.run('window.__nuzky.store.getState().setZoom(28)')
    r.s.run("document.querySelector('[aria-label=\"Snapping on\"]').click()")
    r.check('snapping turns off', wait(lambda: r.s.run("return !!document.querySelector('[aria-label=\"Snapping off\"]')"), 5))
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(0)
    clock.sleep(0.5)
    middle = lambda clip: (lambda b: ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2))(r.s.run(RECT, clip))
    click = lambda clip, keys: (r.s.run(PRESS, *middle(clip), keys, []), r.s.run(RELEASE, *middle(clip), keys))
    row = lambda track: r.s.run(ROW, f"[data-track-id='{track}']")
    before = where()

    click(one, {})
    click(three, {'shiftKey': True})
    click(caption, {'shiftKey': True})
    picked = sorted([one, three, caption])
    r.check('Shift-clicks select both copies on the layer and the caption',
            wait(lambda: sorted(r.s.run(SELECTION)) == picked, 5), r.s.run(SELECTION))
    r.shot('selected')

    # The third copy dragged straight down onto the lower layer takes the first along; they fit around the copy there.
    x, y = middle(three)
    to = (x, (row(lower)[1] + row(lower)[3]) / 2)
    r.s.run(PRESS, x, y, {}, [(x, y + 10), to])
    clock.sleep(0.3)
    r.shot('dragging-onto-layer')
    r.check('while dragging, the lower layer shows a ghost of each of the two copies', r.s.run(GHOSTS, lower) == 2,
            r.s.run(GHOSTS, lower))
    r.s.run(RELEASE, *to, {})
    r.check('both copies go onto the lower layer at their own times',
            wait(lambda: where()[one] == (lower, starts[first]) and where()[three] == (lower, starts[third]), 5), where())
    r.check('their empty layer goes, the copy there and the caption stay',
            upper not in tracks() and where()[two] == before[two] and where()[caption] == before[caption], (tracks(), where()))
    r.check('everything stays selected', sorted(r.s.run(SELECTION)) == picked, r.s.run(SELECTION))
    r.shot('onto-layer')
    r.s.run(HOVER_UNDO, True)
    r.check('Undo names the move', wait(lambda: 'Move clips' in (r.s.run(PEEK) or ''), 5), r.s.run(PEEK))
    r.s.run(HOVER_UNDO, False)
    r.key('z', ctrlKey=True)
    r.check('one undo puts them back on their layer', wait(lambda: where() == before, 5), where())

    # A box over the upper layer picks both copies; dragged a second later onto a spot the lower copy covers, they go
    # onto a new track right above it, and the caption, added with Shift, moves a second too.
    r.s.run('window.__nuzky.store.getState().select([])')
    band = row(upper)
    y = (band[1] + band[3]) / 2
    past = r.s.run(RECT, three)[2] + 40
    r.check('the box starts on empty space of the layer', r.s.run(EMPTY, past, y))
    r.s.run(PRESS, past, y, {}, [(past - 10, y), (middle(three)[0], y), (middle(one)[0], y + 4)])
    r.s.run(RELEASE, middle(one)[0], y + 4, {})
    r.check('the box selects both copies', wait(lambda: sorted(r.s.run(SELECTION)) == sorted([one, three]), 5), r.s.run(SELECTION))
    click(caption, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == picked, 5)
    x, y = middle(one)
    to = (x + 28, (row(lower)[1] + row(lower)[3]) / 2)
    r.s.run(PRESS, x, y, {}, [(x, y + 10), to])
    r.s.run(RELEASE, *to, {})
    moved = lambda: where()[one][0] not in (upper, lower) and where()[one][0] == where()[three][0]
    r.check('over the lower copy they go together onto a new track', wait(moved, 5), where())
    now = where()
    r.check('right above the lower layer, a second later, and nothing overlaps',
            tracks().index(now[one][0]) == tracks().index(lower) + 1 and now[one][1] == starts[first] + 1_000_000
            and now[three][1] == starts[third] + 1_000_000 and r.track(lower) == [c for c in r.track(lower) if c['id'] == two],
            (tracks(), now))
    r.check('the selected caption moves a second later on its own track',
            now[caption] == (before[caption][0], before[caption][1] + 1_000_000), now[caption])
    r.key('z', ctrlKey=True)
    wait(lambda: where() == before, 5)

    # Dropped on the line between the lower layer and the main track, they go under the lower copy. The timeline
    # scrolls so the upper layer sits right under the ruler and the line stays clear of the edge that scrolls on.
    r.s.run(TOP_ROW, upper)
    clock.sleep(0.3)
    click(one, {})
    click(three, {'shiftKey': True})
    wait(lambda: sorted(r.s.run(SELECTION)) == sorted([one, three]), 5)
    x, y = middle(one)
    line = (row(lower)[3] + row('main')[1]) / 2
    r.s.run(PRESS, x, y, {}, [(x, y + 10), (x, line)])
    clock.sleep(0.3)
    bar = r.s.run("const b = document.querySelector('[data-testid=track-gap]')?.getBoundingClientRect(); return b && b.width")
    span = (starts[third] - starts[first] + r.track(upper)[1]['durationUs']) / 1_000_000 * 28
    r.check('while dragging, the bar between the tracks spans both copies', bar is not None and abs(bar - span) < 2, (bar, span))
    r.shot('dragging-between')
    r.s.run(RELEASE, x, line, {})
    under = lambda: where()[one][0] not in (upper, lower) and where()[three][0] == where()[one][0]
    r.check('they go on a new track between the main track and the lower layer', wait(under, 5)
            and tracks().index(where()[one][0]) == 1 and tracks().index(lower) == 2, (tracks(), where()))
    r.shot('between')

    # Alt+↑ on one of them moves both a layer up, past the lower layer, and they stay selected.
    r.s.run("document.querySelector(`[data-clip-id='${arguments[0]}']`).focus()", one)
    r.key('ArrowUp', altKey=True)
    r.check('Alt+↑ moves both copies together onto a new track right above the lower layer',
            wait(lambda: where()[one][0] == where()[three][0] and tracks().index(where()[one][0]) == tracks().index(lower) + 1
                 and where()[one][1] == starts[first], 5), (tracks(), where()))
    r.check('and both stay selected', sorted(r.s.run(SELECTION)) == sorted([one, three]), r.s.run(SELECTION))
    r.check('the main track never changed', [c['id'] for c in r.track()] == [first, second, third], r.track())
    r.check('nothing in the app failed', not r.errors(), r.errors())
