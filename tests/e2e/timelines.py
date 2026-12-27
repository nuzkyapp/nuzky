"""Several videos from the same media in one project. A project with one timeline shows no tabs; New timeline copies it in
9:16 and the tabs appear. Each timeline keeps its own cut, format, playhead, zoom and selection, a clip goes from one to the
other by the menu and by the clipboard, undo of a change made on the other one goes there and says so, both export as
one job to files named after them, and the project opens again where it was left."""
import json
import subprocess
import time

from e2e.harness import AI_EDITING, FIXTURES, Bridge, Session, flow, wait
from e2e.export import export_now, save_as
from e2e.export_part import DIALOG, close_dialog, open_dialog

SNAP = """const s = window.__nuzky.store.getState(); return {
  timelines: s.snap.timelines, revision: s.snap.revision, timeUs: s.timeUs, zoom: s.zoom, playing: s.playing,
  selection: s.selection, toasts: s.toasts.map((t) => t.text), canvas: s.snap.project.canvas, canUndo: s.snap.canUndo,
  clips: s.snap.project.tracks.flatMap((t) => t.clips.map((c) => ({id: c.id, track: t.id, startUs: c.startUs, durationUs: c.durationUs})))};"""
TABS = "return [...document.querySelectorAll('[data-timeline-tab]')].map((t) => ({name: t.textContent, open: t.getAttribute('aria-selected') === 'true', why: t.getAttribute('aria-disabled') === 'true' ? t.title : null}));"
CLICK = "const el = document.querySelector(arguments[0]); if (!el) return false; el.click(); return true;"
TAB = "const t = [...document.querySelectorAll('[data-timeline-tab]')].find((t) => t.textContent === arguments[0]); if (!t) return false;"
PICK = """const item = [...document.querySelectorAll('[role=menu] [role^=menuitem]')].find((i) => i.textContent.startsWith(arguments[0]));
if (!item) return false; item.click(); return true;"""
MENU = "return [...document.querySelectorAll('[role=menu] [role^=menuitem]')].map((i) => i.textContent);"
RIGHT_CLICK = """const c = document.querySelector(`[data-clip-id="${arguments[0]}"]`); const b = c.getBoundingClientRect();
c.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, clientX: b.left + 6, clientY: b.top + 6}));"""
TYPE = """const input = document.querySelector('input[aria-label="Timeline name"]'); if (!input) return false; input.focus();
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, arguments[0]);
input.dispatchEvent(new Event('input', {bubbles: true}));
input.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true})); return true;"""
PICTURE = """const i = document.querySelector('[role=dialog] [data-export-picture] img');
return i?.naturalHeight ? {shape: i.naturalWidth / i.naturalHeight, fit: getComputedStyle(i).objectFit} : null"""
CHECK = """const box = [...document.querySelectorAll('[data-export-timelines] label')].find((l) => l.textContent.includes(arguments[0]));
if (!box) return false; box.querySelector('input').click(); return true;"""


def snap(r):
    return r.s.run(SNAP, retries=3)


def opened(r, name):
    return wait(lambda: next((s for s in [snap(r)] if any(t['open'] and t['name'] == name for t in s['timelines'])), None), 10)


def go(r, name):
    r.s.run(TAB + 't.click(); return true;', name)
    return opened(r, name)


def pick(r, label):
    return wait(lambda: r.s.run(PICK, label), 5)


@flow('timelines', 'New timeline copies the video in 9:16 as a second timeline with tabs; each keeps its cut, format, playhead '
      'and zoom; clips go between them by the menu and the clipboard; undoing a change of the other one goes there and says '
      'so; both export as one job to files named after them; the AI lock holds the tabs; the project opens where it was left')
def timelines(r):
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'portrait.mp4')
    edit = 'window.__nuzky.store.getState().edit(arguments[0])'
    r.s.call(edit, {'type': 'setCanvas', 'width': 1920, 'height': 1080})
    r.add_clip('talk.mp4')
    r.add_clip('portrait.mp4')
    r.check('a project with one timeline shows no tabs', r.s.run(TABS) == [] and len(snap(r)['timelines']) == 1)
    r.shot('one-timeline')

    r.s.run(CLICK, '[data-new-timeline]')
    offered = wait(lambda: r.s.run(MENU), 5)
    r.shot('new-timeline-menu')
    r.check('New timeline offers an empty one, a copy and a copy in each other format',
            [o.split('Reels')[0] for o in offered[:3]] == ['Empty timeline', 'Duplicate this one', 'Duplicate in 9:16'] and len(offered) == 5, offered)
    long_clips = snap(r)['clips']
    r.seek(5_000_000)
    r.s.run('window.__nuzky.store.getState().setZoom(20)')
    pick(r, 'Duplicate in 9:16')
    copy = opened(r, 'Timeline 1 copy')
    r.check('the copy opens in 9:16 with every clip under an id of its own, at its start',
            copy and (copy['canvas']['width'], copy['canvas']['height']) == (1080, 1920) and len(copy['clips']) == len(long_clips)
            and not {c['id'] for c in copy['clips']} & {c['id'] for c in long_clips} and copy['timeUs'] == 0, copy)
    tabs = r.s.run(TABS)
    r.check('the tabs show both', [(t['name'], t['open']) for t in tabs] == [('Timeline 1', False), ('Timeline 1 copy', True)], tabs)

    r.s.run(TAB + "t.dispatchEvent(new MouseEvent('dblclick', {bubbles: true})); return true;", 'Timeline 1 copy')
    named = wait(lambda: r.s.run(TYPE, 'Short'), 5)
    r.check('a double click renames a tab and leaves the keys to the editor', named and opened(r, 'Short')
            and not r.s.run("return !!document.activeElement?.closest('[data-timelines]')"), r.s.run(TABS))

    # A cut and a place of its own on the short one.
    short = snap(r)
    r.s.call(edit, {'type': 'deleteClips', 'clipIds': [short['clips'][1]['id']]})
    wait(lambda: len(snap(r)['clips']) == 1, 5)
    r.seek(2_000_000)
    r.s.run('window.__nuzky.store.getState().setZoom(90)')
    time.sleep(0.5)
    r.shot('short-open')

    back = go(r, 'Timeline 1')
    r.check('the long one is as it was, where the user left it',
            back['clips'] == long_clips and back['canvas']['width'] == 1920 and (back['timeUs'], back['zoom']) == (5_000_000, 20), back)
    again = go(r, 'Short')
    r.check('and so is the short one', len(again['clips']) == 1 and (again['timeUs'], again['zoom']) == (2_000_000, 90), again)
    r.key('PageUp', ctrlKey=True)
    r.check('Ctrl+PgUp goes to the tab before', opened(r, 'Timeline 1'), r.s.run(TABS))

    # Undo of the cut made on the short one, while looking at the long one.
    r.s.run(CLICK, '[data-peek-button=undo]')
    undone = opened(r, 'Short')
    said = wait(lambda: next((t for t in snap(r)['toasts'] if t.startswith('That was on')), None), 5)
    r.shot('undo-elsewhere')
    r.check('undo goes to the timeline it changes and says so', undone and len(undone['clips']) == 2 and said == 'That was on “Short”, so it opened.', [undone, said])

    # Copied by the clip menu to the end of the other, and by the clipboard.
    go(r, 'Timeline 1')
    r.focus_clip(long_clips[1]['id'])
    r.s.run(RIGHT_CLICK, long_clips[1]['id'])
    wait(lambda: r.s.run(CLICK, '[data-copy-to-timeline]'), 5)
    r.shot('copy-to-timeline')
    pick(r, 'Short')
    listed = wait(lambda: next((t for t in snap(r)['timelines'] if t['name'] == 'Short' and t['clips'] == 3), None), 5)
    r.check('Copy to timeline puts the clip at the end of the other and leaves this one', listed and snap(r)['clips'] == long_clips, snap(r))
    r.s.run('window.__nuzky.store.getState().select([arguments[0]])', long_clips[1]['id'])
    r.key('c', ctrlKey=True)
    go(r, 'Short')
    r.key('v', ctrlKey=True)
    r.check('a clip copied on one timeline pastes on the other', wait(lambda: len(snap(r)['clips']) == 4, 5), snap(r))

    # A value still being typed belongs to the timeline it is typed on.
    r.s.run('window.__nuzky.store.getState().select([arguments[0]])', snap(r)['clips'][0]['id'])
    typed = wait(lambda: r.s.run("""const input = document.querySelector('aside[aria-label=Inspector] input[aria-label^="Scale"]:not([type=range])'); if (!input) return false;
input.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '150');
input.dispatchEvent(new Event('input', {bubbles: true})); return true;"""), 5)
    r.s.run(TAB + "t.dispatchEvent(new MouseEvent('mousedown', {bubbles: true, cancelable: true})); t.click(); return true;", 'Timeline 1')
    opened(r, 'Timeline 1')
    go(r, 'Short')
    scale = wait(lambda: r.s.run("return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips)[0].content.transform.scale") == 1.5, 5)
    r.check('a click on a tab saves what was being typed on the timeline it was typed on', typed and scale, [typed, scale])

    # The dialog shows the whole picture of the timeline that is open, also right after the other one was.
    for name, shape in (('Timeline 1', 16 / 9), ('Short', 9 / 16)):
        go(r, name)
        open_dialog(r)
        whole = wait(lambda: (p := r.s.run(PICTURE)) and abs(p['shape'] / shape - 1) < 0.02 and p, 30)
        r.check(f'the export dialog shows the whole picture of {name}', whole and whole['fit'] == 'contain', r.s.run(PICTURE))
        r.shot(f'export-picture-{name}')
        close_dialog(r)
    open_dialog(r)
    r.s.run(CHECK, 'Timeline 1')
    r.s.run(CHECK, 'Short')
    other = wait(lambda: (p := r.s.run(PICTURE)) and p['shape'] > 1 and p, 30)
    r.check('the export dialog shows the timeline chosen instead of the open one', other, r.s.run(PICTURE))
    r.shot('export-picture-chosen')
    close_dialog(r)

    # Both as one job.
    open_dialog(r)
    r.s.run(CHECK, 'Timeline 1')
    r.shot('export-both')
    target = r.work / 'Trip.mp4'
    save_as(r, target)
    job = export_now(r)
    files = {name: r.work / f'Trip - {name}.mp4' for name in ('Timeline 1', 'Short')}
    size = lambda path: subprocess.run(['ffprobe', '-v', 'error', '-select_streams', 'v', '-show_entries', 'stream=width,height', '-of', 'csv=p=0', str(path)],
                                       capture_output=True, text=True).stdout.strip()
    r.shot('exported')
    r.check('both timelines export as one job, each in its format to a file named after it',
            job and job['status'] == 'done' and all(f.exists() for f in files.values()) and size(files['Timeline 1']) == '1920,1080' and size(files['Short']) == '1080,1920',
            [job, {n: size(f) for n, f in files.items()}, r.s.run(DIALOG)])
    close_dialog(r)

    # Deleted and back.
    r.s.run(CLICK, '[data-timeline-menu]')
    r.shot('tab-menu')
    r.check('its menu leaves the tab in view', r.s.run("return document.querySelector('[role=menu]').getBoundingClientRect().bottom <= document.querySelector('[data-timeline-tab][aria-selected=true]').getBoundingClientRect().top"))
    pick(r, 'Delete')
    r.check('deleting one leaves the other without tabs', wait(lambda: r.s.run(TABS) == [], 5) and snap(r)['clips'] == long_clips, r.s.run(TABS))
    r.s.run('return window.__nuzky.store.getState().undo()')
    r.check('undo brings it back with everything on it', (s := opened(r, 'Short')) and len(s['clips']) == 4, snap(r))

    # The AI's run holds the tabs, and shows the user the timeline it goes to.
    bridge = Bridge(r, r.saved_project())
    run = bridge.call('begin_run', {'label': 'Trim the long one'})
    locked = wait(lambda: next((t for t in r.s.run(TABS) if t['why']), None), 10)
    r.check('while the AI edits, the other tabs say why they wait', run['timeline']['name'] == 'Short' and locked and locked['why'] == AI_EDITING, [run, locked])
    bridge.call('apply_edits', {'run_id': run['run_id'], 'request_id': '1', 'edits': [
        {'type': 'openTimeline', 'timelineId': 'timeline-1'}, {'type': 'deleteClips', 'clipIds': [long_clips[1]['id']]}]})
    r.check('the timeline the AI goes to opens', opened(r, 'Timeline 1'), r.s.run(TABS))
    r.shot('ai-lock')
    bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
    bridge.close()
    go(r, 'Short')
    r.seek(1_000_000)
    time.sleep(0.8)
    r.wait_saved()

    saved = json.loads(r.saved_project().read_text())
    r.check('the file says the format that holds timelines, with the open one in its own fields',
            saved['version'] == 16 and [(t['name'], 'content' in t) for t in saved['timelines']] == [('Timeline 1', True), ('Short', False)], saved['timelines'][1])
    r.s.close()
    r.s = Session()
    wait(lambda: r.s.run('return !!window.__nuzky?.store.getState().snap', retries=3), 60)
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    r.check('the project opens again on the timeline it was left on', opened(r, 'Short'), r.s.run(TABS))
    r.check('at the time and zoom it was left at', wait(lambda: (snap(r)['timeUs'], snap(r)['zoom']) == (1_000_000, 90), 5), snap(r))
    r.s.run('window.__nuzky.keysQuestion.setState({due: false})')
    time.sleep(1.5)
    r.shot('reopened')
    r.check('nothing went wrong', r.errors() == [], r.errors())
