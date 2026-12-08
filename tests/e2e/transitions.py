import time

from e2e.harness import FIXTURES, flow, wait, webdriver

# Where the cut between two main-track clips is: its x on the page and the top of the main track's lane.
CUT = """const [a, b] = [arguments[0], arguments[1]].map((id) => document.querySelector(`[data-clip-id='${id}']`).getBoundingClientRect());
const lane = document.querySelector(`[data-clip-id='${arguments[0]}']`).closest('[role=listbox]').getBoundingClientRect();
return {x: (a.right + b.left) / 2, top: lane.top};"""
# What is under a point of the page: a cut marker or a clip.
UNDER = """const el = document.elementFromPoint(arguments[0], arguments[1]);
return {marker: el?.closest('[data-cut]')?.dataset.cut ?? null, clip: el?.closest('[data-clip-id]')?.dataset.clipId ?? null};"""
HOVER = """const el = document.elementFromPoint(arguments[0], arguments[1]);
el.dispatchEvent(new PointerEvent('pointermove', {bubbles: true, pointerId: 1, clientX: arguments[0], clientY: arguments[1]}));"""
LEAVE = "document.querySelector('[data-cut]').closest('[role=listbox]').dispatchEvent(new PointerEvent('pointerleave', {pointerId: 1}))"
MARKER = """const m = document.querySelector(`[data-cut='${arguments[0]}']`);
if (!m) return null;
const r = m.getBoundingClientRect();
const top = document.elementFromPoint(r.left + r.width / 2, r.top + 1)?.closest('[data-cut]') === m;
const seen = (el) => !!el && getComputedStyle(el).display !== 'none';
return {opacity: getComputedStyle(m).opacity, top: r.top, size: r.width, uncovered: top,
  icon: seen(m.querySelector('svg')), dot: seen(m.querySelector('[data-cut-dot]'))};"""
# A pointer pressed on the "+" moving 1 px, as a click often does on a trackpad.
JITTER = """const m = document.querySelector(`[data-cut='${arguments[0]}']`).getBoundingClientRect();
document.elementFromPoint(m.left + 8, m.top + 8).dispatchEvent(new PointerEvent('pointermove',
  {bubbles: true, pointerId: 1, buttons: 1, clientX: m.left + 9, clientY: m.top + 8}));"""
TRANSITION = """return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)
  .find((c) => c.id === arguments[0])?.transitionIn ?? null;"""
# Presses at a point, drags `arguments[2]` px along the timeline and lets go, as a trim of a clip edge.
LIBRARY = 'aside[data-tour=library]'
PRESSED = f"return [...document.querySelectorAll('{LIBRARY} button[aria-pressed=true]')].map((b) => b.textContent.trim())"
TILE = f"[...document.querySelectorAll('{LIBRARY} button[aria-pressed]')].find((b) => b.textContent.trim() === arguments[0]).click()"
# The Duration control is in the library's view, and nothing covers it.
FOOTER = f"""const a = document.querySelector('{LIBRARY}');
const d = [...a.querySelectorAll('label, span, p, div')].find((e) => e.children.length === 0 && e.textContent.trim() === 'Duration');
if (!d) return null;
const [r, ar] = [d.getBoundingClientRect(), a.getBoundingClientRect()];
return r.top >= ar.top && r.bottom <= ar.bottom && document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)?.closest('aside') === a;"""
APPLY = f"""const b = [...document.querySelectorAll('{LIBRARY} button')].find((b) => b.textContent.trim().startsWith('Apply to'));
return b ? {{text: b.textContent.trim(), disabled: b.getAttribute('aria-disabled') === 'true', title: b.title}} : null;"""
APPLY_CLICK = f"[...document.querySelectorAll('{LIBRARY} button')].find((b) => b.textContent.trim().startsWith('Apply to')).click()"
TOAST_UNDO = "window.__nuzky.store.getState().toasts.find((t) => t.text === arguments[0]).action.run()"
MENU = """const c = document.querySelector(`[data-clip-id='${arguments[0]}']`), b = c.getBoundingClientRect();
c.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, button: 2, clientX: b.left + 30, clientY: b.top + 20}));"""
ITEM = "return [...document.querySelectorAll('[role=menuitem]')].find((b) => b.textContent.trim() === 'Transition in')"
SUBMENU = """return [...document.querySelectorAll('[data-menu] [role^=menuitem]')].map((i) => ({label: i.children[1].textContent.trim(),
  checked: i.getAttribute('aria-checked') === 'true'}));"""
SUBMENU_PICK = "[...document.querySelectorAll('[data-menu] [role^=menuitem]')].find((i) => i.textContent.trim().startsWith(arguments[0])).click()"
DRAG = """const at = (type, dx) => new PointerEvent(type, {bubbles: true, button: 0, buttons: 1, pointerId: 1,
  clientX: arguments[0] + dx, clientY: arguments[1]});
document.elementFromPoint(arguments[0], arguments[1]).dispatchEvent(at('pointerdown', 0));
window.dispatchEvent(at('pointermove', arguments[2] / 2));
window.dispatchEvent(at('pointermove', arguments[2]));
window.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, button: 0, pointerId: 1}));"""


@flow('transitions', 'An empty cut on the main track shows a dot and its clip edges trim along their whole height; '
      'the pointer near the cut brings up "+" on the top edge, which adds a Dissolve whose marker stays there and opens the '
      'Transitions tab with Duration in view; Apply to all cuts, its Undo, the T key and Transition in of the clip menu '
      'put transitions on the other cut')
def transitions(r):
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4')
    for name in ('talk.mp4', 'wide.mp4', 'talk.mp4'):
        r.add_clip(name)
    r.s.run("window.__nuzky.store.setState({panelTab: 'media'})")
    first, second, third = r.track()
    time.sleep(0.5)
    cut = r.s.run(CUT, first['id'], second['id'])
    # The old marker sat across both trim edges, 15 to 35 px down the lane.
    under = [r.s.run(UNDER, cut['x'] + dx, cut['top'] + dy) for dx, dy in ((-3, 25), (3, 25), (-3, 50), (3, 50))]
    r.check('at rest nothing covers the trim edges of the clips at the cut',
            [u['clip'] for u in under] == [first['id'], second['id']] * 2 and not any(u['marker'] for u in under), under)
    marker = r.s.run(MARKER, second['id'])
    r.check('the empty cut shows a dot, not "+"', marker and marker['dot'] and not marker['icon'] and marker['opacity'] == '1', marker)
    r.shot('rest')

    r.s.run(DRAG, cut['x'] - 3, cut['top'] + 25, -40)
    trimmed = wait(lambda: (c := r.track()) and c[0]['durationUs'] < first['durationUs'] and c, 5)
    r.check('dragging the first clip\'s edge at the cut trims it', trimmed, r.track())
    first, second, third = r.track()
    time.sleep(0.5)
    cut = r.s.run(CUT, first['id'], second['id'])

    r.s.run(HOVER, cut['x'] + 4, cut['top'] + 40)
    shown = wait(lambda: (m := r.s.run(MARKER, second['id'])) and m['icon'] and not m['dot'] and m, 3)
    # The clips' top edge is 4 px into the lane; the marker reaches 6 px above it, 2 px above the lane, still under the ruler.
    r.check('the pointer near the cut brings up "+" on the clips\' top edge, not hidden by the ruler',
            shown and abs(shown['top'] - (cut['top'] - 2)) <= 1 and shown['size'] == 16 and shown['uncovered'], r.s.run(MARKER, second['id']))
    time.sleep(0.3)
    r.shot('hover')
    r.s.run(JITTER, second['id'])
    time.sleep(0.3)
    r.check('a press that moves 1 px keeps the "+" there', r.s.run(MARKER, second['id'])['icon'], r.s.run(MARKER, second['id']))
    top = r.s.run(UNDER, cut['x'], cut['top'] + 5)
    r.check('the "+" is what the pointer clicks there', top['marker'] == second['id'], top)
    r.s.run("document.elementFromPoint(arguments[0], arguments[1]).closest('[data-cut]').click()", cut['x'], cut['top'] + 5)
    added = wait(lambda: r.s.run(TRANSITION, second['id']), 5)
    r.check('clicking it adds a 0.5 s Dissolve and selects it',
            added == {'kind': 'dissolve', 'durationUs': 500_000} and r.s.run('return window.__nuzky.store.getState().cut') == second['id'],
            added)
    r.check('and opens the Transitions tab on it with Dissolve chosen',
            wait(lambda: r.s.run('return window.__nuzky.store.getState().panelTab') == 'transitions' and r.s.run(PRESSED) == ['Dissolve'], 5),
            [r.s.run('return window.__nuzky.store.getState().panelTab'), r.s.run(PRESSED)])
    r.check('Duration shows below the tiles without scrolling', wait(lambda: r.s.run(FOOTER), 3), r.s.run(FOOTER))
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    wait(lambda: r.s.run('return window.innerWidth') == 1024, 5)
    time.sleep(2)
    rows = r.s.run(f"const a = document.querySelector('{LIBRARY}').getBoundingClientRect(); "
                   f"return [...document.querySelectorAll('{LIBRARY} button[aria-pressed]')].filter((b) => {{ const r = b.getBoundingClientRect(); "
                   "return r.top >= a.top && r.bottom <= a.bottom && document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)?.closest('button') === b; }).length")
    r.check('in the smallest window Duration and a row of tiles still show', r.s.run(FOOTER) and rows >= 3, rows)
    r.shot('set-1024')
    webdriver('POST', r.s.path + '/window/rect', {'width': 1440, 'height': 900})
    wait(lambda: r.s.run('return window.innerWidth') == 1440, 5)

    r.s.run(LEAVE)
    time.sleep(0.4)
    marker = r.s.run(MARKER, second['id'])
    r.check('with the pointer gone the set marker stays on the top edge', marker and marker['opacity'] == '1', marker)
    under = [r.s.run(UNDER, cut['x'] + dx, cut['top'] + 25) for dx in (-3, 3)]
    r.check('and the clip edges under it still trim', [u['clip'] for u in under] == [first['id'], second['id']], under)
    r.shot('set')
    r.check('no error toast', not r.errors(), r.errors())

    r.s.run(TILE, 'Slide left')
    wait(lambda: (r.s.run(TRANSITION, second['id']) or {}).get('kind') == 'slideLeft', 5)
    apply = wait(lambda: (a := r.s.run(APPLY)) and not a['disabled'] and a, 5)
    r.check('Apply to both cuts is offered with a second cut still empty', apply and apply['text'] == 'Apply to both cuts', r.s.run(APPLY))
    time.sleep(2)
    r.shot('tab')
    r.s.run(APPLY_CLICK)
    applied = wait(lambda: r.s.run(TRANSITION, third['id']), 5)
    r.check('it puts Slide left on the other cut and says so',
            applied == {'kind': 'slideLeft', 'durationUs': 500_000} and wait(lambda: 'Slide left on both cuts' in [t['text'] for t in r.state()['toasts']], 3),
            [applied, r.state()['toasts']])
    time.sleep(1)
    r.shot('applied')
    done = wait(lambda: (a := r.s.run(APPLY)) and a['disabled'] and a, 3)
    r.check('then it is off and says why', done and done['title'] == 'Every cut already has Slide left', r.s.run(APPLY))
    r.s.run(TOAST_UNDO, 'Slide left on both cuts')
    r.check('its Undo takes it off the other cut only',
            wait(lambda: r.s.run(TRANSITION, third['id']) is None, 5) and (r.s.run(TRANSITION, second['id']) or {}).get('kind') == 'slideLeft',
            [r.s.run(TRANSITION, second['id']), r.s.run(TRANSITION, third['id'])])

    r.s.run("const s = window.__nuzky.store.getState(); s.select([]); s.selectCut(null); window.__nuzky.store.setState({panelTab: 'media'})")
    r.seek(third['startUs'] + 100_000)
    time.sleep(0.5)
    r.s.run('document.activeElement?.blur()')
    r.key('t')
    keyed = wait(lambda: r.s.run(TRANSITION, third['id']), 5)
    r.check('T puts a Dissolve on the cut nearest the playhead and opens it',
            keyed == {'kind': 'dissolve', 'durationUs': 500_000} and r.s.run('return window.__nuzky.store.getState().cut') == third['id']
            and r.s.run('return window.__nuzky.store.getState().panelTab') == 'transitions', keyed)

    r.s.run(MENU, third['id'])
    item = wait(lambda: r.s.run(ITEM), 3)
    r.check('the clip menu has Transition in', item, None)
    r.s.run(ITEM.replace('return ', '') + '.click()')
    entries = wait(lambda: r.s.run(SUBMENU), 3)
    r.check('its submenu offers Dissolve, checked, the kind on the other cut and All transitions',
            entries == [{'label': 'Dissolve', 'checked': True}, {'label': 'Slide left', 'checked': False}, {'label': 'All transitions…', 'checked': False}], entries)
    time.sleep(1)
    r.shot('menu')
    r.s.run(SUBMENU_PICK, 'Slide left')
    r.check('choosing Slide left puts it on the cut before the clip',
            wait(lambda: (r.s.run(TRANSITION, third['id']) or {}).get('kind') == 'slideLeft', 5), r.s.run(TRANSITION, third['id']))
    r.check('and closes the menu', wait(lambda: not r.s.run(ITEM), 3), None)

    r.s.run(MENU, first['id'])
    wait(lambda: r.s.run(ITEM), 3)
    first_item = r.s.run("const b = [...document.querySelectorAll('[role=menuitem]')].find((b) => b.textContent.trim() === 'Transition in'); "
                         "return {disabled: b.getAttribute('aria-disabled') === 'true', title: b.title}")
    r.check('on the first clip Transition in is off and says why',
            first_item == {'disabled': True, 'title': 'The first clip has no cut before it'}, first_item)
    r.s.run("document.body.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))")
    r.check('no error toast', not r.errors(), r.errors())
