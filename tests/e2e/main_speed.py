"""Issue #468: two takes of a talking head on the main track with captions, a title across the cut, b-roll and music
kept in place. Typing 1.5 into the shared Speed field of both takes keeps the captions, their words, the title and the
b-roll over the same picture, 1.5 times sooner and shorter, the b-roll playing 1.5 times faster, and leaves the music
where it was; one Ctrl+Z brings everything back. An agent's speed change through MCP does the same and undoes with its run."""
import json, time

from e2e.harness import FIXTURES, Bridge, flow, settled, wait
from e2e.layout import drag

TYPE = """const el = document.querySelector(arguments[0]); el.focus();
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, arguments[1]);
el.dispatchEvent(new Event('input', {bubbles: true}));
el.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true})); return true;"""

PROJECT = 'return window.__nuzky.store.getState().snap.project'
EDIT = "window.__nuzky.store.getState().edit(arguments[0]).then((s) => (s ? 'done' : 'refused'))"
FIELD = 'aside[aria-label=Inspector] input[aria-label="Speed value"]'
# Microseconds a mapped time may be off by rounding.
CLOSE = 2_000


def asset(project, name):
    return next(a['id'] for a in project['assets'] if a['name'] == name)


def layout(project):
    """Where the user sees each thing: the takes, captions with their words' times on the timeline, the title, the
    b-roll with its speed and the music."""
    main = next(t for t in project['tracks'] if t['id'] == 'main')
    captions = next(t for t in project['tracks'] if t['kind'] == 'text' and t['name'] == 'Captions')
    title = next(t for t in project['tracks'] if t['kind'] == 'text' and t['name'] != 'Captions')['clips'][0]
    broll = next(t for t in project['tracks'] if t['kind'] == 'video' and t['id'] != 'main')['clips'][0]
    music = next(t for t in project['tracks'] if t.get('keepInPlace'))['clips'][0]
    return {
        'main': [(c['startUs'], c['durationUs'], c['content']['speed']) for c in main['clips']],
        'captions': [[c['startUs'], c['startUs'] + c['durationUs']] + [c['startUs'] + w['startUs'] for w in c['content']['words']]
                     for c in captions['clips']],
        'title': [title['startUs'], title['startUs'] + title['durationUs']],
        'broll': [broll['startUs'], broll['startUs'] + broll['durationUs'], broll['content']['speed']],
        'music': [music['startUs'], music['durationUs']],
    }


def near(a, b):
    """Times within rounding; speeds, which the file keeps as 32-bit floats, within a thousandth."""
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(near(a[k], b[k]) for k in a)
    if isinstance(a, (list, tuple)):
        return len(a) == len(b) and all(near(x, y) for x, y in zip(a, b))
    return abs(a - b) <= (1e-3 if isinstance(a, float) or isinstance(b, float) else CLOSE)


@flow('main_speed', 'Speeding up the takes on the main track keeps captions, a title and b-roll over the same picture and music in '
      'place, as one undo step; an agent\'s speed change through MCP does the same')
def main_speed(r):
    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'portrait.mp4', FIXTURES / 'music.mp3')
    r.add_clip('talk.mp4')
    r.add_clip('talk.mp4')
    project = r.s.run(PROJECT)
    first, second = (c['id'] for c in r.track())
    cut = r.track()[1]['startUs']
    word = lambda text, start: {'text': text, 'startUs': start, 'endUs': start + 400_000}
    for edit in [
        {'type': 'addCaptions', 'style': {'fontSize': 95, 'color': '#ffffff'}, 'segments': [
            {'startUs': 1_000_000, 'endUs': 3_000_000, 'text': 'right here', 'words': [word('right', 1_000_000), word('here', 2_000_000)]},
            {'startUs': 16_000_000, 'endUs': 18_000_000, 'text': 'and there', 'words': [word('and', 16_200_000), word('there', 17_200_000)]}]},
        {'type': 'addText', 'startUs': cut - 2_000_000, 'text': 'Day two', 'style': {'fontSize': 80, 'color': '#ffffff'}},
        {'type': 'addOverlay', 'assetId': asset(project, 'portrait.mp4'), 'startUs': 20_000_000, 'durationUs': 4_000_000},
        {'type': 'addClip', 'assetId': asset(project, 'music.mp3'), 'startUs': 0, 'trackId': None},
    ]:
        done = r.s.call(EDIT, edit)
        if done.get('value') != 'done':
            raise RuntimeError(f'{edit["type"]} failed: {done}')
    r.s.run('window.__nuzky.store.getState().setZoom(40)')
    # A taller timeline shows every track whole in the screenshots.
    drag(r, 'timeline', 0, -200)
    before = layout(r.s.run(PROJECT))
    r.s.run('window.__nuzky.store.getState().select(arguments[0])', [first, second])
    r.check('both takes selected show Speed in the inspector', wait(lambda: r.s.run(f"return !!document.querySelector('{FIELD}')"), 5))
    settled(r)
    time.sleep(1)
    r.shot('before')

    r.s.run(TYPE, FIELD, '1.5')
    sped = lambda: [s for _, _, s in layout(r.s.run(PROJECT))['main']]
    r.check('typing 1.5 speeds both takes up', wait(lambda: sped() == [1.5, 1.5], 5), sped())
    after = layout(r.s.run(PROJECT))
    faster = lambda times: [round(t / 1.5) for t in times]
    r.check('the captions and their words come 1.5 times sooner, over the same words of the picture',
            near(after['captions'], [faster(c) for c in before['captions']]), {'before': before['captions'], 'after': after['captions']})
    r.check('the title across the cut stays over the same picture on both sides of it',
            near(after['title'], faster(before['title'])), {'before': before['title'], 'after': after['title']})
    r.check('the b-roll covers the same picture and plays 1.5 times faster',
            near(after['broll'][:2], faster(before['broll'][:2])) and abs(after['broll'][2] - 1.5) < 1e-3,
            {'before': before['broll'], 'after': after['broll']})
    r.check('the music kept in place stays', after['music'] == before['music'], after['music'])
    saved = lambda: layout(json.loads(r.saved_project().read_text()))
    r.check('the project file on disk has the same', wait(lambda: near(saved(), after), 10), {'saved': saved(), 'shown': after})
    r.s.run('window.__nuzky.store.getState().select([])')
    settled(r)
    time.sleep(1)
    r.shot('after')

    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('one Ctrl+Z brings back the speed and where everything was',
            wait(lambda: layout(r.s.run(PROJECT)) == before, 5), layout(r.s.run(PROJECT)))

    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Faster second take'})['run_id']
        bridge.call('apply_edits', {'run_id': run, 'request_id': 'speed',
                                    'edits': [{'type': 'updateClip', 'clipId': second, 'speed': 2}]})
        bridge.call('end_run', {'run_id': run, 'action': 'keep'})
    finally:
        bridge.close()
    halved = lambda t: t if t <= cut else cut + round((t - cut) / 2)
    agent = lambda: layout(r.s.run(PROJECT))
    r.check("an agent's 2x on the second take moves the b-roll and the captions over it, and only them",
            wait(lambda: agent()['main'][1][2] == 2, 10)
            and near(agent()['broll'][:2], [halved(t) for t in before['broll'][:2]]) and abs(agent()['broll'][2] - 2) < 1e-3
            and near(agent()['captions'], [[halved(t) for t in c] for c in before['captions']])
            and near(agent()['title'], [halved(t) for t in before['title']]) and agent()['music'] == before['music'],
            {'before': before, 'after': agent()})
    r.key('z', ctrlKey=True)
    r.check("one Ctrl+Z takes back the agent's run with everything it moved",
            wait(lambda: layout(r.s.run(PROJECT)) == before, 5), layout(r.s.run(PROJECT)))
    r.check('no error toast', not r.errors(), r.errors())
