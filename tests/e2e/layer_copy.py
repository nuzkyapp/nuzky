"""Duplicate as layer. Two main-track clips selected together go, from the context menu, onto one new track right
above the main track at the same times, silent and selected, as one undo step; Fade from the Ratio menu keeps them; the export
draws a copy moved aside next to its original and sounds as loud as before; a text has the item disabled with the reason."""
import json, re, subprocess, time

from PIL import Image

from e2e.harness import export, flow, wait
from e2e.reel_layout import choose

PROJECT = 'return window.__nuzky.store.getState().snap.project'
RIGHT_CLICK = """const c = document.querySelector(`[data-clip-id="${arguments[0]}"]`); const b = c.getBoundingClientRect();
c.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: b.left + 8, clientY: b.top + 8}));"""
MENU = """return [...document.querySelectorAll('[role=menu] [role=menuitem]')].map((i) =>
    ({label: i.children[1].textContent, disabled: i.getAttribute('aria-disabled') === 'true', reason: i.title}));"""
PICK = """const item = [...document.querySelectorAll('[role=menu] [role=menuitem]')].find((i) => i.children[1].textContent === arguments[0]);
if (!item) return false; item.click(); return true;"""
LEFT = {'x': -0.25, 'y': 0.0, 'scale': 0.5, 'rotation': 0.0, 'opacity': 1.0}
RIGHT = {**LEFT, 'x': 0.25}


def project(r):
    return r.s.run(PROJECT, retries=3)


def main_clips(r):
    return project(r)['tracks'][0]['clips']


def item(r, label):
    return next((i for i in r.s.run(MENU) if i['label'] == label), None)


def loudness(path):
    out = subprocess.run(['ffmpeg', '-v', 'info', '-i', str(path), '-af', 'volumedetect', '-f', 'null', '-'],
                         capture_output=True, text=True).stderr
    return float(re.search(r'mean_volume: (-?[\d.]+) dB', out).group(1))


@flow('layer-copy', 'Duplicate as layer puts silent copies of two selected main-track clips on one new track right above at '
      'the same times as one undo step; the export draws the copy and is not louder; a text has the item disabled with the reason')
def layer_copy_flow(r):
    for name, colour, seconds in [('red', 'red', 3), ('blue', 'blue', 2)]:
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'lavfi', '-i', f'color=c={colour}:s=640x360:r=30:d={seconds}',
                        '-f', 'lavfi', '-i', f'sine=frequency=440:duration={seconds}', '-shortest', '-c:v', 'libx264',
                        '-pix_fmt', 'yuv420p', '-c:a', 'aac', str(r.work / f'{name}.mp4')], check=True)
    r.import_media(r.work / 'red.mp4', r.work / 'blue.mp4')
    r.add_clip('red.mp4')
    r.add_clip('blue.mp4')
    main = main_clips(r)
    for c in main:
        r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], transform: arguments[1]})",
                 c['id'], LEFT)
    wait(lambda: all(c['content']['transform']['x'] == -0.25 for c in main_clips(r)), 10)
    main = main_clips(r)
    before = export(r, 'before.mp4')
    r.s.run('window.__nuzky.store.getState().setZoom(60)')

    r.s.run('document.activeElement?.blur(); window.__nuzky.store.getState().select(arguments[0])', [c['id'] for c in main])
    r.s.run(RIGHT_CLICK, main[0]['id'])
    time.sleep(0.4)
    r.shot('menu-two-clips')
    entry = item(r, 'Duplicate 2 clips as layer')
    r.check('with both main-track clips selected the menu offers Duplicate 2 clips as layer', entry and not entry['disabled'], r.s.run(MENU))
    r.s.run(PICK, 'Duplicate 2 clips as layer')
    tracks = lambda: project(r)['tracks']
    r.check('a new track goes right above the main track', wait(lambda: len(tracks()) == 2, 10), [t['name'] for t in tracks()])
    layer = tracks()[1]
    copies = layer['clips']
    r.check('it is a video track holding both copies, silent', layer['kind'] == 'video' and len(copies) == 2
            and [c['content']['volume'] for c in copies] == [0, 0] and [c['content']['volume'] for c in main] == [1, 1],
            [(layer['kind'], layer['muted'], [c['content']['volume'] for c in copies])])
    r.check('each copy has its original\'s times and transform and a new id',
            [(c['startUs'], c['durationUs'], c['content']['transform']) for c in copies]
            == [(c['startUs'], c['durationUs'], c['content']['transform']) for c in main]
            and not {c['id'] for c in copies} & {c['id'] for c in main}, copies)
    r.check('the main track is as it was', main_clips(r) == main, main_clips(r))
    r.check('the copies are selected', sorted(r.s.run('return window.__nuzky.store.getState().selection')) == sorted(c['id'] for c in copies))
    saved = lambda: json.loads(r.saved_project().read_text())
    r.check('the saved project is in format 3 with the copies marked as layers',
            wait(lambda: saved()['version'] == 3 and [c.get('layer') for c in saved()['tracks'][1]['clips']] == [True, True], 10),
            saved()['version'])
    time.sleep(0.5)
    r.shot('layer')
    choose(r, 'Fade')
    r.check('Fade from the Ratio menu with only the copies selected lays out the main track and keeps the copies as they were',
            wait(lambda: main_clips(r) != main, 10) and tracks()[1]['clips'] == copies, [t['name'] for t in tracks()])
    time.sleep(0.5)
    r.shot('fade-keeps-layer')
    r.key('z', ctrlKey=True)
    wait(lambda: main_clips(r) == main, 10)

    for c in copies:
        r.s.call("window.__nuzky.store.getState().edit({type: 'updateClip', clipId: arguments[0], transform: arguments[1]})",
                 c['id'], RIGHT)
    wait(lambda: all(c['content']['transform']['x'] == 0.25 for c in tracks()[1]['clips']), 10)
    r.s.run('window.__nuzky.store.getState().select([])')
    r.seek(1_000_000)
    time.sleep(1)
    r.shot('preview-copy-moved')
    after = export(r, 'after.mp4')
    frame = r.work / 'frame.png'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-ss', '1', '-i', str(after), '-frames:v', '1', str(frame)], check=True)
    picture = Image.open(frame).convert('RGB')
    left, right = (picture.getpixel((int(picture.width * x), picture.height // 2)) for x in (0.25, 0.75))
    r.check('the export draws the original on the left and its copy on the right, both red',
            left[0] > 150 > left[2] and right[0] > 150 > right[2], [left, right])
    loud = [loudness(before), loudness(after)]
    r.check('the export is as loud as before, so the copy is not heard', abs(loud[0] - loud[1]) < 0.5, loud)

    r.key('z', ctrlKey=True)
    r.key('z', ctrlKey=True)
    r.key('z', ctrlKey=True)
    r.check('three undos take away the two moves and the copies', wait(lambda: len(tracks()) == 1, 10) and main_clips(r) == main,
            [t['name'] for t in tracks()])

    added = r.s.call("window.__nuzky.store.getState().edit({type: 'addText', startUs: 0, text: 'Hi', style: {fontSize: 60, color: '#ffffff'}})")
    r.check('a text is added', added['ok'] and wait(lambda: len(tracks()) == 2, 10), added)
    text = tracks()[1]['clips'][0]['id']
    r.s.run('document.activeElement?.blur(); window.__nuzky.store.getState().select(arguments[0])', [text])
    r.s.run(RIGHT_CLICK, text)
    time.sleep(0.4)
    r.shot('menu-text')
    entry = item(r, 'Duplicate as layer')
    r.check('on a text the item is disabled with the reason',
            entry and entry['disabled'] and entry['reason'] == 'Only clips on video tracks duplicate as a layer', entry)
    r.check('nothing in the app failed', not r.errors(), r.errors())
