"""A video made from a template and a template made from a video. Quick cuts, made by Nuzky, opens from the home screen
with its shots empty; media dropped on them fills them, trimmed or slowed to the time the template gives them, and the
export waits until none is empty. The finished video is then saved as a template of its own, goes to a file and comes
back from it, without the footage, and says which font the computer lacks."""
import subprocess, time as clock, zipfile

from e2e.harness import export, ffprobe, flow, press, wait
from e2e.relink import ANSWER_FILE_DIALOG, TOASTS

PROJECT = 'return window.__nuzky.store.getState().snap.project'
EDIT = 'window.__nuzky.store.getState().edit(arguments[0])'
CARDS = "return [...document.querySelectorAll('[data-template]')].map((c) => c.getAttribute('aria-label'))"
SHOTS = "return [...document.querySelectorAll('[data-shot]')].map((s) => s.getAttribute('aria-label'))"
CLICK = "document.querySelector(arguments[0]).click()"
CLICK_TEXT = "[...document.querySelectorAll('button, [role=menuitem]')].find((b) => b.textContent.trim().startsWith(arguments[0])).click()"
MIDDLE = "const b = document.querySelector(arguments[0]).getBoundingClientRect(); return [b.left + b.width / 2, b.top + b.height / 2]"
DRAG_TILE = """const tile = document.querySelector(`[aria-label='Add ${arguments[0]} at playhead']`).closest('.cursor-grab');
tile.scrollIntoView({block: 'nearest'});
const b = tile.getBoundingClientRect(), [x, y] = [b.left + b.width / 2, b.top + b.height / 3];
const at = (type, x, y) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1, clientX: x, clientY: y});
document.elementFromPoint(x, y).dispatchEvent(at('pointerdown', x, y));
window.dispatchEvent(at('pointermove', x + 20, y));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2]));"""
RELEASE = "window.dispatchEvent(new PointerEvent('pointerup', {bubbles: true, button: 0, pointerId: 1, clientX: arguments[0], clientY: arguments[1]}))"
SAVE_DIALOG = ANSWER_FILE_DIALOG.replace('plugin:dialog|open', 'plugin:dialog|save')


def video(path, colour, seconds, size='1280x720'):
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', f'color=c={colour}:s={size}:r=30:d={seconds}', '-c:v', 'libx264',
                    '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', str(path)], check=True)
    return path


def drop(r, name, selector, shot=None):
    x, y = r.s.run(MIDDLE, selector)
    r.s.run(DRAG_TILE, name, x, y)
    clock.sleep(0.4)
    if shot:
        r.shot(shot)
    r.s.run(RELEASE, x, y)


@flow('templates', 'Quick cuts opens from the home screen with empty shots, dropped media fills them in their time, the '
      'export waits for the last one, and the finished video becomes a template that goes to a file and back', home=True)
def templates_flow(r):
    r.s.run("[...document.querySelectorAll('nav [data-row]')].find((b) => b.textContent.startsWith('Templates')).click()")
    cards = wait(lambda: r.s.run(CARDS), 20)
    r.check('Nuzky has three templates to start with', len(cards) == 3 and all('missing' not in c for c in cards), cards)
    clock.sleep(1)
    r.shot('templates-page')
    r.s.run(CLICK, "[data-template='nuzky-quick-cuts']")
    shots = wait(lambda: r.s.run(SHOTS), 20) or []
    r.check('it opens in the editor with its ten shots waiting in Media', len(shots) == 10 and shots[0].startswith('The opening, 2.0 s'), shots)
    before = r.s.run(PROJECT)
    rhythm = [(c['startUs'], c['durationUs']) for c in before['tracks'][0]['clips']]
    clock.sleep(1)
    r.shot('empty-shots')

    long = video(r.work / 'long.mp4', 'red', 6)
    short = video(r.work / 'short.mp4', 'green', 0.7)
    flash = video(r.work / 'flash.mp4', 'blue', 0.2)
    count = len(before['assets'])
    r.s.call('window.__nuzky.importPaths(arguments[0])', [str(p) for p in (long, short, flash)])
    wait(lambda: len(r.s.run(PROJECT)['assets']) == count + 3)
    clips = [c['id'] for c in before['tracks'][0]['clips']]
    content = lambda i: r.s.run(PROJECT)['tracks'][0]['clips'][i]['content']
    drop(r, 'long.mp4', f"[data-shot='{clips[0]}']", 'drop-on-shot')
    r.check('a longer video dropped on a shot in Media fills it from its start',
            wait(lambda: len(r.s.run(SHOTS)) == 9, 10) and content(0)['sourceInUs'] == 0 and content(0)['speed'] == 1, content(0))
    drop(r, 'short.mp4', f"[data-clip-id='{clips[1]}']", 'drop-on-clip')
    r.check('a shorter one dropped on the clip plays slower for the whole shot',
            wait(lambda: len(r.s.run(SHOTS)) == 8, 10) and abs(content(1)['speed'] - 0.7) < 0.02, content(1))
    drop(r, 'flash.mp4', f"[data-clip-id='{clips[2]}']", 'too-short')
    said = wait(lambda: next((t for t in r.s.run(TOASTS) if 'Pick a longer shot' in t), None), 10)
    r.check('one too short is refused with both lengths', said and '0.2 s' in said and len(r.s.run(SHOTS)) == 8, (said, r.s.run(TOASTS)))
    r.s.run('window.__nuzky.store.setState({toasts: []})')

    r.s.run('window.__nuzky.store.getState().openExport?.()')
    r.key('e', ctrlKey=True)
    waits = wait(lambda: r.s.run("return [...document.querySelectorAll('[role=alert]')].map((a) => a.textContent).find((t) => t.includes('still empty'))"), 10)
    r.check('the export says how many shots are empty', waits and waits.startswith('8 shots are still empty'), waits)
    r.shot('export-waits')
    r.s.run(CLICK_TEXT, 'Show the first')

    r.s.run(ANSWER_FILE_DIALOG, [str(long)] * 8)
    r.s.run(CLICK_TEXT, 'Choose videos…')
    r.check('files chosen together fill the rest in order', wait(lambda: not r.s.run(SHOTS), 20), r.s.run(SHOTS))
    now = r.s.run(PROJECT)
    r.check('every shot keeps the time the template gave it', [(c['startUs'], c['durationUs']) for c in now['tracks'][0]['clips']] == rhythm)
    r.check('no black bars: the wide footage covers the tall frame', all(c['content']['transform']['scale'] > 3 for c in now['tracks'][0]['clips'] if not c['keyframes']))
    clock.sleep(1)
    r.shot('filled')
    out = export(r, 'made.mp4')
    r.check('the export is as long as the template', abs(ffprobe(out)[0] - 12) < 0.1, ffprobe(out))

    title = next(c for t in now['tracks'] if t['kind'] == 'text' for c in t['clips'])
    r.s.call(EDIT, {'type': 'updateClip', 'clipId': title['id'], 'style': dict(title['content']['style'], fontFamily='No Such Font')})
    r.s.call(EDIT, {'type': 'renameProject', 'name': 'Trip'})
    r.wait_saved()
    r.s.run("window.__nuzky.store.setState({view: 'home'})")
    wait(lambda: r.s.run("return !!document.querySelector('[data-save-template]')"), 10)
    r.s.run(CLICK, '[data-save-template]')
    wait(lambda: r.s.run("return document.querySelectorAll('[role=dialog] input[type=checkbox]').length") == 10, 10)
    clock.sleep(0.5)
    r.shot('save-dialog')
    r.s.run(CLICK_TEXT, 'Save template')
    mine = lambda: [c for c in r.s.run(CARDS) if c.startswith('Trip')]
    r.check('the video is a template among the others, with the missing font said', wait(lambda: mine() and 'No Such Font' in mine()[0], 20), r.s.run(CARDS))
    clock.sleep(2)
    r.shot('own-template')

    file = r.work / 'Trip.nuzkytemplate'
    r.s.run(SAVE_DIALOG, str(file))
    card = "[...document.querySelectorAll('[data-template]')].find((c) => c.getAttribute('aria-label').startsWith('Trip'))"
    r.s.run(f"{card}.dispatchEvent(new MouseEvent('contextmenu', {{bubbles: true, cancelable: true, clientX: 400, clientY: 200}}))")
    wait(lambda: r.s.run("return !!document.querySelector('[role=menu]')"), 5)
    r.shot('template-menu')
    r.s.run(CLICK_TEXT, 'Save to a file…')
    wait(lambda: file.exists() and any('to a file' in t for t in r.s.run(TOASTS)), 10)
    with zipfile.ZipFile(file) as made:
        names, inside = made.namelist(), made.read('template.json').decode()
    r.check('the file holds the music and sounds and nothing of the footage or this computer',
            len(names) == 3 and 'long.mp4' not in inside and str(r.work) not in inside, names)
    r.s.run(ANSWER_FILE_DIALOG, str(file))
    r.s.run(CLICK_TEXT, 'Open a template file…')
    r.check('opened again, it joins them under a name of its own and says what is missing',
            wait(lambda: len(mine()) == 2 and any('No Such Font is not on this computer' in t for t in r.s.run(TOASTS)), 20), (mine(), r.s.run(TOASTS)))
    clock.sleep(1)
    r.shot('opened-file')
    r.check('no error toast', not r.errors(), r.errors())
