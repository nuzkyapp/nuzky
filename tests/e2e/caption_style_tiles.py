"""Caption style tiles show a frame the engine draws, not an imitation: captions in the style over the user's own video
and words, in the canvas's shape, the very frame the export draws at that moment, or over the sample video and its words
while the project has no video or no transcript. Pointed at, a tile plays frames the engine drew. Animation tiles show
the clip half way through each animation the same way. Drawing them never holds up the UI."""
import base64, io, json, time

from e2e.harness import FIXTURES, export, flow, wait, webdriver
from e2e.karaoke import MODEL, export_frame, frame_at, karaoke_setup

LIBRARY = 'aside[data-tour=library]'
INSPECTOR = 'aside[aria-label=Inspector]'
TITLE_LOOKS = """return [...document.querySelectorAll('aside[aria-label=Inspector] button[aria-pressed][aria-label]')].filter((b) => b.textContent.trim() === 'Aa').map((b) => {
  const swatch = b.firstElementChild, look = swatch && getComputedStyle(swatch);
  return {name: b.getAttribute('aria-label'), text: b.textContent.trim(), look: look && [look.color, look.backgroundColor, look.fontFamily, look.fontWeight, look.webkitTextStroke].join()};
})"""
PICTURE = """const tile = [...document.querySelectorAll(arguments[0] + ' [data-style-tile], ' + arguments[0] + ' button[aria-pressed]')]
  .find((b) => b.textContent.trim() === arguments[1]);
const img = tile?.querySelector('img[data-tile-at]');
const motion = tile?.querySelector('[data-tile-motion]');
return tile ? {url: img?.complete && img.naturalWidth ? img.src : null, at: img ? Number(img.dataset.tileAt) : null,
  size: img ? [img.naturalWidth, img.naturalHeight] : null, box: [tile.getBoundingClientRect().width, tile.getBoundingClientRect().height],
  motion: motion ? {frames: Number(motion.dataset.tileMotion), url: getComputedStyle(motion).backgroundImage.slice(5, -2)} : null} : null;"""
DRAWN = """return [...document.querySelectorAll(arguments[0] + ' [data-style-tile]')].map((b) => {
  const img = b.querySelector('img[data-tile-at]');
  return [b.textContent.trim(), !!(img && img.complete && img.naturalWidth)]; });"""
OVER = """const tile = [...document.querySelectorAll(arguments[0] + ' [data-style-tile], ' + arguments[0] + ' button[aria-pressed]')]
  .find((b) => b.textContent.trim() === arguments[1]);
tile.scrollIntoView({block: 'center'});
tile.dispatchEvent(new PointerEvent('pointerover', {bubbles: true, pointerType: 'mouse'}));"""
OUT = """const tile = [...document.querySelectorAll(arguments[0] + ' [data-style-tile], ' + arguments[0] + ' button[aria-pressed]')]
  .find((b) => b.textContent.trim() === arguments[1]);
tile.dispatchEvent(new PointerEvent('pointerout', {bubbles: true, pointerType: 'mouse', relatedTarget: document.body}));"""
CLICK = """[...document.querySelectorAll(arguments[0] + ' [data-style-tile], ' + arguments[0] + ' button[aria-pressed]')]
  .find((b) => b.textContent.trim() === arguments[1]).click();"""
# Frames of the page longer than this mean the UI stood still.
GAPS = """window.__gaps = []; let last = performance.now();
const step = (now) => { window.__gaps.push(now - last); last = now; if (window.__gaps.length < 100000) requestAnimationFrame(step); };
requestAnimationFrame(step);"""
CAPTIONS = """const p = window.__nuzky.store.getState().snap.project;
const track = p.tracks.find((t) => t.kind === 'text' && t.name === 'Captions');
return track ? track.clips.map((c) => ({id: c.id, startUs: c.startUs, durationUs: c.durationUs, text: c.content.text,
  font: c.content.style.fontFamily ?? null})) : [];"""


def image(url):
    from PIL import Image
    return Image.open(io.BytesIO(base64.b64decode(url.split(',', 1)[1]))).convert('RGB')


def differs(a, b, threshold=40):
    """Share of pixels whose colour clearly differs once both are softened by 1.5 px: text drawn small and text drawn
    large then scaled down land up to a pixel apart and anti-alias their strokes differently, which is no difference
    to the eye, while another style's size, colour or box still is."""
    import numpy as np
    from PIL import ImageFilter
    a, b = (np.asarray(x.convert('RGB').filter(ImageFilter.GaussianBlur(1.5)), dtype=int) for x in (a, b))
    if a.shape != b.shape:
        return 1.0
    return float((np.abs(a - b).max(axis=2) > threshold).mean())


def halves(picture):
    """How far apart the colours of the picture's left and right quarters are, in levels of the channel that differs most."""
    from PIL import ImageStat
    w, h = picture.size
    left, right = (ImageStat.Stat(picture.convert('RGB').crop(box)).mean for box in ((0, 0, w // 4, h), (w - w // 4, 0, w, h)))
    return max(abs(x - y) for x, y in zip(left, right))


def spread(picture):
    """How much the picture's brightness varies: a video frame varies, an empty or flat one does not."""
    from PIL import ImageStat
    return ImageStat.Stat(picture.convert('L')).stddev[0]


def shot(r, name):
    """A screenshot once the tiles' pictures have faded in, which takes 180 ms."""
    time.sleep(0.4)
    r.shot(name)


def picture(r, place, name):
    return r.s.run(PICTURE, place, name)


def all_drawn(r, place, least):
    tiles = r.s.run(DRAWN, place)
    return len(tiles) >= least and all(d for _, d in tiles) and tiles


def window(r, width, height):
    webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
    wait(lambda: r.s.run('return window.innerWidth') == width, 5)
    time.sleep(1)


def captions_tab(r):
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions')?.click()")


def same_as_export(r, tile, video, name, other):
    """The tile's picture against the export's frame at its moment, scaled to the tile, and a tile of another style
    against the same frame, which must differ more: the check could fail."""
    from PIL import Image
    n, at = frame_at(tile['at'])
    frame = Image.open(export_frame(r, video, n, f'{name}-export')).convert('RGB')
    shown = image(tile['url'])
    shown.save(r.work / f'{name}-tile.png')
    r.shots.append(f'{name}-tile.png')
    scaled = frame.resize(shown.size, Image.LANCZOS)
    scaled.save(r.work / f'{name}-export-scaled.png')
    same, against = differs(shown, scaled), differs(image(other['url']), scaled)
    print(f'  {name}: tile at {tile["at"]} us, export frame {n} at {at} us; differs from the export in {same:.4f} of the picture, '
          f'another style in {against:.4f}', flush=True)
    return same, against


@flow('caption-style-tiles', 'Caption style tiles show the frame the export draws in the style, over the sample video before '
      'there is a transcript and over the user\'s own video and words after; pointed at they play frames the engine drew, '
      'and animation tiles show the clip half way through each animation', before=karaoke_setup, reuse_transcripts=True)
def caption_style_tiles(r):
    window(r, 1440, 900)
    r.s.run(GAPS)
    # A project without a video: the sample video and its words, in the canvas's shape.
    opened = time.time()
    captions_tab(r)
    tiles = wait(lambda: all_drawn(r, LIBRARY, 28), 30, 0.1)
    print(f'  28 tiles drawn {time.time() - opened:.2f} s after the Captions tab opened', flush=True)
    if not r.check('every built-in style\'s tile shows a picture over the sample video', tiles, r.s.run(DRAWN, LIBRARY)):
        r.shot('captions-tab-missing')
        return
    reel, boxed = picture(r, LIBRARY, 'Reel'), picture(r, LIBRARY, 'Yellow box')
    canvas = r.s.run("const c = window.__nuzky.store.getState().snap.project.canvas; return [c.width, c.height]")
    r.check('a tile\'s picture has the canvas\'s shape', abs(reel['size'][0] / reel['size'][1] - canvas[0] / canvas[1]) < 0.02,
            {'picture': reel['size'], 'canvas': canvas})
    sample = image(reel['url'])
    r.check('the sample video shows behind the captions', spread(sample) > 25, spread(sample))
    r.check('two styles draw different pictures', differs(sample, image(boxed['url'])) > 0.003, differs(sample, image(boxed['url'])))
    shot(r, 'captions-tab-sample')

    # The user's video, recognised: the tiles show it with its own words, from the playhead.
    r.import_media(FIXTURES / 'reel-2.mp4', FIXTURES / 'reel-3.mp4')
    r.add_clip('reel-2.mp4')
    r.seek(0)
    started = r.s.call(f"window.__nuzky.api.startTranscript('{MODEL}', 'cs', false, arguments[0])", r.state()['epoch'])
    job = started['ok'] and wait(lambda: (j := r.s.run("return window.__nuzky.store.getState().jobs[arguments[0]] ?? null", started['value']))
                                 and j['status'] != 'running' and j, 900, 1)
    if not r.check('the video is transcribed', job and job['status'] == 'done', job or started):
        return
    own = wait(lambda: (p := picture(r, LIBRARY, 'Reel')) and p['url'] and p['url'] != reel['url'] and p, 30, 0.2)
    r.check('the tiles show the user\'s video and words instead of the sample', own and differs(sample, image(own['url'])) > 0.2, own and differs(sample, image(own['url'])))
    shot(r, 'captions-tab-own-video')

    # The playhead on the second word of the first two Generate puts in one caption: the tile shows that caption, not
    # one that starts at the playhead's word, which Generate would never make.
    words = json.loads(r.s.call('window.__nuzky.api.transcriptView(3).then((v) => JSON.stringify(v.words))')['value'])
    second = words[1]
    r.seek((second['startUs'] + second['endUs']) // 2)
    print(f"  playhead on \"{second['text']}\", after \"{words[0]['text']}\"", flush=True)

    # Hormozi as Generate makes it: the export draws the very frame its tile shows.
    r.s.run(CLICK, LIBRARY, 'Hormozi')
    time.sleep(1.5)  # The tiles draw again for the playhead; the same caption may give the same frame.
    hormozi = wait(lambda: (p := picture(r, LIBRARY, 'Hormozi')) and p['url'] and p, 10)
    other = picture(r, LIBRARY, 'Reel')
    r.s.run("[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Generate captions')).click()")
    job = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'captions' and j['status'] != 'running'), None), 900, 1)
    if not r.check('captions are generated in Hormozi', job and job['status'] == 'done', job):
        return
    captions = r.s.run(CAPTIONS)
    r.check('the captions have Hormozi\'s font', captions and all(c['font'] == 'Montserrat' for c in captions), captions[:2])
    video = export(r, 'hormozi.mp4')
    same, against = same_as_export(r, hormozi, video, 'generate', other)
    r.check('the Captions tab\'s tile is the frame the export draws at its moment', same < 0.002 and same < against / 4,
            {'tile': same, 'another style': against})

    # A caption's inspector: its tiles restyle the captions on the timeline, again as the export draws them.
    caption = next(c for c in captions if c['startUs'] <= hormozi['at'] < c['startUs'] + c['durationUs'])
    # Opening the inspector draws 28 pictures; the page keeps drawing its frames meanwhile, scrolled or not.
    r.s.run('window.__gaps.length = 0')
    r.s.run("window.__nuzky.store.getState().select([arguments[0]])", caption['id'])
    opened = time.time()
    for _ in range(6):
        time.sleep(0.1)
        r.s.run("document.querySelector(arguments[0] + ' .overflow-y-scroll')?.scrollBy(0, 120)", INSPECTOR)
    drawn = wait(lambda: all_drawn(r, INSPECTOR, 28), 30, 0.1)
    print(f'  inspector: 28 tiles drawn {time.time() - opened:.2f} s after the caption was selected', flush=True)
    r.check('a caption\'s inspector shows every style over its video', drawn, r.s.run(DRAWN, INSPECTOR))
    time.sleep(0.3)
    gaps = r.s.run('return window.__gaps')
    print(f'  while the inspector opened, scrolled and drew: longest frames {[round(g) for g in sorted(gaps)[-5:]]} ms of {len(gaps)}', flush=True)
    r.check('opening and scrolling the styles never stalls the page', gaps and max(gaps) < 120, sorted(gaps)[-5:])
    (r.work / 'gaps-inspector.json').write_text(json.dumps(gaps))
    r.s.run("document.querySelector(arguments[0] + ' [data-style-tile]').scrollIntoView({block: 'start'})", INSPECTOR)
    time.sleep(0.3)
    shot(r, 'inspector-tiles')
    boxed = wait(lambda: (p := picture(r, INSPECTOR, 'Yellow box')) and p['url'] and p, 10)
    other = picture(r, INSPECTOR, 'Reel')
    r.s.run(CLICK, INSPECTOR, 'Yellow box')
    r.check('Yellow box goes to every caption', wait(lambda: all(c['font'] == 'Anton' for c in r.s.run(CAPTIONS)), 10), r.s.run(CAPTIONS)[:2])
    video = export(r, 'yellow-box.mp4')
    same, against = same_as_export(r, boxed, video, 'restyle', other)
    r.check('the inspector\'s tile is the frame the export draws at its moment', same < 0.002 and same < against / 4,
            {'tile': same, 'another style': against})

    # Pointed at, a tile plays frames the engine drew: Hormozi pops each caption in.
    r.s.run(OVER, INSPECTOR, 'Hormozi')
    pointed = time.time()
    playing = wait(lambda: (p := picture(r, INSPECTOR, 'Hormozi')) and p['motion'] and p, 10, 0.05)
    print(f'  Hormozi plays {time.time() - pointed:.2f} s after the pointer came, 0.15 s of it waiting for the pointer to rest'
          + (f', {playing["motion"]["frames"]} frames' if playing else ''), flush=True)
    if r.check('pointed at, the tile plays frames of the engine', playing and playing['motion']['frames'] >= 20, playing and playing['motion']):
        strip = image(playing['motion']['url'])
        w = strip.width // playing['motion']['frames']
        first, later = strip.crop((0, 0, w, strip.height)), strip.crop((w * 2, 0, w * 3, strip.height))
        r.check('its frames move: the caption pops in', differs(first, later) > 0.001, differs(first, later))
        strip.save(r.work / 'hormozi-frames.png')
        r.shots.append('hormozi-frames.png')
        r.shot('inspector-playing')
    r.s.run(OUT, INSPECTOR, 'Hormozi')
    r.check('leaving it shows the still again', wait(lambda: not picture(r, INSPECTOR, 'Hormozi')['motion'], 3))

    # The caption's animations, each drawn half way through.
    r.s.run(f"[...document.querySelectorAll('{INSPECTOR} [role=tab]')].find((t) => t.textContent.trim() === 'Animation')?.click()")
    fade = wait(lambda: (p := picture(r, INSPECTOR, 'Fade')) and p['url'] and p, 20, 0.2)
    zoom = wait(lambda: (p := picture(r, INSPECTOR, 'Zoom in')) and p['url'] and p, 20, 0.2)
    if r.check('animation tiles show the clip in the canvas\'s shape', fade and zoom, [fade, zoom]):
        # Half way a caption is half see-through in one and smaller in the other: small text, so a finer threshold.
        r.check('Fade and Zoom in draw the caption differently', differs(image(fade['url']), image(zoom['url']), 12) > 0.001,
                differs(image(fade['url']), image(zoom['url']), 12))
        r.s.run(OVER, INSPECTOR, 'Zoom in')
        moving = wait(lambda: (p := picture(r, INSPECTOR, 'Zoom in')) and p['motion'] and p, 10, 0.1)
        r.check('pointed at, an animation tile plays it', moving and moving['motion']['frames'] >= 10, moving and moving['motion'])
        shot(r, 'animation-tiles')
        r.s.run(OUT, INSPECTOR, 'Zoom in')

    # A title's styles: "Aa" in each, four to a row.
    r.s.run("document.querySelector('[role=tablist][aria-label=Library] [data-tab=text]').click()")
    preset = wait(lambda: r.s.run(f"return !!document.querySelector('{LIBRARY} [data-text-preset=\"Rise\"]')"), 10)
    r.s.run(f"document.querySelector('{LIBRARY} [data-text-preset=\"Rise\"]').click()")
    looks = wait(lambda: (t := r.s.run(TITLE_LOOKS)) and len(t) == 4 and t, 10) or r.s.run(TITLE_LOOKS)
    if r.check("a title's style tiles show Aa in each of its four quick styles", preset and looks
               and [t['name'] for t in looks] == ['Title', 'Yellow', 'Tall', 'Label'] and all(t['text'] == 'Aa' for t in looks), looks):
        r.check('Title and Yellow draw Aa differently', looks[0]['look'] != looks[1]['look'], looks)
        shot(r, 'title-tiles')

    # A cut's transitions, each drawn half way through, playing when pointed at.
    r.add_clip('reel-3.mp4')
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Transitions')?.click()")
    dissolve = wait(lambda: (p := picture(r, LIBRARY, 'Dissolve')) and p['url'] and p, 20, 0.2)
    slide = wait(lambda: (p := picture(r, LIBRARY, 'Slide left')) and p['url'] and p, 20, 0.2)
    if r.check('transition tiles show the cut half way through each transition', dissolve and slide, [dissolve, slide]):
        # Half way, Slide left shows the clip before on the left and the next on the right; Dissolve blends them evenly.
        apart = {'Slide left': halves(image(slide['url'])), 'Dissolve': halves(image(dissolve['url']))}
        r.check('half way through, Slide left shows the two clips side by side and Dissolve blends them',
                apart['Slide left'] > 10 and apart['Dissolve'] < 3, apart)
        shot(r, 'transition-tiles')
        r.s.run(OVER, LIBRARY, 'Slide left')
        moving = wait(lambda: (p := picture(r, LIBRARY, 'Slide left')) and p['motion'] and p, 10, 0.1)
        r.check('pointed at, a transition tile plays it', moving and moving['motion']['frames'] >= 10, moving and moving['motion'])
        r.s.run(OUT, LIBRARY, 'Slide left')

    # The smallest window still fits every tile in its column.
    r.s.run(f"[...document.querySelectorAll('{INSPECTOR} [role=tab]')].find((t) => t.textContent.trim() === 'Text')?.click()")
    window(r, 1024, 640)
    shot(r, 'inspector-1024')
    window(r, 1440, 900)
