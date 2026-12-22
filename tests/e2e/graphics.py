"""Motion graphics an agent writes as a scene. An agent adds a lower third with apply_edits and the app shows it at once:
on the timeline with its name, in the inspector with its inputs and its Transform, and in the preview where its
artboard anchors it. The user rewrites the name in the inspector with the keyboard, the preview changes only in the
graphic's corner, and Undo brings the old name back; while an agent works the field is locked and says why. A split at
the playhead leaves two clips that carry its motion on and keep their own values. A counter's new number shows in the
preview once it has counted. A graphic Nuzky designed has its words and its Look in the inspector: another look and
colour design it again with the same words, each undone in one step."""
import time

from e2e.harness import AI_EDITING, ROOT, Bridge, changed_share, flow, press, preview_crop, preview_rect, wait

SAMPLE = ROOT / 'assets' / 'sample' / 'spotlight-effect.mp4'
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


DESIGNED = {'kind': 'number', 'title': 'Customers', 'value': 12400, 'unit': 'people', 'icon': 'users', 'look': 'studio',
            'color': '#2B3FA0', 'accent': '#FF7A45'}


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
    return r.s.run(f"""return [...document.querySelectorAll('{INSPECTOR} [role=tabpanel] textarea, {INSPECTOR} [role=tabpanel] input')]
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
    def selected():
        r.s.run(f'{field}.select()')
        time.sleep(0.15)
        return r.s.run(f'return {field}.selectionEnd - {field}.selectionStart === {field}.value.length')
    # Taking the keyboard, a field may still put its caret at the end after the text was selected.
    wait(selected, 3)
    for key in text:
        press('space' if key == ' ' else key)


def keyboard_to(r, label, presses=4):
    """Tab from the inspector's chosen tab until the field named `label` has the keyboard."""
    r.s.run("document.querySelector('[role=tablist][aria-label=\"Clip settings\"] [aria-selected=true]').focus()")
    for _ in range(presses):
        r.s.run('window.__left = document.activeElement')
        press('Tab')
        # On a busy machine the key arrives later, and a field that takes the keyboard drops what was selected in it.
        wait(lambda: r.s.run('return document.activeElement !== window.__left'), 3)
        if r.s.run('return document.activeElement?.getAttribute("aria-label")') == label:
            return True
    return False


@flow('graphics', 'An agent\'s lower third shows at once on the timeline, in the inspector with its inputs and in the preview at the '
      'bottom left; a longer name typed in the inspector changes only that corner and undoes in one step, the field locks '
      'while an agent works, a split keeps each half\'s values, and a counter shows its new number; a graphic Nuzky designed takes another look and colour')
def graphics_flow(r):
    r.import_media(SAMPLE)
    r.add_clip(SAMPLE.name)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, background: null, backgroundBlur: null, fps: null})")
    wait(lambda: r.s.run(PROJECT)['canvas']['width'] == 1920, 5)
    r.seek(3_000_000)
    time.sleep(1)
    plain = preview(r)
    r.shot('graphic-none')

    done = agent_edits(r, 'Add a lower third', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 5_000_000, 'scene': LOWER_THIRD}])
    added = done['select'][0]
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
    time.sleep(1)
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
    r.check('two graphics selected show no inputs', tabs(r) == [] and fields(r) == [], [tabs(r), fields(r)])

    done = agent_edits(r, 'Add a counter', [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 5_000_000, 'scene': GUIDE_COUNTER,
                                             'cues': [{'name': 'twelve', 'timeUs': 1_500_000}]}])
    counter = done['select'][0]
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

    done = agent_edits(r, 'Add a designed number', [{'type': 'addGraphic', 'startUs': 8_000_000, 'durationUs': 5_000_000, 'scene': DESIGNED}])
    designed = done['select'][0]
    kit = lambda: next(c['content']['scene']['kit'] for c in graphics(r) if c['id'] == designed)
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [designed])
    inputs = wait(lambda: fields(r), 5)
    r.check('a graphic built in 3D has its words and number as fields',
            [f['label'] for f in inputs or []] == ['Title', 'Value', 'Unit', 'Color', 'Accent'], inputs)
    r.seek(11_000_000)
    time.sleep(2)
    built = preview(r)
    r.shot('graphic-designed-studio')
    look = f"[...document.querySelectorAll('{INSPECTOR} [role=group][aria-label=Look] button')]"
    r.check('Look offers the looks with its own chosen',
            r.s.run(f"return {look}.map((b) => [b.dataset.seg, b.getAttribute('aria-pressed')])")
            == [['studio', 'true'], ['poster', 'false'], ['paper', 'false'], ['clean', 'false'], ['shot', 'false']])
    r.s.run(f"{look}.find((b) => b.dataset.seg === 'paper').click()")
    r.check('another look designs it again with the same words', wait(lambda: kit()['look'] == 'paper', 5) and kit()['title'] == 'Customers', kit())
    time.sleep(2)
    paper = preview(r)
    r.shot('graphic-designed-paper')
    r.check('and the preview shows it', changed_share(built, paper) > 0.2, changed_share(built, paper))
    r.key('z', ctrlKey=True)
    r.check('one Undo brings the look back', wait(lambda: kit()['look'] == 'studio', 5), kit())
