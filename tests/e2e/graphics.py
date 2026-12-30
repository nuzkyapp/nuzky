"""Motion graphics an agent writes as a scene. An agent adds a lower third with apply_edits and the app shows it at once:
on the timeline with its name, in the inspector with its inputs and its Transform, and in the preview where its
artboard anchors it. The user rewrites the name in the inspector with the keyboard, the preview changes only in the
graphic's corner, and Undo brings the old name back; while an agent works the field is locked and says why. A split at
the playhead leaves two clips that carry its motion on and keep their own values. A counter's new number shows in the
preview once it has counted."""
import time

from e2e.harness import AI_EDITING, FIXTURES, MODELS, Bridge, changed_share, flow, press, preview_crop, preview_rect, wait
from e2e.speech_model import Models
from e2e.text_style import select_all

TALK = FIXTURES / 'desk-talk.mp4'
PROJECT = 'return window.__nuzky.store.getState().snap.project'
INSPECTOR = 'aside[aria-label=Inspector]'
LOWER_THIRD = {
    'name': 'Lower third',
    'inputs': {'name': 'name', 'role': 'role'},
    'artboard': {'anchor': 'bottomLeft'},
    'root': {'type': 'plate', 'enter': {'preset': 'wipe', 'dur': 0.6}, 'exit': {'preset': 'wipe', 'from': 'right'}, 'children': [
        {'type': 'row', 'gap': 20, 'children': [
            {'type': 'box', 'w': 6, 'h': 'fill', 'fill': 'accent', 'radius': 3, 'enter': {'preset': 'grow', 'from': 'top', 'at': 0.2}},
            {'type': 'stack', 'gap': 12, 'clip': True, 'enter': {'preset': 'rise', 'at': 0.25, 'stagger': 0.08}, 'children': [
                {'type': 'text', 'id': 'name', 'role': 'title', 'text': 'Dianne Glavaš', 'maxLines': 1},
                {'type': 'text', 'id': 'role', 'role': 'label', 'text': 'Creativity coach', 'color': 'muted'}]}]}]},
}
LONGER_NAME = 'Dianne Glavas Montgomery Jr'
GUIDE_COUNTER = {
    'name': 'Customers', 'inputs': {'count': 'count', 'label': 'label'}, 'artboard': {'anchor': 'center'},
    'root': {'type': 'plate', 'enter': {'preset': 'rise', 'at': 'twelve-0.3'}, 'children': [
        {'type': 'number', 'id': 'count', 'value': 12400, 'color': 'accent', 'enter': {'preset': 'count', 'at': 'twelve'}},
        {'type': 'text', 'id': 'label', 'role': 'label', 'text': 'customers in a year', 'color': 'muted'}]},
}


def graphics(r):
    return [c for t in r.s.run(PROJECT, retries=3)['tracks'] for c in t['clips'] if c['content']['type'] == 'graphic']


def values(r, clip_id):
    return next(c['content'].get('values') or {} for c in graphics(r) if c['id'] == clip_id)


def preview(r):
    path = r.work / f'preview-{time.time_ns()}.png'
    r.s.screenshot(path)
    return preview_crop(path, preview_rect(r))


def fields(r):
    """The inspector's input fields: label, value and whether they are disabled, with their tooltip."""
    return r.s.run(f"""return [...document.querySelectorAll('{INSPECTOR} textarea, {INSPECTOR} input')]
        .map((f) => ({{label: f.getAttribute('aria-label'), value: f.value, disabled: f.disabled, why: f.title || f.closest('[title]')?.title || null}}))""")


def tabs(r):
    return r.s.run("return [...document.querySelectorAll('[role=tablist][aria-label=\"Clip settings\"] [data-tab]')].map((t) => t.dataset.tab)")


def agent_edits(r, label, edits):
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': label})['run_id']
        done = bridge.call('apply_edits', {'run_id': run, 'request_id': label, 'edits': edits})
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    return done


def type_into(r, field, text):
    """Selects the field's text, as Ctrl+A does, and types over it key by key."""
    if not wait(lambda: select_all(r, field), 5):
        raise RuntimeError(f'the text of {field} did not stay selected')
    for key in text:
        press('space' if key == ' ' else key)


def keyboard_to(r, label, presses=4):
    """Tab from the inspector's chosen tab until the field named `label` has the keyboard."""
    r.s.run("document.querySelector('[role=tablist][aria-label=\"Clip settings\"] [aria-selected=true]').focus()")
    for _ in range(presses):
        press('Tab')
        if r.s.run('return document.activeElement?.getAttribute("aria-label")') == label:
            return True
    return False


@flow('graphics', 'An agent\'s lower third shows at once on the timeline, in the inspector with its inputs and in the preview at the '
      'bottom left; a longer name typed in the inspector changes only that corner and undoes in one step, the field locks '
      'while an agent works, a split keeps each half\'s values, and a counter shows its new number')
def graphics_flow(r):
    r.import_media(TALK)
    r.add_clip(TALK.name)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, background: null, backgroundBlur: null, fps: null})")
    wait(lambda: r.s.run(PROJECT)['canvas']['width'] == 1920, 5)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    r.seek(3_000_000)
    time.sleep(1)
    plain = preview(r)
    r.shot('graphic-none')

    done = agent_edits(r, 'Add a lower third', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 5_000_000, 'scene': LOWER_THIRD}])
    added = done['created'][0]
    if not r.check('the app shows the agent\'s graphic at once', wait(lambda: any(c['id'] == added for c in graphics(r)), 5), done):
        return
    r.check('the timeline names it after its scene', wait(lambda: r.s.run(
        f"return document.querySelector('[data-clip-id=\"{added}\"]')?.textContent.includes('Lower third')"), 5))
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [added])
    shown_tabs = wait(lambda: tabs(r), 5)
    r.check('its inspector has its inputs first, then Transform', shown_tabs == ['graphic', 'transform'], shown_tabs)
    inputs = wait(lambda: fields(r), 5)
    r.check('a field for each input, named after it, in the order the graphic shows them, at what it shows',
            [(f['label'], f['value']) for f in inputs or []] == [('Name', 'Dianne Glavaš'), ('Role', 'Creativity coach')], inputs)
    r.shot('graphic-selected')

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    shown = preview(r)
    w, h = shown.size
    corner = (0, round(h * 0.7), round(w * 0.45), h)
    lower = (0, round(h * 0.6), w, h)
    rest = (round(w * 0.5), 0, w, round(h * 0.6))
    r.check('the preview draws it at the bottom left and nowhere else',
            changed_share(plain.crop(corner), shown.crop(corner)) > 0.1 and changed_share(plain.crop(rest), shown.crop(rest)) < 0.01,
            (changed_share(plain.crop(corner), shown.crop(corner)), changed_share(plain.crop(rest), shown.crop(rest))))

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [added])
    name_field = f"document.querySelector('{INSPECTOR} textarea[aria-label=Name]')"
    r.check('the keyboard reaches Name from the inspector\'s tabs', wait(lambda: r.s.run(f'return !!{name_field}'), 5) and keyboard_to(r, 'Name'))
    type_into(r, name_field, 'Nobody')
    press('Escape')
    r.check('Esc puts the name back and changes nothing',
            wait(lambda: r.s.run(f'return {name_field}.value') == 'Dianne Glavaš', 3) and values(r, added) == {},
            [r.s.run(f'return {name_field}.value'), values(r, added)])
    keyboard_to(r, 'Name')
    type_into(r, name_field, LONGER_NAME)
    r.check('typing changes nothing until Enter', values(r, added) == {}, values(r, added))
    press('Return')
    r.check('Enter saves the name as the graphic\'s value', wait(lambda: values(r, added) == {'name': LONGER_NAME}, 5), values(r, added))
    r.check('the field shows the new name', r.s.run(f'return {name_field}.value') == LONGER_NAME, r.s.run(f'return {name_field}.value'))
    r.shot('graphic-inputs-renamed')

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    renamed = preview(r)
    r.shot('graphic-renamed-preview')
    r.check('the preview changes in the graphic\'s corner and nowhere else',
            changed_share(shown.crop(lower), renamed.crop(lower)) > 0.01 and changed_share(shown.crop(rest), renamed.crop(rest)) < 0.002,
            (changed_share(shown.crop(lower), renamed.crop(lower)), changed_share(shown.crop(rest), renamed.crop(rest))))

    r.key('z', ctrlKey=True)
    r.check('one Undo brings the old name back', wait(lambda: values(r, added) == {}, 5), values(r, added))
    time.sleep(1)
    r.check('the preview is as before the change', changed_share(shown, preview(r)) < 0.002, changed_share(shown, preview(r)))

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [added])
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Look at the graphic'})['run_id']
        locked = wait(lambda: (f := fields(r)) and all(x['disabled'] for x in f) and f, 5)
        r.check('while an agent works the fields are locked and say why', locked and all(x['why'] == AI_EDITING for x in locked), locked or fields(r))
        faded = r.s.run(f"return getComputedStyle({name_field}).opacity")
        r.check('and the agent\'s words stay readable in them', faded == '1', faded)
        r.shot('graphic-inputs-locked')
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    r.check('they open again once it ends', wait(lambda: (f := fields(r)) and not any(x['disabled'] for x in f), 5), fields(r))

    r.seek(1_300_000)
    time.sleep(1)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    entering = preview(r)
    r.s.call(f"window.__nuzky.store.getState().edit({{type: 'splitClip', clipId: '{added}', atUs: 1300000}})")
    r.check('a split leaves two clips of the graphic', wait(lambda: len(graphics(r)) == 2, 5), graphics(r))
    r.shot('graphic-split')
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    r.check('the wipe goes on across the cut instead of starting again', changed_share(entering, preview(r)) < 0.002)

    halves = [c['id'] for c in graphics(r)]
    other = next(i for i in halves if i != added)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [other])
    wait(lambda: r.s.run(f'return !!{name_field}'), 5)
    keyboard_to(r, 'Name')
    type_into(r, name_field, 'Jana')
    press('Return')
    r.check('a name typed in one half of a split changes only that half',
            wait(lambda: values(r, other) == {'name': 'Jana'}, 5) and values(r, added) == {}, [values(r, other), values(r, added)])
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', halves)
    time.sleep(0.5)
    r.check('two graphics selected show no inputs', tabs(r) == [] and not {f['label'] for f in fields(r)} & {'Name', 'Accent'}, [tabs(r), fields(r)])

    done = agent_edits(r, 'Add a counter', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 5_000_000, 'scene': GUIDE_COUNTER,
                                             'cues': [{'name': 'twelve', 'timeUs': 1_500_000}]}])
    counter = done['created'][0]
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [counter])
    inputs = wait(lambda: fields(r), 5)
    r.check('the counter\'s number and words are fields, the number first',
            [(f['label'], f['value']) for f in inputs or []] == [('Count', '12400'), ('Label', 'customers in a year')], inputs)
    r.seek(4_500_000)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    counted = preview(r)
    r.shot('graphic-counter-before')
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [counter])
    count_field = f"document.querySelector('{INSPECTOR} input[aria-label=Count]')"
    wait(lambda: r.s.run(f'return !!{count_field}'), 5)
    keyboard_to(r, 'Count')
    type_into(r, count_field, '98,765')
    press('Return')
    r.check('98,765 typed with its comma is the counter\'s new value', wait(lambda: values(r, counter) == {'count': 98765}, 5), values(r, counter))
    r.shot('graphic-counter-inputs')
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    recounted = preview(r)
    r.shot('graphic-counter-after')
    middle = (round(w * 0.3), round(h * 0.3), round(w * 0.7), round(h * 0.7))
    far = (0, 0, round(w * 0.25), round(h * 0.25))
    r.check('after counting, the preview shows another number in the middle and nothing else changes',
            changed_share(counted.crop(middle), recounted.crop(middle)) > 0.005 and changed_share(counted.crop(far), recounted.crop(far)) < 0.002,
            (changed_share(counted.crop(middle), recounted.crop(middle)), changed_share(counted.crop(far), recounted.crop(far))))


DIAL = {
    'name': 'Weather dial', 'inputs': {'degrees': 'degrees', 'place': 'place'},
    'three': {
        'background': '#14323A',
        'lights': [{'type': 'directional', 'id': 'sun', 'position': [-5, 7, 8]}, {'type': 'directional', 'position': [6, 2, -5], 'color': '#5BC8FF'}],
        'objects': [
            {'type': 'box', 'points': {'tiles': [18, 11], 'rows': 7, 'columns': 5}, 'position': ['px', 'py', -1.5], 'size': ['pw', 'ph', 0.6], 'color': '#1F5E6B'},
            {'type': 'cylinder', 'radius': 2.4, 'height': 0.5, 'rotation': [90, 'sin(t)*8', 0], 'color': '#D98E4A', 'metalness': 1, 'roughness': 0.3},
            {'type': 'text', 'id': 'degrees', 'value': 31, 'countUp': 'out(0.2, 0.8)', 'suffix': ' °C', 'width': 3, 'position': [0, 0, 0.5]},
            {'type': 'text', 'id': 'place', 'text': 'Příbram', 'size': 1.2, 'position': [0, -3.6, 0], 'color': '#FFB25E'}]},
}


@flow('graphics-3d', 'An agent\'s 3D scene shows in the preview at once with its words and number as fields in the inspector; a new number '
      'and place typed there show in the scene, it plays without stopping, and one part changed by the agent changes only that')
def graphics_3d_flow(r):
    r.import_media(TALK)
    r.add_clip(TALK.name)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, background: null, backgroundBlur: null, fps: null})")
    wait(lambda: r.s.run(PROJECT)['canvas']['width'] == 1920, 5)
    r.seek(3_000_000)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    plain = preview(r)

    done = agent_edits(r, 'Add a dial', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 6_000_000, 'scene': DIAL}])
    added = done['created'][0]
    r.check('the scene is as an agent meant it, without a finding', all(not g['findings'] for g in done['graphics']), done.get('graphics'))
    r.check('the preview draws the scene over the whole picture', wait(lambda: changed_share(plain, preview(r)) > 0.5, 20))
    time.sleep(2)
    shown = preview(r)
    r.shot('three-shown')

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [added])
    inputs = wait(lambda: fields(r), 5)
    r.check('its number and its words are fields', [(f['label'], f['value']) for f in inputs or []] == [('Degrees', '31'), ('Place', 'Příbram')], inputs)
    r.shot('three-inputs')
    degrees = f"document.querySelector('{INSPECTOR} input[aria-label=Degrees]')"
    r.s.run(f'{degrees}.focus()')
    type_into(r, degrees, '12')
    press('Return')
    r.check('the typed number is the scene\'s value', wait(lambda: values(r, added) == {'degrees': 12}, 5), values(r, added))
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(2)
    changed = preview(r)
    r.shot('three-changed')
    w, h = shown.size
    dial, corner = (round(w * 0.4), round(h * 0.4), round(w * 0.6), round(h * 0.6)), (round(w * 0.05), round(h * 0.05), round(w * 0.2), round(h * 0.2))
    r.check('the dial shows another number and the wall stays as it was',
            changed_share(shown.crop(dial), changed.crop(dial)) > 0.02 and changed_share(shown.crop(corner), changed.crop(corner)) < 0.01,
            (changed_share(shown.crop(dial), changed.crop(dial)), changed_share(shown.crop(corner), changed.crop(corner))))

    before = r.s.run('return window.__nuzky.store.getState().timeUs')
    r.key(' ')
    time.sleep(2)
    r.shot('three-playing')
    r.key(' ')
    r.check('the preview plays through the scene', r.s.run('return window.__nuzky.store.getState().timeUs') > before + 1_000_000, before)

    r.seek(3_000_000)
    agent_edits(r, 'Turn the disc white', [{'type': 'updateGraphic', 'clipId': added, 'set': {'three.objects[1].color': '#FFFFFF', 'three.objects[1].metalness': 0}}])
    time.sleep(2)
    white = preview(r)
    r.shot('three-white')
    r.check('one part the agent changed changes in the preview and the typed number stays',
            changed_share(changed.crop(dial), white.crop(dial)) > 0.02 and values(r, added) == {'degrees': 12}, values(r, added))


PERSON_MODELS = {
    '/huggingface.co/Younicorn/rf-detr-seg-nano-ONNX/resolve/23de68c72e31ae35373be9a4f5b582a03097c987/onnx/model_int8.onnx':
        'rf-detr-seg-nano-int8.onnx',
    '/github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/rvm_mobilenetv3_fp32.onnx': 'rvm-mobilenetv3.onnx',
    '/media.githubusercontent.com/media/opencv/opencv_zoo/26cc381e4d2594bb9f47a26eb8fd96c94a13660d/models/face_detection_yunet/face_detection_yunet_2026may.onnx':
        'yunet-2026may.onnx',
    '/github.com/tomasmach/nuzky-models/releases/download/birefnet-lite-1/birefnet-lite.onnx': 'birefnet-lite.onnx',
}
STAGE = {'name': 'Stage', 'three': {'background': '#14323A', 'lights': [{'type': 'directional', 'position': [-5, 7, 8]}], 'objects': [
    {'type': 'box', 'position': ['px', 'py', -3], 'size': ['pw*2', 'ph*2', 0.6], 'color': '#1F5E6B'}, {'type': 'person'}]}}
PANEL = f"return document.querySelector('{INSPECTOR}')?.innerText ?? ''"


def without_models(r):
    (r.work / 'data/nuzky/models').mkdir(parents=True, exist_ok=True)
    r.models = Models({url: MODELS / name for url, name in PERSON_MODELS.items()})
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


@flow('graphics-3d-person', 'A 3D scene with the person in it says in its inspector that it needs the person models, with their size; '
      'Download gets them and the person then stands in the scene with what they hold', before=without_models)
def graphics_3d_person_flow(r):
    r.import_media(TALK)
    r.add_clip(TALK.name)
    r.seek(1_500_000)
    done = agent_edits(r, 'Put her on a stage', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 1_000_000, 'scene': STAGE}])
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [done['created'][0]])
    r.check('a graphic without inputs has no tabs, only its Transform', wait(lambda: 'Transform' in r.s.run(PANEL), 5) and tabs(r) == [], [tabs(r), r.s.run(PANEL)])
    r.check('the inspector says what it needs and how large it is',
            wait(lambda: 'Showing and exporting it needs the person models (204 MB)' in r.s.run(PANEL), 10), r.s.run(PANEL))
    waiting = preview(r)
    r.shot('person-needs-models')
    r.s.run(f"[...document.querySelectorAll('{INSPECTOR} button')].find((b) => b.textContent.trim() === 'Download').click()")
    r.check('once they are here it asks for nothing', wait(lambda: 'person models' not in r.s.run(PANEL), 120), r.s.run(PANEL))
    r.check('every model came once', sorted(q['path'] for q in r.models.requests) == sorted(PERSON_MODELS), r.models.requests)
    found = "return Object.values(window.__nuzky.store.getState().jobs).filter((j) => j.kind === 'matte').map((j) => j.status)"
    r.check('the person is found without anything else being asked', wait(lambda: (s := r.s.run(found)) and 'running' not in s, 240), r.s.run(found))
    time.sleep(3)
    r.shot('person-on-stage')
    r.check('the preview puts them on the stage', changed_share(waiting, preview(r)) > 0.05, None)


SHEETS = {'name': 'Nine sheets to two', 'fields': {'colors': ['#14213A', '#2E6A78', '#E0A13A'], 'font': 'Literata', 'beats': [
    {'title': 'Nine sheets a week', 'things': [{'id': 'sheet', 'draw': 'document', 'count': 9}]},
    {'at': 2.5, 'title': 'Now two', 'things': [{'id': 'sheet', 'count': 2}]},
    {'at': 4.5, 'clear': True, 'title': 'Time for clients', 'cells': [{'value': 6, 'of': 8, 'suffix': ' h', 'text': 'back a day'}]}]}}


@flow('colour-fields', 'Colour fields move the video aside in the preview; their inspector asks for the person model alone and '
      'lists every beat\'s words and numbers without a Transform tab; a longer title and another number show and undo', before=without_models)
def colour_fields_flow(r):
    r.import_media(TALK)
    r.add_clip(TALK.name)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, background: null, backgroundBlur: null, fps: null})")
    wait(lambda: r.s.run(PROJECT)['canvas']['width'] == 1920, 5)
    r.seek(3_000_000)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    plain = preview(r)
    done = agent_edits(r, 'Show the sheets', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 7_000_000, 'scene': SHEETS}])
    added = done['created'][0]
    r.check('the scene is as an agent meant it, without a finding', all(not g['findings'] for g in done['graphics']), done.get('graphics'))
    r.check('the preview shows the fields beside the video', wait(lambda: changed_share(plain, preview(r)) > 0.5, 20))

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [added])
    r.check('it has no tabs, only its own fields', wait(lambda: fields(r), 5) and tabs(r) == [], tabs(r))
    r.check('it asks for the person model alone',
            wait(lambda: 'Showing and exporting it needs the person model (54 MB)' in r.s.run(PANEL), 10), r.s.run(PANEL))
    r.shot('fields-inputs')
    shown = [(f['label'], f['value']) for f in fields(r)]
    r.check('every beat\'s words and numbers are fields', shown == [
        ('Title 1', 'Nine sheets a week'), ('Title 2', 'Now two'), ('Title 3', 'Time for clients'), ('Number 3.1', '6'), ('Text 3.1', 'back a day')], shown)
    r.s.run(f"[...document.querySelectorAll('{INSPECTOR} button')].find((b) => b.textContent.trim() === 'Download').click()")
    r.check('once it is here it asks for nothing', wait(lambda: 'person model' not in r.s.run(PANEL), 60), r.s.run(PANEL))
    r.check('its two files came', sorted(q['path'].rsplit('/', 1)[1] for q in r.models.requests) == ['model_int8.onnx', 'rvm_mobilenetv3_fp32.onnx'], r.models.requests)

    before = preview(r)
    title = f"document.querySelector('{INSPECTOR} textarea[aria-label=\"Title 1\"]')"
    r.s.run(f'{title}.focus()')
    type_into(r, title, 'Nine long sheets for every client')
    press('Return')
    r.check('the typed title is the graphic\'s value', wait(lambda: values(r, added) == {'title 1': 'Nine long sheets for every client'}, 5), values(r, added))
    time.sleep(2)
    r.shot('fields-longer-title')
    r.check('it shows in the preview', changed_share(before, preview(r)) > 0.01, None)
    r.s.run('window.__nuzky.store.getState().undo()')
    r.check('Undo brings the old title back', wait(lambda: values(r, added) == {}, 5), values(r, added))
    number = f"document.querySelector('{INSPECTOR} input[aria-label=\"Number 3.1\"]')"
    r.seek(7_000_000)
    time.sleep(1)
    six = preview(r)
    r.s.run(f'{number}.focus()')
    type_into(r, number, '3')
    press('Return')
    r.check('the typed number is the graphic\'s value', wait(lambda: values(r, added) == {'number 3.1': 3}, 5), values(r, added))
    time.sleep(2)
    r.shot('fields-number')
    r.check('its share of the field changes with it', changed_share(six, preview(r)) > 0.02, None)
