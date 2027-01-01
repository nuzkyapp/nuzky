"""Tools, from the rail's Tools item: the one-click edits of the whole video, each with what it found or did and one
capsule as wide as its word, their right edges on one line. A button that only opens a place works while the AI edits, the ones that change the video wait
for it, and Stop and Download never wait."""
import time

from e2e.harness import AI_EDITING, FIXTURES, WINDOW, Bridge, flow, link_models, press, wait
from e2e.layout import resize
from e2e.screens import set_ai
from e2e.screens_home_palette import palette

ST = 'window.__nuzky.store.getState()'
PANE = "return !!document.querySelector('[data-library-pane]')"
ORDER = ['cleanup', 'captions', 'zooms', 'beat', 'reframe', 'recap']
# The rows in their order on screen, as a list: the macOS bridge returns an object's keys sorted.
IDS = "return [...document.querySelectorAll('ul[aria-label=Tools] > [data-tool]')].map((li) => li.dataset.tool)"
ROWS = """return Object.fromEntries([...document.querySelectorAll('ul[aria-label=Tools] > [data-tool]')].map((li) => {
  const b = li.querySelector('button');
  return [li.dataset.tool, {state: li.querySelector('[data-tool-state]')?.textContent ?? null, running: !!li.querySelector('[role=progressbar]'),
    action: b?.textContent.trim() ?? null, name: b?.getAttribute('aria-label') ?? null, title: b?.getAttribute('title') ?? null,
    disabled: b?.getAttribute('aria-disabled') === 'true'}];
}));"""
FOCUSED = """const a = document.activeElement;
return {tab: window.__nuzky.store.getState().panelTab, tool: a?.closest('[data-tool]')?.dataset.tool ?? null, text: a?.textContent.trim() ?? '',
        attrs: a ? [...a.attributes].map((x) => x.name) : []};"""


def rows(r):
    return r.s.run(ROWS)


def row(r, tool):
    return rows(r).get(tool) or {}


def press_tool(r, tool):
    r.s.run(f"document.querySelector('[data-tool={tool}] button').click()")


def open_tools(r):
    """The rail's Tools item, as a click."""
    r.s.run(f"{ST}.select([]); document.querySelector('[data-tab=tools]').click()")
    return wait(lambda: r.s.run(IDS) == ORDER, 10)


def lands(r, tab, attr):
    return wait(lambda: (f := r.s.run(FOCUSED))['tab'] == tab and attr in f['attrs'], 10) or r.s.run(FOCUSED)


@flow('tools', 'Tools opens from the rail and lists Clean up speech, Captions, Suggest zooms, Cut to beat, Reframe for vertical and '
      'Recap with what each found, its progress with Stop, the model it needs, or why it waits; each button runs its tool or '
      'opens the place with the keyboard on it, under the AI lock only the ones that open a place work', before=link_models)
def tools(r):
    r.s.run("window.__nuzky.speech.setState({model: 'small', language: 'en'})")
    r.check('the rail opens Tools with its six tools in order', open_tools(r), r.s.run(IDS))
    empty = rows(r)
    r.check('in an empty project each tool says why it waits',
            empty['cleanup']['state'] == 'Needs a video with sound'
            and empty['cleanup']['title'] == 'Add a video with sound or a voice-over to the timeline first.' and empty['cleanup']['disabled']
            and empty['beat']['state'] == 'Add a song to a music track' and empty['beat']['disabled']
            and empty['reframe']['disabled'] and empty['reframe']['title'] in ('Add a video to the timeline first.', None)
            and wait(lambda: row(r, 'recap')['state'] == 'Nothing cut yet' and row(r, 'recap')['disabled'], 10), rows(r))

    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    open_tools(r)
    r.check('a new video asks to transcribe', wait(lambda: (row(r, 'cleanup')['state'] or '').startswith('Not transcribed')
                                                     and row(r, 'cleanup')['action'] == 'Transcribe', 10), rows(r))
    zooms = row(r, 'zooms')
    r.check('Suggest zooms waits for a transcript and points to Clean up speech',
            zooms['state'] == 'Needs a transcript' and zooms['disabled'] and zooms['title'] == 'Transcribe in Clean up speech first.', zooms)
    r.check('Captions offers Generate', row(r, 'captions')['action'] == 'Generate' and not row(r, 'captions')['disabled'], rows(r))
    rights = r.s.run("return [...document.querySelectorAll('ul[aria-label=Tools] button')].map((b) => b.getBoundingClientRect().right)")
    r.check('the actions end on one edge', len(set(round(x) for x in rights)) == 1, rights)
    names = r.s.run("return [...document.querySelectorAll('ul[aria-label=Tools] button')].map((b) => b.getAttribute('aria-label'))")
    r.check('every action names its object', all(names) and 'Transcribe the timeline' in names and 'Generate captions' in names, names)

    # From the rail item the keyboard goes on into the tools, one action after the other.
    r.s.run("document.querySelector('[data-tab=tools]').focus()")
    press('Tab')
    first = r.s.run(FOCUSED)
    press('Tab')
    second = wait(lambda: (f := r.s.run(FOCUSED))['tool'] != first['tool'] and f, 3) or r.s.run(FOCUSED)
    r.check('Tab from the rail item reaches Clean up speech, then Captions', (first['tool'], second['tool']) == ('cleanup', 'captions'), [first, second])
    r.shot('tools-new')

    # Stop never waits for the AI, and the keyboard goes back to the button that started the work.
    press_tool(r, 'cleanup')
    r.check('Transcribe shows its progress with Stop', wait(lambda: row(r, 'cleanup')['running'] and row(r, 'cleanup')['action'] == 'Stop', 20), rows(r))
    bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'))
    try:
        run = bridge.call('begin_run', {'label': 'Tools under the lock'})
        wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
        locked = rows(r)
        r.check('under the AI lock Stop works and Generate waits with the reason',
                not locked['cleanup']['disabled'] and locked['captions']['disabled'] and locked['captions']['title'] in (AI_EDITING, 'Wait for speech recognition to finish.'),
                locked)
        r.shot('tools-locked')
        r.s.run("document.querySelector('[data-tool=cleanup] button').focus(); document.querySelector('[data-tool=cleanup] button').click()")
        stopped = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'transcript' and j['status'] != 'running'), None), 30)
        r.check('Stop stops recognition', stopped and stopped['status'] == 'cancelled', stopped)
        back = wait(lambda: (f := r.s.run(FOCUSED))['tool'] == 'cleanup' and f['text'] == 'Transcribe', 5) or r.s.run(FOCUSED)
        r.check('after Stop the keyboard is on Transcribe', back is True, back)
        r.check('Transcribe waits for the AI', row(r, 'cleanup')['disabled'] and row(r, 'cleanup')['title'] == AI_EDITING, row(r, 'cleanup'))
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
        wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
    finally:
        bridge.close()

    press_tool(r, 'captions')
    job = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'captions' and j['status'] != 'running'), None), 600, 1)
    r.check('Generate makes captions of the whole video', job and job['status'] == 'done', job)
    open_tools(r)
    captions = sum(len(t['clips']) for t in r.state()['tracks'] if t['kind'] == 'text')
    r.check('Captions counts the caption lines',
            wait(lambda: row(r, 'captions')['state'] == f'Done · {captions} line{"" if captions == 1 else "s"}', 10), row(r, 'captions'))
    bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'))
    try:
        run = bridge.call('begin_run', {'label': 'Tools under the lock'})
        wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
        locked = rows(r)
        r.check('under the AI lock Suggest waits with the reason and Open does not',
                locked['zooms']['disabled'] and locked['zooms']['title'] == AI_EDITING and not locked['captions']['disabled'], locked)
        press_tool(r, 'captions')
        r.check('Open opens Captions while the AI edits', wait(lambda: r.s.run(FOCUSED)['tab'] == 'captions', 5), r.s.run(FOCUSED))
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
        wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
    finally:
        bridge.close()

    open_tools(r)
    cleanup = wait(lambda: (s := row(r, 'cleanup')['state']) not in (None, 'Checking…') and not s.startswith('Not') and s, 10)
    r.check('Clean up speech says what it would cut', cleanup and (cleanup.endswith(' found') or cleanup == 'Nothing left to cut'), cleanup)
    if cleanup and cleanup.endswith(' found'):
        press_tool(r, 'cleanup')
        landed = lands(r, 'transcript', 'data-remove-retakes')
        r.check('Review opens Transcript on Remove retakes and pauses', landed is True, landed)

    open_tools(r)
    press_tool(r, 'zooms')
    landed = wait(lambda: r.s.run("return document.activeElement?.hasAttribute('data-zoom-apply')") or r.s.run(f'return {ST}.toasts.some((t) => t.text.startsWith("No sentence"))'), 60)
    r.check('Suggest finds sentences and lands on Apply in Transcript', landed, r.s.run(FOCUSED))
    if r.s.run("return !!document.querySelector('[data-zoom-apply]')"):
        open_tools(r)
        kept = wait(lambda: (z := row(r, 'zooms')) and (z['state'] or '').endswith(' marked') and z['action'] == 'Review', 5)
        r.check('Tools keeps the marked sentences with Review', kept, row(r, 'zooms'))
        press_tool(r, 'zooms')
        landed = lands(r, 'transcript', 'data-zoom-apply')
        r.check('Review opens Transcript on Apply', landed is True, landed)
        # From the palette it opens the library too while the library is folded beside the docked AI.
        set_ai(r, True)
        r.s.run("window.__nuzky.store.setState({libraryOpen: false}); document.activeElement?.blur()")
        folded = wait(lambda: not r.s.run(PANE), 5)
        palette(r, 'Suggest zooms')
        r.key('Enter')
        landed = lands(r, 'transcript', 'data-zoom-apply')
        r.check('Suggest zooms in the palette opens the folded library on Apply in Transcript',
                folded and landed is True and r.s.run(PANE), [folded, landed, r.s.run(PANE)])
        set_ai(r, False)
    r.s.call(f"{ST}.edit({{type: 'zoomRanges', ranges: [{{startUs: 1000000, endUs: 2500000, scale: 1.2}}]}})")
    open_tools(r)
    r.check('once zoomed, Suggest zooms counts the zoomed clips with no button',
            wait(lambda: row(r, 'zooms')['state'] == '1 zoomed clip' and row(r, 'zooms')['action'] is None, 10), row(r, 'zooms'))

    reframe = row(r, 'reframe')
    r.check('Reframe for vertical names the face model it needs, or why it cannot run',
            reframe['state'] == 'Needs the face model' and reframe['action'] == 'Download' and not reframe['disabled']
            or reframe['disabled'], reframe)

    r.s.call(f"window.__nuzky.api.soundAdd('nuzky:dancing', 0, false, {ST}.snap.sessionEpoch).then((s) => {ST}.setSnap(s))")
    song = wait(lambda: next((c['id'] for t in r.state()['tracks'] if t['kind'] == 'audio' for c in t['clips']), None), 20)
    open_tools(r)
    r.check('Cut to beat offers Run once a song is on a music track', wait(lambda: row(r, 'beat')['action'] == 'Run' and not row(r, 'beat')['disabled'], 10), row(r, 'beat'))
    r.s.run("document.querySelector('[data-tool=beat] button').focus()")
    press('Return')
    r.check('Run selects the song', wait(lambda: r.s.run(f'return {ST}.selection') == [song], 5), r.s.run(f'return {ST}.selection'))
    rhythm = wait(lambda: r.s.run('return document.activeElement?.dataset.rhythm ?? null'), 60)
    r.check('Run shows the Beats section with the keyboard on a rhythm', rhythm, r.s.run(FOCUSED))

    if resize(r, 1024, 640):
        open_tools(r)
        time.sleep(0.5)
        r.shot('tools-small')
        fits = r.s.run("""const list = document.querySelector('ul[aria-label=Tools]');
            return [...list.querySelectorAll('button')].every((b) => b.getBoundingClientRect().right <= list.getBoundingClientRect().right + 0.5 && b.scrollWidth <= b.clientWidth)""")
        r.check('in the smallest window, 1024 x 640, every action shows whole', fits)
        resize(r, *WINDOW)
    r.check('no error toast', not r.errors(), r.errors())
