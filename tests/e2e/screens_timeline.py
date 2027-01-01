import time

from e2e.harness import FIXTURES, WINDOW, Bridge, flow, wait
from e2e.screens import SIZES, EDITOR, close_all, resize, set_ai, setup, step

ST = 'window.__nuzky.store.getState()'
TOOLS = 'section[aria-label=Timeline] [data-timeline-toolbar]'
FITS = f"""const bar = document.querySelector('{TOOLS}'); const r = bar.getBoundingClientRect();
return [...bar.querySelectorAll('button, input')].filter((e) => e.offsetParent).every((e) => {{ const b = e.getBoundingClientRect();
  return b.left >= r.left - 0.5 && b.right <= r.right + 0.5; }});"""
WIDTH = f"return Math.round(document.querySelector('{TOOLS}').getBoundingClientRect().width)"
LABELS = f"return [...document.querySelectorAll('{TOOLS} [data-timeline-tools] button span')].filter((s) => s.offsetParent).map((s) => s.textContent)"


def editor(r):
    r.s.run("window.__nuzky.store.setState({view: 'editor', launcherOpen: false})")
    wait(lambda: r.s.run(EDITOR), 5)


def fits(r, name):
    r.check(f'{name}: every tool fits in the toolbar ({r.s.run(WIDTH)} px)', r.s.run(FITS), r.s.run(LABELS))


STOP = f"""const bar = document.querySelector('{TOOLS}'); const pane = bar.closest('section').getBoundingClientRect();
const run = bar.querySelector('[data-spot=run-bar]'); const stop = run?.querySelector('button');
if (!stop) return null;
const c = run.getBoundingClientRect(), s = stop.getBoundingClientRect(), tools = bar.querySelector('[data-timeline-tools]').getBoundingClientRect();
return {{words: run.querySelector('[data-run-label]').textContent, inset: Math.round(pane.right - c.right), stop: Math.round(s.width),
        inside: s.left >= c.left && s.right <= c.right, clear: tools.right <= c.left}};"""


def stop_whole(r, name, words):
    shown = r.s.run(STOP)
    r.check(f'{name}: Stop shows whole inside the pane, 12 px or more from its edge, beside the edit tools, saying "{words}"',
            shown and shown['inside'] and shown['clear'] and shown['stop'] >= 50 and shown['inset'] >= 12 and shown['words'] == words, shown)


def agent_run(r, tag, client, words):
    bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'), client=client)
    try:
        run = bridge.call('begin_run', {'label': 'Tighten the opener'})
        wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
        time.sleep(0.8)
        step(r, f'{tag}-ai-editing-docked-{client}', lambda: time.sleep(0.3))
        stop_whole(r, f'{tag} {client}, docked', words)
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'discard'})
        wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
    finally:
        bridge.close()


LEFT = "document.querySelector('[data-timeline]').scrollLeft = 0"
PARTS = f"""const bar = document.querySelector('{TOOLS}');
return [bar.getBoundingClientRect().width, ...[...bar.children].map((c) => Math.round(c.getBoundingClientRect().width))];"""


def mockups(r, main):
    music = next(c['id'] for t in r.state()['tracks'] if t['kind'] == 'audio' for c in t['clips'])
    title = next(c['id'] for t in r.state()['tracks'] for c in t['clips'] if c.get('text'))
    r.s.run(f"{ST}.edit({{type: 'updateClip', clipId: arguments[0], fadeInUs: 700000}})", music)
    resize(r, *WINDOW)
    for docked in (True, False):
        tag = f'{WINDOW[0]}x{WINDOW[1]}{"-ai-docked" if docked else ""}'
        close_all(r)
        editor(r)
        set_ai(r, docked)
        r.s.run(f"{ST}.setZoom(105); {ST}.select([]); {ST}.seek(6000000)")
        time.sleep(0.5)
        r.s.run(LEFT)
        step(r, f'{tag}-mockup-clip-selected', lambda: (r.s.run(f'{ST}.select([arguments[0]]); document.activeElement?.blur()', main[0]['id']), time.sleep(0.5), r.s.run(LEFT), time.sleep(0.4)))
        r.check(f'{tag}: the toolbar parts', True, r.s.run(PARTS))
        step(r, f'{tag}-mockup-title-selected', lambda: (r.s.run(f'{ST}.select([arguments[0]]); document.activeElement?.blur()', title), time.sleep(0.5), r.s.run(LEFT), time.sleep(0.4)))
        r.s.run(f'{ST}.select([])')
        bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'), client='claude-code')
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            t = next((t, c) for t in r.state()['tracks'] for c in t['clips'] if c['text'])
            bridge.call('apply_edits', {'run_id': run['run_id'], 'request_id': f'{tag}-mockup', 'edits': [
                {'type': 'moveClip', 'clipId': t[1]['id'], 'trackId': t[0]['id'], 'startUs': t[1]['startUs'] + 500_000}]})
            wait(lambda: r.s.run("return !!document.querySelector('[data-agent-mark]')"), 8)
            time.sleep(2.5)
            r.s.run(LEFT)
            time.sleep(0.4)
            r.check(f'{tag}: the toolbar parts while the AI edits', True, r.s.run(PARTS))
            r.s.run("""const b = [...document.querySelectorAll('[data-timeline-tools] button')].find((b) => b.getAttribute('aria-label').startsWith('Split'));
                b.dispatchEvent(new PointerEvent('pointerover', {bubbles: true, pointerType: 'mouse', relatedTarget: null}));""")
            tip = wait(lambda: r.s.run("return document.querySelector('[data-tooltip]')?.textContent ?? null"), 3)
            r.check(f'{tag}: hovering Split while the AI edits says why, with the lock', tip == 'AI is editing. Stop it to edit yourself.'
                    and r.s.run("return !!document.querySelector('[data-tooltip] svg.lucide-lock')"), tip)
            step(r, f'{tag}-mockup-ai-editing', lambda: time.sleep(0.4))
            r.s.run("""const b = [...document.querySelectorAll('[data-timeline-tools] button')].find((b) => b.getAttribute('aria-label').startsWith('Split'));
                b.dispatchEvent(new PointerEvent('pointerout', {bubbles: true, pointerType: 'mouse', relatedTarget: null}));""")
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'discard'})
            wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
        finally:
            bridge.close()
    set_ai(r, False)


@flow('screens-timeline', 'The timeline toolbar, the AI capsule and its Stop, the dashed mark on what the agent changed, '
      'the empty timeline, the ruler corner and Rotate 90° in the clip menu in full screen and at 1024 x 640', before=setup)
def screens_timeline(r):
    wait(lambda: r.s.run(EDITOR), 20)
    r.import_media(FIXTURES / 'music.mp3')
    music_asset = next(a['id'] for a in r.state()['assets'] if a['name'] == 'music.mp3')
    r.s.run(f"{ST}.edit({{type: 'addClip', assetId: arguments[0], trackId: null, startUs: 0}})", music_asset)
    r.s.run(f"{ST}.edit({{type: 'addText', startUs: 1000000, text: 'AIRTIME', style: {{fontSize: 120, color: '#ffffff'}}}})")
    time.sleep(1)
    main = r.track()
    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        set_ai(r, False)
        close_all(r)
        editor(r)
        r.s.run(f'{ST}.select([]); {ST}.seek(1500000)')
        step(r, f'{tag}-nothing-selected', lambda: time.sleep(0.8))
        fits(r, f'{tag} nothing selected')
        step(r, f'{tag}-video-clip', lambda: (editor(r), r.focus_clip(main[0]['id']), time.sleep(0.8)))
        fits(r, f'{tag} video clip')
        set_ai(r, True)
        step(r, f'{tag}-ai-docked', lambda: time.sleep(0.8))
        fits(r, f'{tag} AI docked')
        bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'), client='claude-code')
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            title = next((t, c) for t in r.state()['tracks'] for c in t['clips'] if c['text'])
            bridge.call('apply_edits', {'run_id': run['run_id'], 'request_id': f'{tag}-move', 'edits': [
                {'type': 'moveClip', 'clipId': title[1]['id'], 'trackId': title[0]['id'], 'startUs': title[1]['startUs'] + 500_000}]})
            wait(lambda: r.s.run("return !!document.querySelector('[data-agent-mark]')"), 8)
            time.sleep(2.5)
            step(r, f'{tag}-ai-editing-docked', lambda: time.sleep(0.3))
            fits(r, f'{tag} AI editing, docked')
            stop_whole(r, f'{tag} Claude, docked', 'Claude is editing')
            r.check(f'{tag}: the capsule names the agent and has Stop',
                    r.s.run("const c = document.querySelector('section[aria-label=Timeline] [data-spot=run-bar]'); return c?.textContent") == 'Claude is editingStop')
            r.check(f'{tag}: the top bar has no run capsule while the timeline shows', not r.s.run("return !!document.querySelector('header [data-spot=run-bar]')"))
            set_ai(r, False)
            step(r, f'{tag}-ai-editing', lambda: time.sleep(0.8))
            fits(r, f'{tag} AI editing')
            stop_whole(r, f'{tag} Claude', 'Claude is editing')
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
            wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
            r.check(f'{tag}: the dashed mark goes with the run', wait(lambda: not r.s.run("return !!document.querySelector('[data-agent-mark]')"), 5))
        finally:
            bridge.close()
        set_ai(r, True)
        agent_run(r, tag, 'repro', 'AI agent is editing')
        set_ai(r, False)
        close_all(r)
        r.s.run(f"{ST}.select([]); window.__nuzky.store.setState({{aiRun: 'Plugin: Auto zoom', lockShown: true}})")
        step(r, f'{tag}-plugin-running', lambda: time.sleep(0.8))
        r.s.run("window.__nuzky.store.setState({aiRun: null, lockShown: false})")
        time.sleep(0.5)

    mockups(r, main)

    resize(r, *WINDOW)
    close_all(r)
    r.focus_clip(main[0]['id'])
    time.sleep(0.5)
    r.s.run("""const el = document.querySelector(`[data-clip-id='${arguments[0]}']`); const b = el.getBoundingClientRect();
               el.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, clientX: b.left + 40, clientY: b.top + 20}));""", main[0]['id'])
    step(r, f'{WINDOW[0]}x{WINDOW[1]}-clip-menu', lambda: (wait(lambda: r.s.run("return !!document.querySelector('[role=menu][aria-label=\"Clip actions\"]')"), 5), time.sleep(0.6)))
    r.check('the clip menu has Rotate 90°', r.s.run("return [...document.querySelectorAll('[role=menu] [role=menuitem]')].some((i) => i.textContent === 'Rotate 90°')"))
    r.key('Escape')
    time.sleep(0.3)
    r.s.run(f'{ST}.select([])')
    r.s.run("window.dispatchEvent(new KeyboardEvent('keydown', {key: 'Tab'})); document.querySelector('[data-replace-media]').focus()")
    step(r, f'{WINDOW[0]}x{WINDOW[1]}-replace-disabled-focus', lambda: time.sleep(0.6))
    r.s.run('document.activeElement?.blur()')

    clips = [c['id'] for t in r.state()['tracks'] for c in t['clips']]
    r.s.run(f"{ST}.edit({{type: 'deleteClips', clipIds: arguments[0]}})", clips)
    wait(lambda: not any(t['clips'] for t in r.state()['tracks']), 5)
    for width, height in SIZES:
        resize(r, width, height)
        step(r, f'{width}x{height}-empty', lambda: time.sleep(0.8))
