"""Motion graphics an agent writes as a scene. An agent adds a lower third with apply_edits and the app shows it at once:
on the timeline with its name, in the inspector with only its Transform, and in the preview where its artboard anchors
it. A split at the playhead leaves two clips that carry its motion on, so the preview is the same across the cut."""
import time

from e2e.harness import ROOT, Bridge, changed_share, flow, preview_crop, preview_rect, wait

SAMPLE = ROOT / 'assets' / 'sample' / 'spotlight-effect.mp4'
PROJECT = 'return window.__nuzky.store.getState().snap.project'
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


def graphics(r):
    return [c for t in r.s.run(PROJECT, retries=3)['tracks'] for c in t['clips'] if c['content']['type'] == 'graphic']


def preview(r):
    path = r.work / f'preview-{time.time_ns()}.png'
    r.s.screenshot(path)
    return preview_crop(path, preview_rect(r))


@flow('graphics', 'An agent\'s lower third shows at once on the timeline with its name, in the inspector with its Transform and in '
      'the preview at the bottom left; a split at the playhead carries its motion on')
def graphics_flow(r):
    r.import_media(SAMPLE)
    r.add_clip(SAMPLE.name)
    r.s.call("window.__nuzky.store.getState().edit({type: 'setCanvas', width: 1920, height: 1080, background: null, backgroundBlur: null, fps: null})")
    wait(lambda: r.s.run(PROJECT)['canvas']['width'] == 1920, 5)
    r.seek(3_000_000)
    time.sleep(1)
    plain = preview(r)
    r.shot('graphic-none')

    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Add a lower third'})['run_id']
        edits = [{'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 5_000_000, 'scene': LOWER_THIRD}]
        done = bridge.call('apply_edits', {'run_id': run, 'request_id': 'lower-third', 'edits': edits})
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    added = done['select'][0]
    if not r.check('the app shows the agent\'s graphic at once', wait(lambda: any(c['id'] == added for c in graphics(r)), 5), done):
        return
    r.check('the timeline names it after its scene', wait(lambda: r.s.run(
        f"return document.querySelector('[data-clip-id=\"{added}\"]')?.textContent.includes('Lower third')"), 5))
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [added])
    tabs = wait(lambda: r.s.run("return [...document.querySelectorAll('[role=tablist][aria-label=\"Clip settings\"] [data-tab]')].map((t) => t.dataset.tab)"), 5)
    r.check('its inspector has only Transform, as it moves by its own scene', tabs == ['transform'], tabs)
    time.sleep(1)
    r.shot('graphic-selected')

    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    shown = preview(r)
    w, h = shown.size
    corner = (0, round(h * 0.7), round(w * 0.45), h)
    rest = (round(w * 0.5), 0, w, round(h * 0.6))
    r.check('the preview draws it at the bottom left and nowhere else',
            changed_share(plain.crop(corner), shown.crop(corner)) > 0.1 and changed_share(plain.crop(rest), shown.crop(rest)) < 0.01,
            (changed_share(plain.crop(corner), shown.crop(corner)), changed_share(plain.crop(rest), shown.crop(rest))))

    r.seek(1_300_000)
    time.sleep(1)
    entering = preview(r)
    r.s.call(f"window.__nuzky.store.getState().edit({{type: 'splitClip', clipId: '{added}', atUs: 1300000}})")
    r.check('a split leaves two clips of the graphic', wait(lambda: len(graphics(r)) == 2, 5), graphics(r))
    r.shot('graphic-split')
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [])
    time.sleep(1)
    r.check('the wipe goes on across the cut instead of starting again', changed_share(entering, preview(r)) < 0.002)
