import json, subprocess, time

from e2e.harness import CLI, FIXTURES, LINUX, _windows, flow, preview_crop, title_centred, title_place, unfold, wait, webdriver

# Nulls while the editor is still drawing after a reload.
SIZES = """const width = (e) => e ? Math.round(e.getBoundingClientRect().width) : null;
const timeline = document.querySelector('section[aria-label=Timeline]');
return {library: width(document.querySelector('[data-library-pane]')),
        rail: width(document.querySelector('[role=tablist][aria-label=Library]')),
        inspector: width(document.querySelector('aside[aria-label=Inspector]')),
        preview: width(document.querySelector('section[aria-label=Preview]')),
        timeline: timeline ? Math.round(timeline.getBoundingClientRect().height) : null,
        window: [window.innerWidth, window.innerHeight]};"""
GAP = "document.querySelector(`[role=separator][aria-label='Resize ${arguments[0]}']`)"
DRAG = GAP + """; const b = s.getBoundingClientRect();
const at = (type, dx, dy) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1,
  clientX: b.left + b.width / 2 + dx, clientY: b.top + b.height / 2 + dy});
s.dispatchEvent(at('pointerdown', 0, 0));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2]));
window.dispatchEvent(at('pointerup', arguments[1], arguments[2]));"""
SLIDERS = """const inspector = document.querySelector('aside[aria-label=Inspector]'); const full = inspector.getBoundingClientRect().width;
return [...inspector.querySelectorAll('input[type=range]')].map((range) => {
  const label = range.parentElement.parentElement.parentElement.firstElementChild;
  const l = label.getBoundingClientRect(), t = range.getBoundingClientRect();
  const track = range.parentElement.getBoundingClientRect(), field = range.parentElement.nextElementSibling.getBoundingClientRect();
  return {label: label.textContent, above: l.bottom <= t.top && Math.abs(l.left - t.left) < 2,
          beside: l.right <= t.left && Math.abs((l.top + l.bottom) / 2 - (t.top + t.bottom) / 2) < 3,
          whole: label.scrollWidth <= label.clientWidth, share: Math.round(t.width / full * 100) / 100,
          fills: Math.round(track.left - l.right) <= 8 && Math.round(field.left - track.right) === 8};
});"""


# A 4 px square of the stage beside the frame, and the mark of media the timeline uses.
LOOK = """const box = (r) => ({left: r.left, top: r.top, width: r.width, height: r.height, viewport: window.innerWidth});
const stage = document.querySelector('section[aria-label=Preview]').getBoundingClientRect();
const canvas = document.querySelector('section[aria-label=Preview] canvas').getBoundingClientRect();
const beside = canvas.left - stage.left >= 12 ? {left: (stage.left + canvas.left) / 2 - 2, top: canvas.top + canvas.height / 2}
                                              : {left: canvas.left + canvas.width / 2, top: (stage.top + canvas.top) / 2 - 2};
const name = [...document.querySelectorAll('[data-library-pane] [role=tabpanel] span')].find((e) => e.textContent === 'talk.mp4');
const tile = name.closest('.group');
const dot = [...document.querySelectorAll('[role=status]')].find((s) => s.textContent.trim() === 'Saved')?.querySelector('span[aria-hidden]');
return {stage: box({...beside, width: 4, height: 4}), saved: dot ? getComputedStyle(dot).backgroundColor : null,
        used: (tile.title || '').includes('In the timeline') && !!tile.querySelector('span[aria-hidden] > svg')};"""
# Chooses the tab named arguments[1] in the tab list at arguments[0]: whether the chosen tab's plate slides there, and once
# it settled, how many px it lies off that tab: at most 1, as its edges snap to the screen's pixels.
SLIDE = """(async () => { const list = document.querySelector(arguments[0]);
const plate = () => list.querySelector(':scope > .seg-thumb');
[...list.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === arguments[1]).click();
await new Promise(requestAnimationFrame);
const sliding = !!plate()?.getAnimations().some((a) => a.transitionProperty === 'transform' && a.playState === 'running');
await new Promise((done) => setTimeout(done, 400));
return JSON.stringify({sliding, off: PLATE_OFF(list)}); })()"""
PLATE_OFF = """((list) => { const plate = list.querySelector(':scope > .seg-thumb'), tab = list.querySelector('[role=tab][aria-selected=true]');
if (!plate || !tab) return null;
const a = plate.getBoundingClientRect(), b = tab.getBoundingClientRect();
return Math.round(Math.max(Math.abs(a.left - b.left), Math.abs(a.top - b.top), Math.abs(a.width - b.width), Math.abs(a.height - b.height))); })"""
SLIDE = SLIDE.replace('PLATE_OFF', PLATE_OFF)
LIBRARY_TABS, INSPECTOR_TABS = '[role=tablist][aria-label=Library]', 'aside[aria-label=Inspector] [role=tablist]'


def slide(r, tabs, name):
    done = r.s.call(SLIDE, tabs, name)
    return json.loads(done['value']) if done['ok'] else done


def slid(moved):
    return moved.get('sliding') is True and moved.get('off') is not None and moved['off'] <= 1


# The inspector's header tile and the group behind the first slider.
HEADER = """const tile = document.querySelector('aside[aria-label=Inspector] > div:first-child > span').getBoundingClientRect();
const group = document.querySelector('aside[aria-label=Inspector] input[type=range]').closest('section > div');
return {tile: {left: tile.left + 2, top: tile.top + 2, width: 4, height: 4, viewport: window.innerWidth},
        group: getComputedStyle(group).backgroundColor, radius: getComputedStyle(group).borderRadius};"""


COLUMNS = """const tile = [...document.querySelectorAll('[data-library-pane] [role=tabpanel] *')].find((e) => e.textContent === 'talk.mp4');
return getComputedStyle(tile.closest('.grid')).gridTemplateColumns.split(' ').length;"""


EDGES = """const box = (q) => { const e = document.querySelector(q); return e ? e.getBoundingClientRect() : null; };
const rail = document.querySelector('[role=tablist][aria-label=Library]')?.parentElement.getBoundingClientRect();
const inspector = box('aside[aria-label=Inspector]'), ai = box('aside[aria-label=AI]'), timeline = box('section[aria-label=Timeline]'), preview = box('section[aria-label=Preview]');
const right = ai ?? inspector;
return {rail: rail && [Math.round(rail.left), Math.round(rail.width)], railGap: rail && Math.round(preview.left - rail.right),
        inspector: inspector && Math.round(inspector.width), ai: ai && Math.round(ai.width), gap: ai && inspector && Math.round(ai.left - inspector.right),
        right: Math.round(innerWidth - right.right), bottom: Math.round(innerHeight - timeline.bottom), timeline: Math.round(timeline.height),
        under: Math.round(timeline.top - preview.bottom)};"""


def setup(r):
    project = r.work / 'data/nuzky/projects/layout.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(FIXTURES / 'talk.mp4')], env=r.env, check=True, capture_output=True)


def window_names():
    from Xlib import display
    d = display.Display()
    try:
        return [name for _, name in _windows(d)]
    finally:
        d.close()


def window_variants():
    """The look each of the app's X windows asks GTK for (_GTK_THEME_VARIANT)."""
    from Xlib import display
    d = display.Display()
    try:
        variant = d.intern_atom('_GTK_THEME_VARIANT')
        found = [w.get_full_property(variant, 0) for w, _ in _windows(d)]
        return [p.value.decode() if isinstance(p.value, bytes) else str(p.value) for p in found if p]
    finally:
        d.close()


def sizes(r):
    return r.s.run(SIZES, retries=3)


def drag(r, what, dx, dy=0):
    r.s.run('const s = ' + DRAG, what, dx, dy)


def press(r, what, key):
    r.s.run(GAP + '.focus()', what)
    r.key(key)


def resize(r, width, height):
    webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
    return wait(lambda: sizes(r)['window'] == [width, height], 5)


@flow('layout', "The library, inspector and timeline start in CapCut's proportions, resize from the gaps between them by "
      'pointer and keyboard, never squeeze the preview under 340 px, are remembered, and sliders carry their short labels beside them',
      before=setup)
def layout(r):
    first = sizes(r)
    columns = r.s.run(COLUMNS)
    w, h = first['window']
    r.check("by default the library beside its 58 px rail takes 22 % of the window's width, the inspector 324 px and the timeline 38 % of its height, at least 200 px",
            first['rail'] == 58 and first['library'] == round(w * 0.22) and first['inspector'] == 324 and first['timeline'] == max(200, round(h * 0.38)), first)
    r.shot('default')
    look = r.s.run(LOOK)
    stage = preview_crop(r.work / 'default.png', look['stage']).getpixel((1, 1))
    r.check('the preview is black around the frame, so the video is the brightest thing there', max(stage) <= 2, stage)
    r.check('the media tile of a video the timeline uses carries a check and says so in its tooltip', look['used'], look)
    r.check('Saved in the top bar starts with a green dot', look['saved'] == 'rgb(48, 209, 88)', look['saved'])
    r.check("the project's name and Saved sit in the middle of the window", title_centred(r), title_place(r))
    fade = r.s.run("""const img = [...document.querySelectorAll('[data-library-pane] [role=tabpanel] span')]
        .find((e) => e.textContent === 'talk.mp4').closest('.group').querySelector('img'); const st = getComputedStyle(img);
        return {loaded: img.dataset.loaded ?? null, opacity: st.opacity, fades: st.animationName === 'img-in' && st.animationDuration === '0.18s'};""")
    r.check("the media tile's thumbnail, which arrives after the tile, fades in over 180 ms instead of popping in, and then shows fully",
            fade == {'loaded': 'fade', 'opacity': '1', 'fades': True}, fade)
    zoom = r.s.run("""const b = document.querySelector('input[aria-label="Timeline zoom"]').getBoundingClientRect();
        return {left: b.left, top: b.top, width: b.width, height: b.height, viewport: window.innerWidth};""")
    track = preview_crop(r.work / 'default.png', zoom)
    start = track.getpixel((1, track.height // 2))
    r.check('the timeline zoom slider, a view setting, fills in a light grey rather than accent from the very left end of its track',
            min(start) > 160 and max(start) - min(start) < 12, start)

    drag(r, 'library', 100)
    s = sizes(r)
    r.check('dragging the gap right of the library widens it, and only the preview gives way',
            s['library'] == first['library'] + 100 and s['inspector'] == first['inspector'] and s['preview'] == first['preview'] - 100, s)
    r.seek(1_000_000)
    wait(lambda: r.s.run('return window.__nuzky.store.getState().timeUs') == 1_000_000, 5)
    press(r, 'inspector', 'ArrowLeft')
    s = sizes(r)
    r.check('←, with the gap left of the inspector focused, widens the inspector by 24 px', s['inspector'] == first['inspector'] + 24, s)
    r.check('the arrow did not move the playhead', r.s.run('return window.__nuzky.store.getState().timeUs') == 1_000_000)
    drag(r, 'timeline', 0, -60)
    press(r, 'timeline', 'ArrowUp')
    s = sizes(r)
    r.check('dragging the gap above the timeline up and ↑ make the timeline taller', s['timeline'] == first['timeline'] + 84, s)
    drag(r, 'library', 2000)
    wide = sizes(r)
    r.check('the library stops where the preview has 340 px left, and the inspector keeps its width',
            wide['preview'] == 340 and wide['inspector'] == first['inspector'] + 24, wide)
    r.check('the rail keeps its width beside the wider library', wide['rail'] == 58, wide)
    r.check('the wider library shows more media in a row instead of larger tiles', columns == 2 and r.s.run(COLUMNS) >= 5, [columns, r.s.run(COLUMNS)])
    r.shot('resized')

    r.s.run('window.__oldPage = true; location.reload()')
    wait(lambda: r.s.run("const c = window.__nuzky; if (window.__oldPage || !c?.store.getState().snap) return false; "
                         "c.store.setState({view: 'editor'}); return true", retries=3), 30)
    r.check('after a restart every pane is as the user left it', wait(lambda: sizes(r) == wide, 10), sizes(r))
    r.s.run(GAP + ".dispatchEvent(new MouseEvent('dblclick', {bubbles: true}))", 'library')
    s = sizes(r)
    r.check('double-clicking the gap puts the library back to its share of the window', s['library'] == first['library'], s)

    if r.check('the window gets to 1024 x 640', resize(r, 1024, 640)):
        # The panes follow on the render after the resize event; the library, back on its share, shows it.
        wait(lambda: sizes(r)['library'] == 280, 5)
        small = sizes(r)
        r.check('in the smallest window the library goes down to its narrowest and the preview keeps at least 340 px',
                small['preview'] >= 340 and small['library'] == 280, small)
        r.check('the timeline leaves 300 px above it for the preview', small['timeline'] == 640 - 60 - 300 - 6 - 8, small)
        tabs = r.s.run("return [...document.querySelectorAll('[role=tablist][aria-label=Library] [role=tab]')].map((t) => { const s = t.querySelector('span');"
                       " const b = t.getBoundingClientRect(), l = s.getBoundingClientRect(), list = t.parentElement.getBoundingClientRect();"
                       " return {height: Math.round(b.height), inside: b.bottom <= list.bottom + 1, whole: l.left >= list.left && l.right <= list.right}; })")
        r.check('under the tallest timeline the rail still shows its nine items, each at least 31 px tall with its label whole',
                len(tabs) == 9 and all(t['height'] >= 31 and t['inside'] and t['whole'] for t in tabs), tabs)
        place = title_place(r)
        r.check('in the smallest window the name and Saved sit in the middle, or move away from it only as far as the capsules at the right need',
                title_centred(r) or (place['off'] is not None and place['room'] == 20), place)
        r.shot('small-window')
        resize(r, w, h)
        r.check('back in the large window the inspector and the timeline are as the user left them',
                wait(lambda: (lambda s: s['inspector'] == wide['inspector'] and s['timeline'] == wide['timeline'])(sizes(r)), 5), sizes(r))
        plate = lambda: r.s.run(f'return {PLATE_OFF}(document.querySelector(arguments[0]))', LIBRARY_TABS)
        r.check("after the window changed size, the chosen rail item's plate still lies exactly under it", wait(lambda: (lambda off: off is not None and off <= 1)(plate()), 5), plate())

    clip = r.track()[0]['id']
    r.s.run('window.__nuzky.store.getState().select([arguments[0]])', clip)
    wait(lambda: r.s.run("return [...document.querySelectorAll('aside[aria-label=Inspector] [role=tab]')].some((t) => t.textContent.trim() === 'Color')"), 5)
    groups = r.s.run("""return [...document.querySelectorAll('aside[aria-label=Inspector] [role=group]')].filter((g) => g.querySelector('[aria-pressed=true]'))
        .map((g) => { const a = g.querySelector(':scope > .seg-thumb')?.getBoundingClientRect(), b = g.querySelector('[aria-pressed=true]').getBoundingClientRect();
          return a ? Math.round(Math.abs(a.left - b.left) + Math.abs(a.width - b.width)) : null; })""")
    r.check("every segmented control in the Video tab has its plate under the chosen segment", groups and all(g is not None and g <= 1 for g in groups), groups)
    moved = slide(r, INSPECTOR_TABS, 'Color')
    r.check("choosing Color slides the inspector tabs' plate from Video to Color, where it settles", slid(moved), moved)
    unfold(r, 'Finish')
    sliders = wait(lambda: (lambda s: s if len(s) == 10 else None)(r.s.run(SLIDERS)), 5) or r.s.run(SLIDERS)
    r.check('every Adjust slider has its short name on its own row, beside it, in full, as in CapCut',
            len(sliders) == 10 and all(s['beside'] and s['whole'] for s in sliders), sliders)
    r.check('the sliders take the room the name and the value leave', all(s['fills'] for s in sliders), sliders)
    r.shot('adjust')
    header = r.s.run(HEADER)
    tile = preview_crop(r.work / 'adjust.png', header['tile']).getpixel((1, 1))
    r.check("the inspector's header shows the clip's own picture, the video's red first bar", tile[0] > 200 and tile[1] < 80 and tile[2] < 80, tile)
    r.check("the Adjust sliders sit straight on the inspector, without a box around them", header['group'] in ('rgba(0, 0, 0, 0)', 'transparent'), header)

    moved = slide(r, LIBRARY_TABS, 'Text')
    r.check("choosing Text slides the library tabs' plate there", slid(moved), moved)
    wait(lambda: r.s.run("const b = document.querySelector('button[title$=\"text at the playhead\"]'); if (!b) return false; b.click(); return true"), 5)
    font = wait(lambda: r.s.run("""const l = [...document.querySelectorAll('aside[aria-label=Inspector] span')].find((s) => s.textContent === 'Font');
        if (!l) return null; const a = l.getBoundingClientRect(), b = l.nextElementSibling.getBoundingClientRect();
        return {above: a.bottom <= b.top, left: Math.round(b.left - a.left), height: Math.round(b.height)};"""), 5)
    r.check('the font picker has its label above it, at its full 28 px height',
            font and font['above'] and font['left'] == 0 and font['height'] == 28, font)
    # The inspector settles on the new clip first, then shows the Style section for the proof.
    time.sleep(1)
    r.s.run("[...document.querySelectorAll('aside[aria-label=Inspector] h3')].find((h) => h.textContent === 'Style').scrollIntoView()")
    time.sleep(0.3)
    r.shot('text')

    r.import_media(FIXTURES / 'face-open.png')
    r.s.call("""(() => { const st = window.__nuzky.store.getState();
        const asset = st.snap.project.assets.find((a) => a.name === 'face-open.png');
        return st.edit({type: 'addPictureInPicture', assetId: asset.id, startUs: 0, durationUs: null}); })()""")
    tone = lambda: r.s.run("""const lane = [...document.querySelectorAll('[data-lane]')].find((l) => l.querySelector('[aria-label^="face-open.png"]'));
        const tile = lane?.querySelector('[data-track-tile]');
        return tile ? tile.dataset.kind : null;""")
    r.check("a track holding only a picture shows the picture icon in its header",
            wait(lambda: tone() == 'image', 5), tone())
    if LINUX:
        name = r.s.run('return window.__nuzky.store.getState().snap.project.name')
        r.check('the window is titled with the open project, as the taskbar and window switcher show it',
                wait(lambda: f'{name} — Nuzky' in window_names(), 5), window_names())
        r.check('and asks GTK for its dark look, so the system title bar is dark too', 'dark' in window_variants(), window_variants())
        r.s.run("window.__nuzky.store.setState({view: 'home'})")
        r.check('on the home screen it is titled Nuzky', wait(lambda: 'Nuzky' in window_names(), 5), window_names())
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    for gap in ('inspector', 'timeline'):
        r.s.run(GAP + ".dispatchEvent(new MouseEvent('dblclick', {bubbles: true}))", gap)
    if r.check('the window gets to 1512 x 945', resize(r, 1512, 945)):
        r.s.run('document.activeElement?.blur()')
        r.key('j', ctrlKey=True)
        wait(lambda: r.s.run("return !!document.querySelector('aside[aria-label=AI]')"), 5)
        time.sleep(0.8)
        edges = r.s.run(EDGES)
        r.check('with the AI docked at 1512 x 945, as the pictures draw it: the rail 58 px at 8 px from the window, the inspector 324 px, '
                'the AI column 336 px, 6 px between the panes, 8 px to the window\'s right and bottom edges and a timeline 38 % of the height',
                edges == {'rail': [8, 58], 'railGap': 6, 'inspector': 324, 'ai': 336, 'gap': 6, 'right': 8, 'bottom': 8, 'timeline': round(945 * 0.38), 'under': 6}, edges)
        r.shot('docked-1512')
        r.key('j', ctrlKey=True)
    r.check('no error toast', not r.errors(), r.errors())
