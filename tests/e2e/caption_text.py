"""A caption's text style goes to every caption unless Apply to says This caption, as CapCut's Apply to all captions:
All caps from one caption's inspector capitalises every caption and survives picking another style, which a toast
reports with Undo, This caption keeps
a colour to one caption, More style stays folded until opened and then aligns every caption and gives them a box with
its opacity and fully round corners, Position moves every caption at once and undoes in one step, and a caption dragged
in the preview takes every caption with it, or only itself on This caption. The Captions tab has no style controls
of its own: it names the captions' look and Edit style shows a caption's Text tab. Apply to stays usable while an AI
run locks the style. What the user sees is
checked in the project, the saved file and the engine's frame."""
import json, time

from e2e.harness import AI_EDITING, Bridge, flow, press, wait, webdriver
from e2e.text_style import engine_frame, grey, select_all, type_value

# The frame in window pixels: the selection box draws over exactly the frame.
FRAME = """const b = document.querySelector('[data-testid=layer-overlay]').getBoundingClientRect();
return {left: b.left, top: b.top, width: b.width};"""
POINTER = """const [type, x, y] = arguments;
const e = new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y});
if (type === 'pointerdown') document.elementFromPoint(x, y).dispatchEvent(e); else window.dispatchEvent(e);"""

SECTION = 'aside[aria-label=Inspector]'
LIBRARY = 'aside[data-tour=library]'
REEL = {'fontSize': 95, 'color': '#ffffff', 'bold': False, 'strokeWidth': 7.5, 'strokeColor': '#000000', 'background': None}
TEXTS = ['no a pak', 'tohle je fakt', 'ne?']
ADD = """window.__nuzky.store.getState().edit({type: 'addCaptions', style: arguments[0],
  segments: arguments[1].map((text, i) => ({startUs: i * 1000000, endUs: (i + 1) * 1000000, text}))})"""
CAPTIONS = """const t = window.__nuzky.store.getState().snap.project.tracks.find((t) => t.kind === 'text' && t.name === 'Captions');
return t ? t.clips.map((c) => ({id: c.id, text: c.content.text, style: c.content.style, y: c.content.transform.y})) : [];"""
FOLD = "[...document.querySelectorAll('{0} button[aria-expanded]')].find((b) => b.textContent.startsWith('{1}'))"


def captions(r):
    return r.s.run(CAPTIONS)


def group(scope, label):
    return f"document.querySelector('{scope} [role=group][aria-label=\"{label}\"]')"


def segment(scope, label, text):
    """A segment of a segmented control by its text, or by its tooltip for an icon."""
    return f"[...{group(scope, label)}.querySelectorAll('button')].find((b) => b.textContent.trim() === {text!r} || b.title === {text!r})"


def pressed(r, scope, label):
    return r.s.run(f"return [...{group(scope, label)}.querySelectorAll('button')].find((b) => b.getAttribute('aria-pressed') === 'true')?.textContent.trim() ?? null")


def checkbox(scope, label):
    return f"[...document.querySelectorAll('{scope} label')].find((l) => l.textContent.trim() === {label!r})?.querySelector('input')"


def open_fold(r, scope, title):
    """Opens a folded section from the keyboard, as a person does."""
    fold = FOLD.format(scope, title)
    r.s.run(f'{reveal(fold)} {fold}.focus()')
    press('Return')
    return wait(lambda: r.s.run(f"return {fold}.getAttribute('aria-expanded')") == 'true', 5)


def every(r, test):
    return wait(lambda: (found := captions(r)) and all(test(c) for c in found), 5)


def reveal(selector):
    """Scrolls the panel that holds the element so it is in view, without moving the window as scrollIntoView can."""
    return (f"const el = {selector}; const pane = el.parentElement.closest('.overflow-y-auto');"
            "pane.scrollTop += el.getBoundingClientRect().top - pane.getBoundingClientRect().top - 12;")


def views(r, name, show):
    for width, height, suffix in ((1024, 640, '-1024'), (1440, 900, '')):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        r.s.run(show)
        time.sleep(1)
        r.shot(f'{name}{suffix}')


def box_corner(path):
    """How much of the box's corner is grey frame: the patch a tenth of the box's height in from the corner of its
    bounds lies outside a box of one line rounded fully, and inside one with the usual small radius. None without a box.
    The box at 40 % over the grey frame and the black outline are both darker than the frame."""
    from PIL import Image
    image = Image.open(path).convert('RGB')
    w = image.width
    dark = [(i % w, i // w) for i, px in enumerate(image.getdata()) if max(px) < 100]
    if len(dark) < 500:
        return None
    left, top, bottom = min(x for x, _ in dark), min(y for _, y in dark), max(y for _, y in dark)
    inset = round((bottom - top) * 0.1)
    patch = [image.getpixel((left + inset + dx, top + inset + dy)) for dx in range(-1, 2) for dy in range(-1, 2)]
    return sum(1 for px in patch if all(abs(c - 128) < 20 for c in px)) / len(patch)


def drag_up(r, clip_id, by, shot):
    """Drags the clip shown at the playhead `by` canvas pixels up from its middle in the preview, shooting it before
    the release."""
    found = r.s.call('window.__nuzky.api.layerBounds(window.__nuzky.store.getState().timeUs).then((b) => JSON.stringify(b))')
    bounds = next((b for b in json.loads(found['value']) if b['clipId'] == clip_id), None) if found['ok'] else None
    if not bounds:
        return False
    frame = r.s.run(FRAME)
    k = frame['width'] / r.s.run('return window.__nuzky.store.getState().snap.project.canvas.width')
    x = frame['left'] + sum(p[0] for p in bounds['corners']) / 4 * k
    y = frame['top'] + sum(p[1] for p in bounds['corners']) / 4 * k
    r.s.run(POINTER, 'pointerdown', x, y)
    time.sleep(0.4)  # A press on the picture asks the engine where its layers are before the drag starts.
    r.s.run(POINTER, 'pointermove', x, y - by * k)
    time.sleep(0.6)  # The engine draws the caption where it moved.
    r.shot(shot)
    r.s.run(POINTER, 'pointerup', x, y - by * k)
    return True


@flow('caption-text', 'A caption\'s text style goes to every caption unless Apply to says This caption: All caps, a style '
      'that keeps the caps, one caption\'s own colour, More style\'s alignment, box opacity and round corners, Position '
      'and a drag in the preview for every caption, in the project and the engine\'s frame, reached from the Captions tab by Edit style', before=grey)
def caption_text(r):
    r.import_media(r.grey)
    r.add_clip('grey.png')
    r.check('three captions are added', r.s.call(ADD, REEL, TEXTS)['ok'] and wait(lambda: len(captions(r)) == 3, 5), captions(r))
    second = captions(r)[1]['id']
    r.focus_clip(second)
    if not r.check('a caption\'s inspector offers Apply to, set to All captions',
                   wait(lambda: r.s.run(f"return !!{group(SECTION, 'Apply style to')}") and pressed(r, SECTION, 'Apply style to') == 'All captions', 10)):
        r.shot('apply-to-missing')
        return
    folded = r.s.run(f"""return {{case: !!{group(SECTION, 'Case')},
        more: {FOLD.format(SECTION, 'More style')}?.getAttribute('aria-expanded'),
        position: {FOLD.format(SECTION, 'Position of all captions')}?.getAttribute('aria-expanded'),
        spacing: !!document.querySelector('{SECTION} input[aria-label="Letter spacing value"]'),
        shadow: !!{checkbox(SECTION, 'Shadow')}}}""")
    r.check('Case is in view, while spacing, the shadow and Position wait folded under More style and Position',
            folded == {'case': True, 'more': 'false', 'position': 'false', 'spacing': False, 'shadow': False}, folded)
    views(r, 'inspector-caption', reveal(f"document.querySelector('{SECTION} textarea[aria-label=Text]')"))

    # All caps from one caption's inspector, by keyboard: Tab from As typed to AB, then Enter.
    r.s.run(f"{group(SECTION, 'Case')}.querySelector('button').focus()")
    press('Tab')
    r.check('Tab from As typed reaches AB, named All caps', wait(lambda: r.s.run('return [document.activeElement.textContent, document.activeElement.title]') == ['AB', 'All caps'], 3, 0.05))
    press('Return')
    r.check('Enter draws every caption in capitals', every(r, lambda c: c['style'].get('letterCase') == 'upper'), captions(r))
    r.check('and keeps each caption\'s text as typed', [c['text'] for c in captions(r)] == TEXTS, captions(r))

    r.s.run(f"document.querySelector('{SECTION} button[title=\"Apply Outline to all captions\"]').click()")
    r.check('the Outline style goes on every caption and keeps the capitals',
            every(r, lambda c: c['style']['strokeWidth'] == 7 and c['style']['bold'] and c['style'].get('letterCase') == 'upper'), captions(r))
    r.check('its tile is checked', wait(lambda: r.s.run(f"return document.querySelector('{SECTION} button[title=\"Apply Outline to all captions\"]').getAttribute('aria-pressed')") == 'true', 5))
    # One click restyles every caption, so the toast says so and its Undo takes the look back.
    r.check('a toast says Outline went on all 3 captions and offers Undo', wait(lambda: r.s.run(
        "return window.__nuzky.store.getState().toasts.find((t) => t.text === 'Outline applied to all 3 captions')?.action?.label ?? null") == 'Undo', 5),
        r.state()['toasts'])
    r.shot('look-toast')
    r.s.run("[...document.querySelectorAll('[data-toast] button')].find((b) => b.textContent.trim() === 'Undo')?.click()")
    r.check('Undo in the toast gives every caption its look before, capitals included',
            every(r, lambda c: c['style']['strokeWidth'] == 7.5 and not c['style']['bold'] and c['style'].get('letterCase') == 'upper'), captions(r))
    r.s.run(f"document.querySelector('{SECTION} button[title=\"Apply Outline to all captions\"]').click()")
    every(r, lambda c: c['style']['strokeWidth'] == 7)

    # This caption: a colour for the selected caption only.
    r.s.run(f'{segment(SECTION, "Apply style to", "This caption")}.click()')
    r.check('Apply to switches to This caption', wait(lambda: pressed(r, SECTION, 'Apply style to') == 'This caption', 5))
    r.s.run(f"""const input = document.querySelector('{SECTION} input[type=color][aria-label="Color"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '#ffe14d');
        input.dispatchEvent(new Event('input', {{bubbles: true}}));""")
    colours = lambda: [c['style']['color'] for c in captions(r)]
    r.check('a colour picked for This caption goes on the selected caption only',
            wait(lambda: colours() == ['#ffffff', '#ffe14d', '#ffffff'], 5), colours())
    r.seek(1_500_000)
    views(r, 'inspector-this-caption', reveal(f"document.querySelector('{SECTION} textarea[aria-label=Text]')"))
    r.s.run(f'{segment(SECTION, "Apply style to", "All captions")}.click()')
    r.check('and Apply to goes back to All captions', wait(lambda: pressed(r, SECTION, 'Apply style to') == 'All captions', 5))
    r.check('where the colours differ, Color shows a dash',
            wait(lambda: r.s.run(f"return [...document.querySelectorAll('{SECTION} label')].find((l) => l.querySelector('input[aria-label=\"Color\"]'))?.querySelector('span.tabular')?.textContent") == '—', 5))

    # More style: alignment, a box, its opacity and corners on every caption.
    if not r.check('Enter opens More style', open_fold(r, SECTION, 'More style')):
        return
    r.s.run(f'{segment(SECTION, "Alignment", "Align right")}.click()')
    r.check('Align right goes on every caption', every(r, lambda c: c['style'].get('align') == 'right'), [c['style'].get('align') for c in captions(r)])
    r.s.run(f'{checkbox(SECTION, "Background box")}.click()')
    r.check('Background box gives every caption a black box at 70 %', every(r, lambda c: c['style']['background'] == '#000000b3'), [c['style']['background'] for c in captions(r)])
    type_value(r, 'Box opacity', 40)
    r.check('Opacity 40 % makes every box 40 % opaque, still black', every(r, lambda c: c['style']['background'] == '#00000066'), [c['style']['background'] for c in captions(r)])
    type_value(r, 'Box corners', 100)
    r.check('Corners 100 % rounds every box fully', every(r, lambda c: abs(c['style'].get('boxRadius', 0.25) - 1) < 1e-6), [c['style'].get('boxRadius') for c in captions(r)])
    views(r, 'inspector-more-style', reveal(FOLD.format(SECTION, 'More style')))

    # My styles in the inspector, as in the Captions tab: the selected caption's look saved under a name, then applied.
    own = f"[...document.querySelectorAll('{SECTION} button[aria-pressed]')].find((b) => b.textContent.trim() === 'Boxed')"
    name = f"document.querySelector('{SECTION} input[aria-label=\"Style name\"]')"
    r.s.run(f"document.querySelector('{SECTION} button[aria-label=\"Save the current look as a style\"]')?.click()")
    if r.check('the inspector saves the caption\'s look as a style, named in place', wait(lambda: r.s.run(f'return !!{name}'), 5)):
        r.s.run(f"const f = {name}; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(f, 'Boxed');"
                "f.dispatchEvent(new Event('input', {bubbles: true}));"
                "f.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));")
        r.check('its tile shows under the built-in styles', wait(lambda: r.s.run(f'return !!{own}'), 5))
        views(r, 'inspector-my-styles', reveal(f"[...document.querySelectorAll('{SECTION} span')].find((s) => s.textContent === 'My styles')"))
        r.s.run(f'{own}.click()')
        r.check('the tile gives every caption the saved look: the selected caption\'s colour, its box and capitals',
                every(r, lambda c: c['style']['color'] == '#ffe14d' and c['style']['background'] == '#00000066' and c['style'].get('letterCase') == 'upper'),
                captions(r))
        r.check('and is checked', wait(lambda: r.s.run(f"return {own}?.getAttribute('aria-pressed')") == 'true', 5))
        r.s.run("[...document.querySelectorAll('[data-toast]')].find((t) => t.textContent.includes('Boxed applied to all 3 captions'))"
                "?.querySelectorAll('button').forEach((b) => b.textContent.trim() === 'Undo' && b.click())")
        r.check('Undo in its toast gives each caption its colour back', wait(lambda: colours() == ['#ffffff', '#ffe14d', '#ffffff'], 5), colours())

    # Position: every caption up at once, and one undo takes it back.
    if not r.check('Enter opens Position', open_fold(r, SECTION, 'Position of all captions')):
        return
    type_value(r, 'Position Y', -20)
    r.check('Position Y -20 % moves every caption up there', every(r, lambda c: abs(c['y'] + 0.2) < 1e-6), [c['y'] for c in captions(r)])
    shown = lambda: r.s.run(f"""return Object.fromEntries(['Scale', 'Position X', 'Position Y', 'Rotation', 'Opacity'].map((l) =>
        [l, document.querySelector(`{SECTION} input[aria-label="${{l}} value"]`)?.value]))""")
    r.check('each Position row shows its own value', wait(lambda: shown() == {'Scale': '100', 'Position X': '0.0', 'Position Y': '-20.0', 'Rotation': '0', 'Opacity': '100'}, 5), shown())
    views(r, 'inspector-position', reveal(FOLD.format(SECTION, 'Position of all captions')))
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('one Ctrl+Z puts every caption back where captions start and keeps their look',
            every(r, lambda c: abs(c['y'] - 0.15) < 1e-6 and abs(c['style'].get('boxRadius', 0.25) - 1) < 1e-6), captions(r))

    # Dragging a caption up in the preview takes every caption with it on All captions, and only that one on This caption.
    r.seek(1_500_000)
    height = r.s.run('return window.__nuzky.store.getState().snap.project.canvas.height')
    # The box may snap to a line of the frame, up to 6 screen pixels away.
    up = lambda y: abs(y - (0.15 - 200 / height)) < 0.02
    ys = lambda: [round(c['y'], 3) for c in captions(r)]
    r.check('a caption is dragged 200 px up in the preview', drag_up(r, second, 200, 'drag-all-captions'))
    r.check('on All captions every caption goes up with it', wait(lambda: len(set(y := ys())) == 1 and up(y[0]), 5), ys())
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('one Ctrl+Z puts every caption back', every(r, lambda c: abs(c['y'] - 0.15) < 1e-6), ys())
    r.s.run(f'{segment(SECTION, "Apply style to", "This caption")}.click()')
    wait(lambda: pressed(r, SECTION, 'Apply style to') == 'This caption', 5)
    r.check('on This caption the caption is dragged up again', drag_up(r, second, 200, 'drag-this-caption'))
    r.check('and only it goes up', wait(lambda: (y := ys())[0] == y[2] == 0.15 and up(y[1]), 5), ys())
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('Ctrl+Z puts it back', every(r, lambda c: abs(c['y'] - 0.15) < 1e-6), ys())
    r.s.run(f'{segment(SECTION, "Apply style to", "All captions")}.click()')
    wait(lambda: pressed(r, SECTION, 'Apply style to') == 'All captions', 5)

    time.sleep(1.5)  # Saved about a second after the edit; `nuzky frame` reads the saved file.
    saved = [c['content'] for t in json.loads(r.saved_project().read_text())['tracks'] if t.get('name') == 'Captions' for c in t['clips']]
    r.check('the project file has the capitals, alignment, box and its corners on every caption, and the text as typed',
            len(saved) == 3 and all(c['style'].get('letterCase') == 'upper' and c['style'].get('align') == 'right' and c['style']['background'] == '#00000066'
                                    and c['style'].get('boxRadius') == 1 for c in saved) and [c['text'] for c in saved] == TEXTS, saved)
    corner = box_corner(engine_frame(r, 'engine-round-box'))
    r.check('the engine draws the caption on a box whose corner is round, leaving the frame grey there', corner is not None and corner > 0.8, corner)

    # The Captions tab names the captions' style and sends to the inspector for it, the one place for their look.
    r.s.run(f"[...document.querySelectorAll('{SECTION} [role=tab]')].find((t) => t.textContent.trim() === 'Animation').click()")
    inspector_tab = lambda: r.s.run(f"return [...document.querySelectorAll('{SECTION} [role=tab]')].find((t) => t.getAttribute('aria-selected') === 'true')?.textContent.trim()")
    wait(lambda: inspector_tab() == 'Animation', 5)
    r.s.run('window.__nuzky.store.getState().select([])')
    third = captions(r)[2]['id']
    r.seek(2_500_000)
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    edit_style = f"document.querySelector('{LIBRARY} [data-edit-caption-style]')"
    if not r.check('the Captions tab offers Edit style in the inspector', wait(lambda: r.s.run(f"return {edit_style}?.textContent.trim()") == 'Edit style in the inspector', 10)):
        r.shot('captions-tab-missing')
        return
    tab = r.s.run(f"""return {{look: document.querySelector('{LIBRARY} [data-caption-look]')?.textContent,
        controls: [...document.querySelectorAll('{LIBRARY} [data-style-tile], {LIBRARY} input[aria-label="Size value"], {LIBRARY} [role=group][aria-label=Case]')].length}}""")
    r.check('it names their look, their own here, and has no style controls of its own', tab == {'look': 'Custom', 'controls': 0}, tab)
    views(r, 'captions-tab', reveal(edit_style))
    r.s.run(f'{edit_style}.focus()')
    press('Return')
    r.check('Enter on it selects the caption at the playhead and shows its Text tab, though Animation was last open',
            wait(lambda: r.s.run('return window.__nuzky.store.getState().selection') == [third] and inspector_tab() == 'Text', 5),
            [r.s.run('return window.__nuzky.store.getState().selection'), inspector_tab()])
    r.check('the keyboard lands on Font, first in its Style section', wait(lambda: r.s.run(
        "return !!document.activeElement?.closest('aside[aria-label=Inspector] section') && document.activeElement.getAttribute('aria-label')?.startsWith('Font:')"), 5),
        r.s.run("return document.activeElement?.getAttribute('aria-label')"))
    style_top = lambda: r.s.run(f"""const h = [...document.querySelectorAll('{SECTION} section h3')].find((h) => h.textContent === 'Style');
        const pane = h?.closest('.overflow-y-auto'); return pane ? Math.round(h.getBoundingClientRect().top - pane.getBoundingClientRect().top) : null""")
    on_font = lambda: r.s.run("return document.activeElement?.getAttribute('aria-label')?.startsWith('Font:') ?? false")
    r.check('with the Style section at the top of the inspector, Font and Size above the tiles', (top := style_top()) is not None and 0 <= top <= 24, top)
    views(r, 'inspector-edit-style', 'document.activeElement?.blur()')
    wait(lambda: select_all(r, f"""document.querySelector('{SECTION} input[aria-label="Size value"]')"""), 5)
    for key in '120':
        press(key)
    press('Return')
    r.check('Size 120 there goes on every caption', every(r, lambda c: c['style']['fontSize'] == 120), [c['style']['fontSize'] for c in captions(r)])
    # My styles keeps the look, and its tile's sample shows the box as round and lined up as the captions are.
    r.s.run(f"document.querySelector('{SECTION} button[aria-label=\"Save the current look as a style\"]').click()")
    name = f"document.querySelector('{SECTION} input[aria-label=\"Style name\"]')"
    if r.check('saving asks for a name in place', wait(lambda: r.s.run(f'return !!{name}'), 5)):
        r.s.run(f"const f = {name}; Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(f, 'Round box');"
                "f.dispatchEvent(new Event('input', {bubbles: true}));"
                "f.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));")
        # The engine draws the tile, so its box is as round and lined up as the captions: it is the same picture.
        drawn = lambda: r.s.run(f"""const t = [...document.querySelectorAll('{SECTION} [data-style-tile]')].find((b) => b.textContent.trim() === 'Round box');
            const img = t?.querySelector('img[data-tile-at]');
            return t ? !!(img && img.complete && img.naturalWidth) : null""")
        r.check('the saved style\'s tile shows the engine\'s picture of the captions in it', wait(drawn, 10), drawn())
    r.s.run(f"[...document.querySelectorAll('{SECTION} [data-style-tile]')].find((b) => b.textContent.trim() === 'Round box').click()")
    r.check('its tile gives every caption that look', every(r, lambda c: c['style']['color'] == '#ffffff'), [c['style']['color'] for c in captions(r)])
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    r.check('and the Captions tab names the saved style as their look',
            wait(lambda: r.s.run(f"return document.querySelector('{LIBRARY} [data-caption-look]')?.textContent") == 'Round box', 5),
            r.s.run(f"return document.querySelector('{LIBRARY} [data-caption-look]')?.textContent"))
    # With that saved style checked under every built-in one, in the smallest window, Style and Font still show.
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    wait(lambda: r.s.run('return window.innerWidth') == 1024, 5)
    r.s.run('window.__nuzky.store.getState().select([])')
    r.s.run(f'{edit_style}.click()')
    r.check('at 1024 × 640 with Round box checked, Edit style shows Style from its heading with the keyboard on Font',
            wait(lambda: (top := style_top()) is not None and 0 <= top <= 24 and on_font(), 5), [style_top(), on_font()])
    r.shot('inspector-edit-style-own-1024')
    webdriver('POST', r.s.path + '/window/rect', {'width': 1440, 'height': 900})
    wait(lambda: r.s.run('return window.innerWidth') == 1440, 5)

    # An agent can add a second captions track; a caption there styles the captions of its own track only.
    tracks = lambda: r.s.run("""return window.__nuzky.store.getState().snap.project.tracks.filter((t) => t.kind === 'text' && t.name === 'Captions')
        .map((t) => t.clips.map((c) => ({id: c.id, text: c.content.text, case: c.content.style.letterCase ?? 'none'})))""")
    added = r.s.call(ADD, REEL, ['druhá', 'stopa'])['ok'] and wait(lambda: len(tracks()) == 2, 5)
    if r.check('an agent\'s second captions track is there', added, tracks()):
        other = next(t for t in tracks() if [c['text'] for c in t] == ['druhá', 'stopa'])
        r.focus_clip(other[0]['id'])
        wait(lambda: r.s.run(f"return !!{group(SECTION, 'Case')}"), 5)
        r.s.run(f'{segment(SECTION, "Case", "ab")}.click()')
        cases = lambda: {c['text']: c['case'] for t in tracks() for c in t}
        r.check('small letters go on every caption of that track, and the first track keeps its capitals',
                wait(lambda: cases() == {'no a pak': 'upper', 'tohle je fakt': 'upper', 'ne?': 'upper', 'druhá': 'lower', 'stopa': 'lower'}, 5), cases())
        r.focus_clip(second)

    # An AI run locks the style, while Apply to only chooses what the controls edit.
    r.focus_clip(second)
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Restyle captions'})
        r.check('the UI knows an agent is editing', wait(lambda: r.state()['aiRun'], 10))
        locked = r.s.run(f"""const scope = [...{group(SECTION, 'Apply style to')}.querySelectorAll('button')];
            const c = {group(SECTION, 'Case')}.querySelector('button');
            return {{applyTo: scope.every((b) => !b.disabled && b.getAttribute('aria-disabled') !== 'true'),
                     case: c.getAttribute('aria-disabled') === 'true', why: c.title}}""")
        r.check('Case is locked and says why, Apply to stays usable', locked == {'applyTo': True, 'case': True, 'why': AI_EDITING}, locked)
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
        r.check('the lock ends with the run', wait(lambda: not r.state()['aiRun'], 10))
    finally:
        bridge.close()
    r.check('no error toast', not r.errors(), r.errors())
