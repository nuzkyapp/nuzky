"""Look tiles show a frame the engine draws, not an imitation: a filter or log profile on the selected clip, the clip in
a Motion preset, a text style added at the playhead and the cover with its text in a look, each the very picture the
export draws once the tile is clicked; over the sample video while there is no clip or no picture to show them on.
Pointed at, Motion and text style tiles play frames the engine drew, a Motion preset its whole move sped up."""
import time

from e2e.caption_style_tiles import differs, image, same_as_export, shot, spread, window
from e2e.harness import FIXTURES, export, flow, unfold, wait

LIBRARY = 'aside[data-tour=library]'
INSPECTOR = 'aside[aria-label=Inspector]'
FILTERS = f'{LIBRARY} section[aria-label=Filters]'
LOG = f'{LIBRARY} section[aria-label="Log footage"]'
# The inspector's Motion section, which has no label of its own but its title.
MOTION = 'Motion'
COVER_TEXT = '[data-testid=cover-text-inspector]'
# The tile labelled `arguments[1]` in the element `arguments[0]` selects, or in the inspector's section of that title.
FIND = """const root = arguments[0] === 'Motion' ? [...document.querySelectorAll('aside[aria-label=Inspector] section')]
  .find((s) => s.querySelector('h3')?.textContent === 'Motion') : document.querySelector(arguments[0]);
const tile = root && [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === arguments[1]);"""
# A tile once every picture it shows is drawn: a split tile's picture as recorded, then with its look, and the frames it
# plays.
TILE = FIND + """
const imgs = tile ? [...tile.querySelectorAll('img[data-tile-at]')] : [];
const motion = tile?.querySelector('[data-tile-motion]');
return imgs.length && imgs.every((i) => i.complete && i.naturalWidth) ? {urls: imgs.map((i) => i.src), at: Number(imgs[imgs.length - 1].dataset.tileAt),
  box: [tile.getBoundingClientRect().width, tile.getBoundingClientRect().height],
  motion: motion ? {frames: Number(motion.dataset.tileMotion), url: getComputedStyle(motion).backgroundImage.slice(5, -2)} : null} : null;"""
LABELS = "return [...document.querySelectorAll(arguments[0] + ' button[aria-pressed]')].map((b) => b.textContent.trim())"
POINT = FIND + """
tile.scrollIntoView({block: 'center'});
tile.dispatchEvent(new PointerEvent(arguments[2] ? 'pointerover' : 'pointerout', {bubbles: true, pointerType: 'mouse', relatedTarget: document.body}));"""
CLICK = FIND + "\ntile.click()"
SHOW = FIND + "\ntile.scrollIntoView({block: 'center'})"
CLIP = 'return window.__nuzky.store.getState().snap.project.tracks[0].clips[0]'
TEXTS = """return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)
  .filter((c) => c.content.type === 'text').map((c) => ({font: c.content.style.fontFamily, animIn: c.animIn?.kind ?? null}))"""
COVER = """const p = window.__nuzky.store.getState().snap.project;
return (p.thumbnails ?? []).find((t) => t.format === 'cover_9x16') ?? null;"""


def tile(r, scope, label):
    return r.s.run(TILE, scope, label)


def drawn(r, scope, label, before=None):
    """The tile once its pictures are drawn, and when `before` is given, drawn again since."""
    return wait(lambda: (t := tile(r, scope, label)) and (before is None or t['urls'] != before['urls']) and t, 30, 0.2)


def tab(r, name):
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === arguments[0])?.click()", name)


def saturation(picture):
    """The mean spread between a pixel's strongest and weakest channel: 0 for grey."""
    from PIL import ImageStat
    return ImageStat.Stat(picture.convert('HSV')).mean[1]


def frames(motion):
    strip = image(motion['url'])
    w = strip.width // motion['frames']
    return [strip.crop((i * w, 0, (i + 1) * w, strip.height)) for i in range(motion['frames'])]


def as_export(r, name, shown, other, video):
    """The tile's picture against the export's frame at its moment, and another tile's against the same frame."""
    same, against = same_as_export(r, {'url': shown['urls'][-1], 'at': shown['at']}, video, name, {'url': other['urls'][-1]})
    return same < 0.002 and same < against / 4, {'tile': same, 'another': against}


@flow('look-tiles', 'Filter, log, Motion, text style and cover look tiles show the frame the export draws once clicked, over '
      'the sample video without a clip or a picture; pointed at, Motion and text style tiles play frames the engine drew')
def look_tiles(r):
    window(r, 1440, 900)

    # No clip and no picture: the looks over the sample video.
    tab(r, 'Filters')
    plain, mono = drawn(r, FILTERS, 'None'), drawn(r, FILTERS, 'Mono')
    if r.check('without a clip the filter tiles show the sample video', plain and mono and spread(image(plain['urls'][0])) > 25,
               plain and spread(image(plain['urls'][0]))):
        r.check('and Mono turns it grey in its look half', saturation(image(mono['urls'][1])) < 3 < saturation(image(plain['urls'][0])),
                [saturation(image(mono['urls'][1])), saturation(image(plain['urls'][0]))])
        shot(r, 'filters-sample')
    tab(r, 'Text')
    rise = drawn(r, LIBRARY, 'Rise')
    r.check('without a picture the text style tiles show the sample video under the text', rise and spread(image(rise['urls'][0])) > 25,
            rise and spread(image(rise['urls'][0])))

    # A clip of the user's: each look on it, at the playhead.
    r.import_media(FIXTURES / 'face-thumb.mp4')
    r.add_clip('face-thumb.mp4')
    clip = r.s.run(CLIP)
    r.seek(7_000_000)
    r.focus_clip(clip['id'])
    tab(r, 'Filters')
    mono = drawn(r, FILTERS, 'Mono', mono)
    warm = drawn(r, FILTERS, 'Warm')
    if not r.check('the filter tiles show the selected clip', mono and warm and mono['at'] == 7_000_000, mono and mono['at']):
        r.shot('filters-clip-missing')
        return
    shot(r, 'filters-clip')
    r.s.run(CLICK, FILTERS, 'Mono')
    r.check('Mono goes on the clip', wait(lambda: r.s.run(CLIP)['content']['adjust']['saturation'] == -1, 5))
    ok, seen = as_export(r, 'mono', mono, warm, export(r, 'mono.mp4'))
    r.check('a filter tile is the frame the export draws with the filter', ok, seen)

    # The log tiles drawn over Mono, then again over the clip's own colour once None is back.
    labels = r.s.run(LABELS, LOG)
    grey, other = drawn(r, LOG, 'Apple Log'), drawn(r, LOG, labels[-1])
    r.s.run(CLICK, FILTERS, 'None')
    wait(lambda: r.s.run(CLIP)['content']['adjust']['saturation'] == 0, 5)
    apple, other = drawn(r, LOG, 'Apple Log', grey), drawn(r, LOG, labels[-1], other)
    r.s.run(CLICK, LOG, 'Apple Log')
    r.check('Apple Log goes on the clip', wait(lambda: r.s.run(CLIP)['content'].get('log') == 'appleLog', 5))
    ok, seen = as_export(r, 'apple-log', apple, other, export(r, 'apple-log.mp4'))
    r.check(f'a log tile is the frame the export draws converted, against {labels[-1]}', ok, seen)
    shot(r, 'log-tiles')
    r.s.run(CLICK, LOG, 'Apple Log')
    wait(lambda: r.s.run(CLIP)['content'].get('log', 'none') == 'none', 5)

    # Motion: the clip where its picture is zoomed in most, playing the whole move sped up.
    unfold(r, 'Motion')
    push, pull, drift = drawn(r, MOTION, 'Push in'), drawn(r, MOTION, 'Pull out'), drawn(r, MOTION, 'Ken Burns')
    last = r.s.run("const c = arguments[0]; return Math.floor((2 * (Math.ceil((c.startUs + c.durationUs) * 30 / 1e6) - 1) * 1e6 + 30) / 60)", clip)
    if r.check('Push in shows the clip\'s last frame and Pull out its first', push and pull and drift and push['at'] == last and pull['at'] == 0,
               push and pull and [push['at'], pull['at'], last]):
        r.s.run(SHOW, MOTION, 'Push in')
        shot(r, 'motion-tiles')
        r.s.run(POINT, MOTION, 'Push in', True)
        playing = wait(lambda: (t := tile(r, MOTION, 'Push in')) and t['motion'] and t, 15, 0.1)
        if r.check('pointed at, Push in plays its whole 12 s move in 60 frames', playing and playing['motion']['frames'] == 60,
                   playing and playing['motion']):
            strip = frames(playing['motion'])
            first, end = strip[0], strip[-1]
            r.check('from the clip\'s framing to zoomed in', differs(first, end) > 0.05, differs(first, end))
            image(playing['motion']['url']).save(r.work / 'push-in-frames.jpg')
            r.shots.append('push-in-frames.jpg')
        r.s.run(POINT, MOTION, 'Push in', False)
        r.s.run(CLICK, MOTION, 'Push in')
        r.check('Push in goes on the clip', wait(lambda: len(r.s.run(CLIP)['keyframes']) == 2, 5))
        # Ken Burns at the same moment, zoomed in as far but drifted right: the check could fail.
        ok, seen = as_export(r, 'push-in', push, drift, export(r, 'push-in.mp4'))
        r.check('a Motion tile is the frame the export draws with the move, against Ken Burns', ok, seen)

    # A text style: its text added at the playhead with its animations, past its entry, as a click leaves it.
    tab(r, 'Text')
    rise, red = drawn(r, LIBRARY, 'Rise', rise), drawn(r, LIBRARY, 'Red')
    r.check('the text style tiles show the text over the clip past its entry', rise and red and rise['at'] == 7_300_000, rise and rise['at'])
    shot(r, 'text-tiles')
    r.s.run(POINT, LIBRARY, 'Rise', True)
    playing = wait(lambda: (t := tile(r, LIBRARY, 'Rise')) and t['motion'] and t, 15, 0.1)
    if r.check('pointed at, a text style tile plays the text sliding up', playing and playing['motion']['frames'] >= 20, playing and playing['motion']):
        strip = frames(playing['motion'])
        r.check('its frames move', differs(strip[0], strip[3]) > 0.001, differs(strip[0], strip[3]))
    r.s.run(POINT, LIBRARY, 'Rise', False)
    r.s.run(CLICK, LIBRARY, 'Rise')
    r.check('Rise adds its text with its animation', wait(lambda: r.s.run(TEXTS) == [{'font': 'Poppins', 'animIn': 'slideUp'}], 5), r.s.run(TEXTS))
    ok, seen = as_export(r, 'rise', rise, red, export(r, 'rise.mp4'))
    r.check('a text style tile is the frame the export draws with the new text', ok, seen)

    # A cover text's looks: the cover as its export draws it.
    r.s.run("[...document.querySelectorAll('button')].find((b) => b.getAttribute('aria-label') === 'Make a cover').click()")
    wait(lambda: r.s.run("return !!document.querySelector('[data-testid=cover-stage]')"), 10)
    r.seek(7_000_000)
    r.s.run("[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Add text')?.click()")
    boxed, big = drawn(r, COVER_TEXT, 'Yellow box'), drawn(r, COVER_TEXT, 'Big')
    if not r.check('a cover text\'s look tiles show the cover in each look', boxed and big and boxed['box'][1] > boxed['box'][0],
                   boxed and boxed['box']):
        r.shot('cover-looks-missing')
        return
    shot(r, 'cover-looks')
    r.s.run(CLICK, COVER_TEXT, 'Yellow box')
    r.check('Yellow box goes on the text', wait(lambda: (r.s.run(COVER) or {}).get('texts', [{}])[0].get('style', {}).get('background') == '#ffe14d', 5))
    png = r.work / 'cover.png'
    started = r.s.call('window.__nuzky.api.startCoverExport(arguments[0], arguments[1], arguments[2], arguments[3])',
                       'cover_9x16', str(png), False, r.state()['epoch'])
    job = started['ok'] and wait(lambda: (j := r.s.run('return window.__nuzky.store.getState().jobs[arguments[0]] ?? null', started['value']))
                                 and j['status'] != 'running' and j, 120)
    if r.check('the cover exports', job and job['status'] == 'done' and png.exists(), job or started):
        from PIL import Image
        shown = image(boxed['urls'][0])
        exported = Image.open(png).convert('RGB').resize(shown.size, Image.LANCZOS)
        shown.save(r.work / 'cover-tile.png')
        exported.save(r.work / 'cover-export-scaled.png')
        r.shots += ['cover-tile.png', 'cover-export-scaled.png']
        same, against = differs(shown, exported), differs(image(big['urls'][0]), exported)
        print(f'  cover: the Yellow box tile differs from the exported cover in {same:.4f} of the picture, Big in {against:.4f}', flush=True)
        # The cover's renderer draws the tile at the tile's size, where the box's edges land up to a pixel from those of
        # the 1080 px export scaled down: a looser share than a frame's, still far from another look.
        r.check('a cover look tile is the cover its export draws', same < 0.01 and same < against / 10, {'tile': same, 'another': against})
    r.check('nothing shows an error', not r.errors(), r.errors())
