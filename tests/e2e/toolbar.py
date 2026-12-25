import json, time

from e2e.harness import FIXTURES, Bridge, flow, preview_brightness, wait, webdriver

TOOLBAR = "section[aria-label=Timeline] [data-timeline-tools]"
BUTTONS = f"""return [...document.querySelectorAll('{TOOLBAR} button')].map((b) => [b.getAttribute('aria-label'),
  b.getAttribute('aria-disabled') === 'true' || b.disabled]);"""
PRESS = f"""const b = [...document.querySelectorAll('{TOOLBAR} button')].find((b) => b.getAttribute('aria-label').startsWith(arguments[0]));
if (!b || b.getAttribute('aria-disabled') === 'true' || b.disabled) return false;
b.click();
return true;"""
# A mouse pointer coming over (arguments[1] true) or leaving (false) the toolbar button whose label starts with arguments[0].
HOVER_TOOL = f"""const b = [...document.querySelectorAll('{TOOLBAR} button')].find((b) => b.getAttribute('aria-label').startsWith(arguments[0]));
b.dispatchEvent(new PointerEvent(arguments[1] ? 'pointerover' : 'pointerout', {{bubbles: true, pointerType: 'mouse', relatedTarget: null}}));"""
# The tooltip showing, and the titles of the toolbar's Split and Freeze frame buttons.
TIP = f"""const t = document.querySelector('[data-tooltip]'); const r = t?.getBoundingClientRect();
const b = (name) => [...document.querySelectorAll('{TOOLBAR} button')].find((b) => b.getAttribute('aria-label').startsWith(name));
return {{text: t?.querySelector('span')?.textContent ?? null, key: t?.querySelector('kbd')?.textContent ?? null, fading: !!t?.classList.contains('tip-in'),
        below: t ? Math.round(r.top - b('Split').getBoundingClientRect().bottom) : null,
        titles: [b('Split').title, b('Freeze').title]}};"""
HEADER_UNDO = "return [...document.querySelectorAll('header button')].some((b) => /^(Undo|Redo)/.test(b.getAttribute('aria-label') ?? ''))"
MENU_ROTATE = """const item = [...document.querySelectorAll('[role=menu] [role=menuitem]')].find((i) => i.textContent === 'Rotate 90°');
if (!item || item.getAttribute('aria-disabled') === 'true') return false;
item.click();
return true;"""
KEYS = """return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)
  .find((c) => c.id === arguments[0]).keyframes.map((k) => k.transform.rotation)"""
CLIP = """const c = window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips).find((c) => c.id === arguments[0]);
return {rotation: c.content.transform.rotation, volume: c.content.volume};"""


def rotate(r, clip):
    """Rotate 90° from the clip's menu, as a right-click opens it."""
    r.s.run("""const el = document.querySelector(`[data-clip-id='${arguments[0]}']`); const b = el.getBoundingClientRect();
        el.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: b.left + 20, clientY: b.top + 20}));""", clip)
    return wait(lambda: r.s.run(MENU_ROTATE), 3)


@flow('toolbar', "The timeline's toolbar leads with Undo and Redo, which leave the top bar; Rotate 90° in the clip menu turns the "
      'picture in the preview and on disk, Undo and Redo there take it back and forth, Detach audio moves the sound to its own '
      'track, and while the AI edits every button says why it is off and the capsule beside them offers Stop')
def toolbar(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    clip = r.track()[0]['id']
    r.seek(1_000_000)
    r.focus_clip(clip)
    time.sleep(1.5)
    labels = [label for label, _ in r.s.run(BUTTONS)]
    r.check('the toolbar reads Undo, Nothing to redo, Split, Trim left, Trim right, Freeze frame, Delete, Duplicate, Detach audio, Replace, Snapping',
            [l.split(' (')[0].split(':')[0] for l in labels] == ['Undo', 'Nothing to redo', 'Split at playhead', 'Trim left of playhead',
             'Trim right of playhead', 'Freeze frame', 'Delete selection', 'Duplicate', 'Detach audio', 'Replace media…', 'Snapping on'], labels)
    shown = r.s.run(f"return [...document.querySelectorAll('{TOOLBAR} button span')].map((s) => s.textContent)")
    r.check('Split, Trim left, Trim right and Snap show their names beside their icons', shown == ['Split', 'Trim left', 'Trim right', 'Snap'], shown)
    r.check('with nothing to redo, Redo says so', labels[1] == 'Nothing to redo', labels[1])
    r.check('the top bar has no Undo or Redo of its own', not r.s.run(HEADER_UNDO))

    r.s.run(HOVER_TOOL, 'Split', True)
    held = r.s.run(TIP)
    r.check("hovering Split empties the button's own title, so the system's own tooltip never shows, and shows nothing yet",
            held['text'] is None and held['titles'][0] == '', held)
    shown = wait(lambda: (lambda t: t if t['text'] else None)(r.s.run(TIP)), 2)
    r.check("after a moment Nuzky's own tooltip says Split at playhead with S as a key, fading in 6 px under the button",
            shown and shown['text'] == 'Split at playhead' and shown['key'] == 'S' and shown['fading']
            and (time.sleep(0.2) or r.s.run(TIP)['below'] == 6), shown)
    r.shot('tooltip')
    r.s.run(HOVER_TOOL, 'Freeze', True)
    # Well before the 600 ms a first tooltip waits, once React has drawn the switch.
    next_tip = wait(lambda: (lambda t: t if t['text'] != 'Split at playhead' else None)(r.s.run(TIP)), 0.3, 0.05) or r.s.run(TIP)
    r.check("moving on to Freeze frame shows its tooltip at once, without fading in, and gives Split its title back",
            next_tip['text'] == 'Freeze frame' and next_tip['key'] == 'Shift+R' and not next_tip['fading']
            and next_tip['titles'] == ['Split at playhead (S)', ''], next_tip)
    described = r.s.run(f"return [...document.querySelectorAll('{TOOLBAR} button')].find((b) => b.getAttribute('aria-label').startsWith('Freeze')).getAttribute('aria-description')")
    r.check("while its title is held, a screen reader still gets it as the button's description", described == 'Freeze frame (Shift+R)', described)
    r.s.run("document.querySelector('aside[aria-label=Inspector] .overflow-y-scroll')?.dispatchEvent(new Event('scroll'))")
    r.check('scrolling another part of the window, as the AI panel does while an agent writes, leaves the tooltip', r.s.run(TIP)['text'] == 'Freeze frame')
    r.s.run("document.querySelector('[data-tooltip]') && window.dispatchEvent(new PointerEvent('pointerdown', {bubbles: true}))")
    pressed = r.s.run(TIP)
    r.check('a press closes it, and the button keeps its title held while the pointer stays', pressed['text'] is None and pressed['titles'][1] == '', pressed)
    r.s.run(HOVER_TOOL, 'Freeze', False)
    left = r.s.run(TIP)
    r.check('leaving the window gives Freeze frame its title back', left['text'] is None and left['titles'] == ['Split at playhead (S)', 'Freeze frame (Shift+R)'], left)
    # A media tile has a title of its own and so does its Remove button: moving onto Remove shows Remove's, and the
    # button's empty title keeps the system from showing the tile's.
    tile = "[...document.querySelectorAll('[data-library-pane] [role=tabpanel] span')].find((e) => e.textContent === 'talk.mp4').closest('.group')"
    hover = "arguments[0].dispatchEvent(new PointerEvent('pointerover', {bubbles: true, pointerType: 'mouse'}))"
    r.s.run(f"{hover.replace('arguments[0]', tile)}")
    wait(lambda: r.s.run("return document.querySelector('[data-tooltip] span')?.textContent ?? null"), 2)
    r.s.run(f"{hover.replace('arguments[0]', tile + '.querySelector(\"button[aria-label^=Remove]\")')}")
    removing = lambda: r.s.run(f"""const remove = {tile}.querySelector('button[aria-label^=Remove]');
        return {{tip: document.querySelector('[data-tooltip] span')?.textContent ?? null, own: remove.title, tile: {tile}.title !== ''}};""")
    nested = wait(lambda: (lambda t: t if (t['tip'] or '').startswith('Remove') else None)(removing()), 0.3, 0.05) or removing()
    r.check("moving onto a tile's Remove shows Remove's tooltip, with the button's own title empty so the tile's cannot show",
            nested == {'tip': 'Remove from project, with its clips', 'own': '', 'tile': True}, nested)
    r.s.run(f"{tile}.querySelector('button[aria-label^=Remove]').dispatchEvent(new PointerEvent('pointerout', {{bubbles: true, pointerType: 'mouse', relatedTarget: null}}))")
    # A title given to what the pointer rests on, as when the AI starts editing under it, becomes the app's tooltip.
    fit = "document.querySelector('aside[aria-label=Inspector] [role=group] button')"
    r.s.run(f"{fit}.dispatchEvent(new PointerEvent('pointerover', {{bubbles: true, pointerType: 'mouse'}}))")
    r.s.run(f"{fit}.setAttribute('title', 'Fit: the AI is editing')")
    late = wait(lambda: r.s.run(f"return document.querySelector('[data-tooltip] span')?.textContent === 'Fit: the AI is editing' && {fit}.title === ''"), 2)
    r.check('a title added under a resting pointer shows as the tooltip, never the system one', late, r.s.run(f"return {fit}.title"))
    r.s.run(f"{fit}.dispatchEvent(new PointerEvent('pointerout', {{bubbles: true, pointerType: 'mouse', relatedTarget: null}})); {fit}.removeAttribute('title')")
    # Over a modal dialog, which lies over everything else, the tooltip still shows, under its control.
    r.s.run("const b = document.querySelector('header [data-feedback]'); b.focus(); b.click();")
    wait(lambda: r.s.run("return !!document.querySelector('[role=menu][aria-label=\"Send feedback\"]')"), 5)
    r.s.run("[...document.querySelectorAll('[role=menu] [role^=menuitem]')].find((i) => i.textContent.includes('Report a bug')).click()")
    # Once the dialog has grown to its size, as a tooltip shown while it scales in sits where Cancel was then.
    wait(lambda: r.s.run("const d = document.querySelector('dialog[open]'); return !!d && !d.getAnimations({subtree: true}).length"), 5)
    cancel = "[...document.querySelectorAll('dialog[open] button')].find((b) => b.textContent.trim() === 'Cancel')"
    r.s.run(f"const c = {cancel}; c.setAttribute('title', 'Close without reporting'); c.dispatchEvent(new PointerEvent('pointerover', {{bubbles: true, pointerType: 'mouse'}}))")
    inside = wait(lambda: r.s.run(f"""const t = document.querySelector('[data-tooltip]:popover-open'); if (!t || t.getAnimations().length) return null;
        const a = t.getBoundingClientRect(), b = {cancel}.getBoundingClientRect();
        return {{text: t.textContent, gap: Math.round(a.top - b.bottom), centre: Math.round(a.left + a.width / 2 - (b.left + b.width / 2))}};"""), 2)
    r.check("a tooltip in a modal dialog lies over it in the top layer, under its control", inside and inside['text'] == 'Close without reporting'
            and inside['gap'] == 6 and abs(inside['centre']) <= 1, inside)
    r.s.run(f"{cancel}.dispatchEvent(new PointerEvent('pointerout', {{bubbles: true, pointerType: 'mouse', relatedTarget: null}})); {cancel}.click()")
    wait(lambda: r.s.run("return !document.querySelector('dialog[open]')"), 5)
    # Projects is closest to the edge; its own tooltip with Ctrl+K is wide enough to be pushed in, so it gets a short one.
    edge = "[...document.querySelectorAll('header button')].find((b) => b.textContent.trim() === 'Projects')"
    # These hovers are only events. The real pointer idles in the window's corner over the header, and on WebKitGTK 2.54
    # it reaches the header about 200 ms after the dialog closed, which takes the tooltip away as a pointer leaving would.
    # Each look below puts the pointer back on Projects, which changes nothing while it is still there.
    rest = f"{edge}.dispatchEvent(new PointerEvent('pointerover', {{bubbles: true, pointerType: 'mouse'}}));"
    r.s.run(f"{edge}.setAttribute('title', 'Projects'); {rest}")
    centred = wait(lambda: r.s.run(f"""{rest} const t = document.querySelector('[data-tooltip]'); if (!t) return null; const a = t.getBoundingClientRect(), b = {edge}.getBoundingClientRect();
        return Math.round((a.left + a.width / 2) - (b.left + b.width / 2));"""), 2)
    r.check('a short tooltip near the window\'s left edge stays centred under its button', centred == 0, centred)
    r.s.run(f"{edge}.dispatchEvent(new PointerEvent('pointerout', {{bubbles: true, pointerType: 'mouse', relatedTarget: null}})); {edge}.setAttribute('title', 'Projects (Ctrl+K)')")
    r.shot('before')
    # talk.mp4 is portrait and fills the 9:16 canvas; turned a quarter it lies across the middle, black above it.
    upright = preview_brightness(r, r.work / 'before.png', 0.1)

    r.check('Rotate 90° turns the clip a quarter', rotate(r, clip) and wait(lambda: r.s.run(CLIP, clip)['rotation'] == 90, 5),
            r.s.run(CLIP, clip))
    time.sleep(1.5)
    r.shot('rotated')
    turned = preview_brightness(r, r.work / 'rotated.png', 0.1)
    r.check('the preview shows the picture turned, the top of the frame now black', upright > 40 and turned < 10,
            [round(upright, 1), round(turned, 1)])
    saved = lambda: next(c['content']['transform']['rotation'] for t in json.loads(r.saved_project().read_text())['tracks']
                         for c in t['clips'] if c['id'] == clip)
    r.check('the project file on disk has the turned clip', wait(lambda: saved() == 90, 10), saved())
    rotate(r, clip)
    wait(lambda: r.s.run(CLIP, clip)['rotation'] == 180, 5)
    rotate(r, clip)
    r.check('two more quarters go the short way round, to -90°', wait(lambda: r.s.run(CLIP, clip)['rotation'] == -90, 5),
            r.s.run(CLIP, clip))

    r.check("the toolbar's Undo takes the last quarter back", r.s.run(PRESS, 'Undo') and wait(lambda: r.s.run(CLIP, clip)['rotation'] == 180, 5),
            r.s.run(CLIP, clip))
    r.check("the toolbar's Redo does it again", r.s.run(PRESS, 'Redo') and wait(lambda: r.s.run(CLIP, clip)['rotation'] == -90, 5),
            r.s.run(CLIP, clip))
    for _ in range(3):
        r.s.run(PRESS, 'Undo')
    r.check('three more Undos stand it upright', wait(lambda: r.s.run(CLIP, clip)['rotation'] == 0, 5), r.s.run(CLIP, clip))

    # Keyframes turn by the clip's amount, so 0° to 150° becomes 90° to 240°; looking at 240° in the inspector keeps it.
    r.s.call("""window.__nuzky.store.getState().edit((p) => { const c = p.tracks[0].clips.find((c) => c.id === arguments[0]);
        const at = (tUs, rotation) => ({tUs, ease: 'linear', transform: {...c.content.transform, rotation}});
        return {type: 'setKeyframes', clipId: c.id, keyframes: [at(0, 0), at(2_000_000, 150)]}; })""", clip)
    r.focus_clip(clip)
    rotate(r, clip)
    r.check('Rotate 90° turns keyframes 0° and 150° to 90° and 240°', wait(lambda: r.s.run(KEYS, clip) == [90, 240], 5), r.s.run(KEYS, clip))
    r.seek(2_000_000)
    time.sleep(0.5)
    # The app's window is never active in a run, so the field gets its focus events by hand.
    field = "document.querySelector('input[aria-label=\"Rotation value\"]').dispatchEvent(new FocusEvent(arguments[0], {bubbles: true}))"
    r.s.run(field, 'focusin')
    time.sleep(0.3)
    r.s.run(field, 'focusout')
    time.sleep(1)
    r.check('focusing and leaving the 240° rotation in the inspector changes nothing', r.s.run(KEYS, clip) == [90, 240], r.s.run(KEYS, clip))
    r.key('z', ctrlKey=True)
    r.key('z', ctrlKey=True)
    wait(lambda: r.s.run(KEYS, clip) == [], 5)

    r.focus_clip(clip)
    r.check('Detach audio moves the sound to an audio track and silences the video',
            r.s.run(PRESS, 'Detach audio') and wait(lambda: any(t['kind'] == 'audio' and t['clips'] for t in r.state()['tracks']), 5)
            and r.s.run(CLIP, clip)['volume'] == 0, r.state()['tracks'])
    r.focus_clip(clip)
    time.sleep(0.5)
    detach = next(label for label, off in r.s.run(BUTTONS) if label.startswith('Detach audio') and off)
    r.check('with the sound gone, Detach audio is off and says why', detach == 'Detach audio: sound is already detached or muted', detach)
    r.shot('toolbar')
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    wait(lambda: r.s.run('return [innerWidth, innerHeight]') == [1024, 640], 5)
    r.shot('toolbar-small-window')

    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Look at the toolbar'})
        wait(lambda: r.state()['aiRun'], 10)
        time.sleep(0.5)
        buttons = r.s.run(BUTTONS)
        editing = [label for label, off in buttons if not label.startswith('Snapping')]
        r.check('while the AI edits, every editing button is off and says so',
                all(off for label, off in buttons if not label.startswith('Snapping'))
                and all('AI' in label for label in editing), buttons)
        capsule = r.s.run("""const c = document.querySelector('section[aria-label=Timeline] [data-tour=run-bar]'), b = c?.querySelector('button');
            return c && {text: c.textContent, role: c.getAttribute('role'), stop: b.getAttribute('aria-disabled') !== 'true'};""")
        r.check('beside them the capsule says who edits, with Stop enabled',
                capsule == {'text': 'AI agent is editingStop', 'role': 'status', 'stop': True}, capsule)
        r.shot('toolbar-ai-editing')
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
    finally:
        bridge.close()
