"""The curve between two keyframes: a preset takes one click, and under them the curve's handle is dragged until the text
overshoots its place, which the preview shows while the handle is held. The playhead comes back, the drag is one undo
step, and the keyboard, typed numbers, Copy and Paste and My curves shape other moves the same way."""
import time

from e2e.harness import AI_EDITING, FIXTURES, Bridge, changed_share, flow, press, preview_crop, preview_rect, wait

ADD_TEXT = """window.__nuzky.store.getState().edit({type: 'addText', startUs: 0, text: 'Overshoot',
  style: {fontSize: 120, color: '#ffffff', bold: true, strokeWidth: 0, strokeColor: '#000000', background: null}})"""
SET_KEYS = """window.__nuzky.store.getState().edit((p) => {
  const c = p.tracks.flatMap((t) => t.clips).find((c) => c.content.type === 'text');
  const at = (tUs, x) => ({tUs, transform: {x, y: 0, scale: 1, rotation: 0, opacity: 1}, ease: 'linear'});
  return {type: 'setKeyframes', clipId: c.id, keyframes: [at(0, -0.3), at(1_000_000, 0.15), at(2_000_000, -0.3)]}; })"""
TEXT = """return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips).find((c) => c.content.type === 'text')"""
CONTROLS = 'aside[aria-label=Inspector] [data-curve-controls]'
CLICK = f"""const b = [...document.querySelectorAll('{CONTROLS} button')].find((b) => b.textContent.trim() === arguments[0]);
if (!b || b.getAttribute('aria-disabled') === 'true') return false;
b.click();
return true;"""
HANDLE = f"""const h = document.querySelector(`{CONTROLS} [data-curve-handle='${{arguments[0]}}']`)?.getBoundingClientRect();
return h && {{x: h.x + h.width / 2, y: h.y + h.height / 2}};"""
PLOT = f"return document.querySelector('{CONTROLS} [data-curve-plot]').getBoundingClientRect().height"
POINTER = """document.elementFromPoint(arguments[1], arguments[2]).dispatchEvent(new PointerEvent(arguments[0],
  {bubbles: true, cancelable: true, button: 0, buttons: arguments[0] === 'pointerup' ? 0 : 1, clientX: arguments[1], clientY: arguments[2], pointerType: 'mouse'}));"""
RULER = '[data-ruler]'
PLAYHEAD = 'return window.__nuzky.store.getState().timeUs'
TYPE = f"""const i = document.querySelector(`{CONTROLS} input[aria-label="${{arguments[0]}}"]`);
i.focus();
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, arguments[1]);
i.dispatchEvent(new Event('input', {{bubbles: true}}));
const at = arguments[2] && document.querySelector(arguments[2]);
if (at) {{
  const r = at.getBoundingClientRect();
  at.dispatchEvent(new PointerEvent('pointerdown', {{bubbles: true, cancelable: true, button: 0, pointerId: 1, clientX: r.left + (arguments[3] ?? r.width / 2), clientY: r.top + r.height / 2}}));
  window.dispatchEvent(new PointerEvent('pointerup', {{bubbles: true, button: 0, pointerId: 1}}));
}}
i.blur();"""


@flow('keyframe-curve', 'The move between two keyframes takes a preset in one click or a curve dragged by its handles; '
      'the preview shows the move while the handle is held, and keys, numbers, Copy, Paste and My curves do the same')
def keyframe_curve(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.s.call(ADD_TEXT)
    r.s.call(SET_KEYS)
    clip = r.s.run(TEXT)['id']
    eases = lambda: [k['ease'] for k in r.s.run(TEXT)['keyframes']]
    still = lambda us=0: wait(lambda: r.s.run(PLAYHEAD) == us and (time.sleep(0.15) or r.s.run(PLAYHEAD) == us), 6)
    r.seek(0)
    r.focus_clip(clip)
    wait(lambda: r.s.run("const t = [...document.querySelectorAll('aside[aria-label=Inspector] [role=tab]')].find((t) => t.textContent === 'Transform'); t?.click(); return !!t"), 5)
    r.check('the presets are in view and the curve is folded under them', wait(lambda: r.s.run(CLICK, 'Ease out'), 10)
            and not r.s.run(HANDLE, 0))
    r.check('one click on Ease out sets it', wait(lambda: eases()[0] == 'easeOut', 5), eases())
    r.check('the move plays once and the playhead comes back', wait(lambda: r.s.run(PLAYHEAD) > 0, 3) and still(), r.s.run(PLAYHEAD))
    r.shot('presets')

    r.s.run(f"[...document.querySelectorAll('{CONTROLS} button[aria-expanded]')][0].click()")
    at = wait(lambda: r.s.run(HANDLE, 1), 5)
    r.shot('curve-open')
    rect, unit = preview_rect(r), (r.s.run(PLOT) - 20) / 2.2
    r.s.run(POINTER, 'pointerdown', at['x'], at['y'])
    for i in range(1, 9):
        r.s.run(POINTER, 'pointermove', at['x'] - i * 6, at['y'] - i * unit * 0.55 / 8)
        time.sleep(0.05)
    seen, frames = set(), []
    for i in range(4):
        r.s.screenshot(r.work / f'drag-{i}.png')
        frames.append(preview_crop(r.work / f'drag-{i}.png', rect))
        seen.add(r.s.run(PLAYHEAD))
        time.sleep(0.17)
    r.check('while the handle is held the preview shows the move', len(seen) > 2 and max(changed_share(frames[0], f) for f in frames[1:]) > 0.005, sorted(seen))
    r.s.run(POINTER, 'pointerup', at['x'] - 48, at['y'] - unit * 0.55)
    curve = wait(lambda: (lambda e: e['curve'] if isinstance(e, dict) else None)(eases()[0]), 5)
    r.check('the end handle is past 100 % of the way', curve and abs(curve[3] - 1.55) < 0.02 and curve[2] < 0.6, curve)
    r.check('and the playhead comes back to where it was', still(), r.s.run(PLAYHEAD))
    r.shot('curve-dragged')
    r.key('z', ctrlKey=True)
    r.check('the drag is one undo step', wait(lambda: eases()[0] == 'easeOut', 5), eases()[0])
    r.key('z', ctrlKey=True, shiftKey=True)
    wait(lambda: isinstance(eases()[0], dict), 5)

    r.s.run(f"document.querySelector(`{CONTROLS} [data-curve-handle='0']`).focus()")
    press('Right')
    r.check('Right moves the focused handle by 1 % of the time', wait(lambda: abs(eases()[0]['curve'][0] - curve[0] - 0.01) < 2e-3, 5), eases()[0])
    r.s.run(TYPE, 'End handle progress', '130')
    r.check('a typed number sets it exactly', wait(lambda: abs(eases()[0]['curve'][3] - 1.3) < 1e-6, 5), eases()[0])
    still()
    r.s.run(TYPE, 'Start handle progress', '90', 'aside[aria-label=Inspector] input[type=range]')
    r.check('a number left by pressing Scale is kept and starts no pass under the slider', wait(lambda: abs(eases()[0]['curve'][1] - 0.9) < 1e-6, 5)
            and not wait(lambda: r.s.run(PLAYHEAD) != 0, 0.6), (eases()[0], r.s.run(PLAYHEAD)))
    r.s.run(TYPE, 'Start handle progress', '80', RULER, 90)
    r.check('a number left by pressing the ruler over the next move stays with its own move', wait(lambda: abs(eases()[0]['curve'][1] - 0.8) < 1e-6, 5)
            and wait(lambda: r.s.run(PLAYHEAD) > 1_000_000, 3) and eases()[1] == 'linear', (eases(), r.s.run(PLAYHEAD)))
    r.seek(0)
    shaped = eases()[0]

    r.key('Shift')
    r.check('Copy takes the curve and says so', r.s.run(CLICK, 'Copy') and wait(lambda: r.s.run(f"return document.querySelector('{CONTROLS}').textContent.includes('Copied')"), 2))
    r.seek(1_500_000)
    r.check('Paste puts it on the next move', wait(lambda: r.s.run(CLICK, 'Paste'), 5) and wait(lambda: eases()[1] == shaped, 5), eases())
    still(1_500_000)
    r.check('Save curve keeps it under a name', r.s.run(CLICK, 'Save curve') and wait(lambda: r.s.run(CLICK, 'Save'), 5)
            and wait(lambda: 'My curve 1' in r.s.run("return localStorage.getItem('nuzky.curves') ?? ''"), 5))
    r.s.run(CLICK, 'Linear')
    wait(lambda: eases()[1] == 'linear', 5)
    r.check('and its tile puts it back', r.s.run(CLICK, 'My curve 1') and wait(lambda: eases()[1] == shaped, 5), eases())
    r.s.run(CLICK, 'Ease in')
    wait(lambda: eases()[1] == 'easeIn', 5)
    r.check('Use on all moves gives every move the same one', r.s.run(CLICK, 'Use on all moves')
            and wait(lambda: eases()[:2] == ['easeIn', 'easeIn'], 5), eases())
    r.s.run(CLICK, 'My curve 1')
    still(1_500_000)
    r.shot('my-curves')

    r.wait_saved()
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'lock'})
        reason = wait(lambda: r.s.run(f"const h = document.querySelector('{CONTROLS} [data-curve-handle]'); return h.getAttribute('aria-disabled') === 'true' && document.querySelector('{CONTROLS} [data-curve-editor]').title"), 10)
        r.check('while the AI edits the curve is locked and says why', reason == AI_EDITING, reason)
        r.shot('locked')
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
    finally:
        bridge.close()
    r.check('nothing went wrong on the way', not r.errors(), r.errors())
