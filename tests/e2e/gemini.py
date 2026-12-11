"""Gemini in the AI panel: Google's Antigravity CLI (agy), installed by the user, runs each message in print mode as Nuzky's
custom agent, with Nuzky's tools and Google's web search as its only tools. It edits live with Undo, keeps its conversation,
stops within seconds, takes no pictures, and when it isn't signed in to Google, says so instead of waiting for a sign-in."""
import json, subprocess, sys, time
from pathlib import Path

from e2e.ai_panel import MESSAGES, MODEL, MODELS, MENU as MODEL_MENU, SEARCHES, STEP_ROWS, UNFOLD, agent, alive, click, flag, idle, open_models, panel, runs, send
from e2e.harness import CLI, FIXTURES, WINDOWS, flow, press, wait, webdriver, windows_stand_in

HERE = Path(__file__).parent
MENU = """return [...document.querySelectorAll('[role=menu] [role^=menuitem]')].map((i) => ({text: i.textContent,
  checked: i.getAttribute('aria-checked'), disabled: i.getAttribute('aria-disabled')}));"""
BUTTON = "return document.querySelector('aside[aria-label=AI]').querySelector(`button[aria-label=\"${arguments[0]}\"]`)?.getAttribute('aria-disabled')"


def before(r):
    """A project with the talk; no Claude Code, Codex or OpenCode, and agy not installed at first."""
    project = r.work / 'data/nuzky/projects/panel.nuzky'
    subprocess.run([str(CLI), 'new', str(project), str(FIXTURES / 'talk.mp4')], env=r.env, check=True, capture_output=True)
    (r.work / 'bin').mkdir()
    r.env.update(NUZKY_AGENT_CLAUDE=str(r.work / 'no-claude'), NUZKY_AGENT_CODEX=str(r.work / 'no-codex'),
                 NUZKY_AGENT_OPENCODE=str(r.work / 'no-opencode'), NUZKY_AGENT_AGY=str(r.work / 'bin/agy'),
                 NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


def menu(r):
    r.s.run("document.querySelector('aside[aria-label=AI] button[title=\"Choose the agent\"]').click()")
    return wait(lambda: r.s.run(MENU) or None, 5) or []


@flow('gemini', "Gemini in the AI panel through the user's own Antigravity CLI: installing it, edits live with Undo, its own models, "
      'a resumed conversation, Stop, no pictures, and a sign-in or usage limit it cannot get past here', before=before)
def gemini(r):
    r.s.run('document.body.focus()')
    r.key('j', ctrlKey=True)
    wait(lambda: panel(r), 5)
    text = wait(lambda: (t := panel(r)['text']) and 'Use your ChatGPT plan' in t and t, 10)
    r.check('without an agent installed, the ChatGPT view offers to install Gemini with the others',
            text and 'Or use Claude Code, Codex, OpenCode or Gemini' in text and 'Gemini' in text.split('Or use')[1], text)
    items = menu(r)
    row = next((i for i in items if i['text'].startswith('Gemini')), None)
    r.check('the agent menu lists Gemini after OpenCode, not installed and not to choose',
            row and row['text'] == 'GeminiNot installed' and row['disabled'] == 'true'
            and [i['text'] for i in items].index(row['text']) == 3, items)
    press('Escape')

    # Installed in a terminal: Check again finds it.
    agy = r.work / 'bin/agy'
    if WINDOWS:
        agy = windows_stand_in(agy, 'fake_agy')
    else:
        # Nuzky starts agy without a PATH, where python3 is the system's, which on macOS is too old for the stand-in.
        agy.write_text(f'#!/bin/sh\nFAKE_AGENT_AS=fake_agy exec "{sys.executable}" "{HERE / "fake_agent"}" "$@"\n')
        agy.chmod(0o755)
    click(r, 'Check again')
    row = wait(lambda: next((i for i in menu(r) if i['text'].startswith('Gemini') and i['disabled'] != 'true'), None), 10)
    r.check('the agent menu now offers Gemini with the version agy reports', row and row['text'] == 'Gemini1.5.21', row)
    click(r, 'Gemini', '[role=menu]')
    r.check('the panel uses Gemini, with a field to write to it',
            wait(lambda: r.s.run("return window.__nuzky.agent.getState().agent") == 'antigravity'
                 and r.s.run("return !!document.querySelector('aside[aria-label=AI] textarea[aria-label=\"Message to Gemini\"]')"), 5),
            panel(r)['text'])
    r.check('Gemini takes no pictures: attaching and the frame are off, with the reason',
            r.s.run(BUTTON, "Gemini can't see pictures here") == 'true' and r.s.run(BUTTON, "Gemini can't see the frame here") == 'true',
            r.s.run("return [...document.querySelectorAll('aside[aria-label=AI] button')].map((b) => b.getAttribute('aria-label'))"))
    r.check("Gemini starts on its own model, Antigravity CLI's setting", wait(lambda: r.s.run(MODEL) == 'Default', 10), r.s.run(MODEL))
    time.sleep(0.3)
    r.shot('gemini-ready')

    before_cut = r.track()
    send(r, 'Cut the pause at the start and add captions')
    r.check('the editor locks while Gemini edits', wait(lambda: r.state()['aiRun'], 15))
    r.check('its steps show live with plain titles', wait(lambda: 'Read the project' in panel(r)['text'], 10), panel(r)['text'])
    wait(lambda: agent(r)['status'] == 'idle' and 'run' in agent(r)['kinds'], 30)
    text = panel(r)['text']
    r.check('a card lists the cut and the captions, and a call agy refused did not stop the turn',
            'Cut out 1 passage, 2.0 s in total' in text and 'Added 2 captions' in text and 'Hotovo.' in text, text)
    r.check('each message streams in whole', r.s.run(MESSAGES)[:2] == ['Vystřihnu pauzu na začátku a přidám titulky.\n', 'Začínám.\n'],
            r.s.run(MESSAGES))
    saved = json.loads(r.saved_project().read_text())
    main = next(t['clips'] for t in saved['tracks'] if t['id'] == 'main')
    captions = [c for t in saved['tracks'] if t['name'] == 'Captions' for c in t['clips']]
    r.check('the cut and both captions are in the saved project',
            main[-1]['startUs'] + main[-1]['durationUs'] == before_cut[-1]['startUs'] + before_cut[-1]['durationUs'] - 2_000_000
            and [c['content']['text'] for c in captions] == ['Dneska vám', 'ukážu jak'], saved['tracks'])
    first = runs(r)[0]
    workspace = Path(first['cwd'])
    r.check("agy ran as Nuzky's agent with Nuzky's tools only, without a PATH, in a folder of the panel's own, not resuming",
            not first['missing'] and workspace.parent.name == 'antigravity' and not first['cwd'].startswith(r.env['HOME'])
            and not first['resume'], first)
    r.check("the turn's folder with the agent is gone once agy ended", not workspace.exists(), str(workspace))
    r.shot('gemini-run-done')
    click(r, 'Undo')
    r.check('Undo on the card takes back the whole run', wait(lambda: r.track() == before_cut
            and not any(t['name'] == 'Captions' for t in r.state()['tracks']), 10), r.state()['tracks'])

    open_models(r)
    r.check("the menu lists the models agy names for the account", wait(lambda: r.s.run(MODELS) == ['DefaultAntigravity CLI setting',
            'Gemini Test Pro (High)', 'Gemini Test Flash (Low)'], 15), r.s.run(MODELS))
    click(r, 'Gemini Test Flash (Low)', MODEL_MENU)
    r.key('Escape')
    send(r, 'What options do I have?')
    r.check('the next message resumes the same conversation with the chosen model',
            wait(lambda: len(runs(r)) == 2, 10) and runs(r)[1]['resume'] and runs(r)[1]['session'] == first['session']
            and flag(runs(r)[1]['argv'], '--model') == 'gemini-test-flash', runs(r)[-1])
    buttons = "return [...document.querySelectorAll('aside[aria-label=AI] [role=group] button')].map((b) => b.textContent)"
    r.check('its choices show as buttons', wait(lambda: r.s.run(buttons) ==
            ['The first takeShorter, a slip in the middle', 'The last takeClean, 2 s longer'] and agent(r)['status'] == 'idle', 15),
            r.s.run(buttons))

    send(r, 'search the web')
    idle(r)
    r.s.run(UNFOLD)
    rows = wait(lambda: (lambda rows: rows[-2:] if rows[-2:] == [f'Searching the web {q}' for q in SEARCHES] else None)(r.s.run(STEP_ROWS) or []), 5)
    r.check("Gemini's own web search shows as a step of its own with each query", rows and 'error' not in agent(r)['kinds'],
            r.s.run(STEP_ROWS))

    send(r, 'slow edit please')
    r.check('a slow edit locks the editor', wait(lambda: r.state()['aiRun'] and 'Pracuju' in panel(r)['text'], 15))
    pid = runs(r)[-1]['pid']
    started = time.monotonic()
    click(r, 'Stop')
    r.check('Stop ends agy within seconds and unlocks the editor', wait(lambda: not alive(pid), 5, 0.05)
            and wait(lambda: not r.state()['aiRun'], 3), {'seconds': round(time.monotonic() - started, 2)})
    idle(r)
    send(r, 'hello after Stop')
    r.check('a stopped turn keeps the same conversation', wait(lambda: 'Rozumím: hello after stop' in panel(r)['text'], 10)
            and runs(r)[-1]['resume'] and runs(r)[-1]['session'] == first['session'], runs(r)[-1])
    idle(r)

    send(r, 'limit')
    r.check('a used-up plan says so, with the way to another agent',
            wait(lambda: 'Gemini usage limit reached.' in panel(r)['text'], 10), panel(r)['text'])
    idle(r)

    # Signed out, agy would wait for a Google sign-in nobody can finish here.
    started = time.monotonic()
    send(r, 'signin')
    shown = wait(lambda: "Gemini isn't signed in." in panel(r)['text'], 10)
    seconds = round(time.monotonic() - started, 2)
    pid = runs(r)[-1]['pid']
    r.check('signed out, the panel says within seconds to sign in with agy in a terminal, and agy is gone',
            shown and 'Open a terminal, run agy and sign in with Google.' in panel(r)['text'] and wait(lambda: not alive(pid), 3),
            {'seconds': seconds, 'text': panel(r)['text']})
    idle(r)
    time.sleep(0.3)
    r.shot('gemini-signed-out')
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    wait(lambda: r.s.run('return window.innerWidth') == 1024, 5)
    time.sleep(0.5)
    r.shot('gemini-1024')
    r.check('no error toast', not r.errors(), r.errors())
