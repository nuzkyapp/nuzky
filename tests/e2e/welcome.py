"""Setup at the first launch: a cut starts it, each question keeps its answer over a restart in the middle, CapCut's keys
and drafts come over, nothing is shared without a click, and afterwards neither setup nor its questions come back by
themselves. Run again from Settings it shows the present answers, and going through it changes nothing."""
import json, re, subprocess, time

from e2e.capcut_open import DRAFTS, draft, media
from e2e.diagnostics import app_pid
from e2e.harness import MACOS, WINDOWS, flow, press, wait
from e2e.home import projects_dir
from e2e.setup import relaunch
from pathlib import Path

SETUP = '[data-welcome]'
PANEL = SETUP + ' [data-panel]:not([inert])'
STATE = """const w = window.__nuzky.welcome.getState(), box = document.querySelector('[data-welcome]');
return {open: w.open, step: w.step, shown: box?.dataset.welcome ?? null, title: box?.querySelector('#welcome-question')?.innerText ?? null,
  clips: [...document.querySelectorAll('[data-welcome] [data-clip]')].map((c) => c.innerText.trim()), view: window.__nuzky.store.getState().view,
  search: window.__nuzky.store.getState().launcherOpen};"""
KEYS = 'const {preset, changed} = window.__nuzky.keys.getState(); return {preset, changed};'
QUESTIONS = "return [...document.querySelectorAll('dialog[data-keys-question], dialog[data-improve]')].filter((d) => d.open).length"
CLICK = """const b = [...document.querySelectorAll(arguments[1] + ' button')].find((b) => b.textContent.trim().startsWith(arguments[0]));
if (!b || b.getAttribute('aria-disabled') === 'true') return false; b.click(); return true;"""
PRESS_KEY = """const k = document.querySelector(`[data-welcome] button[data-key="${arguments[0]}"]`); k?.focus(); k?.click(); return !!k;"""


def before(r):
    # Only here nothing answered yet what Nuzky may send.
    (r.work / 'data/nuzky/telemetry/settings.json').unlink()
    files = r.work / 'media'
    media(files)
    home = Path(r.env['HOME']) if MACOS else r.work / 'home'
    r.env['HOME'] = str(home)
    draft(home / DRAFTS / '0928', 'Talking reel', files, time.time() - 3600)
    draft(home / DRAFTS / '0915', 'Older reel', files, time.time() - 86400)


def at(r, step, timeout=10):
    """Setup is on `step`, with its question in place and no movement left."""
    return wait(lambda: (s := r.s.run(STATE))['step'] == step and s['shown'] == step and r.s.run(
        "return !document.querySelector('[data-welcome]').getAnimations({subtree: true}).some((a) => a.playState === 'running' && a.effect.getComputedTiming().endTime !== Infinity)"), timeout)


def open_to_network(r):
    """The ports the app listens on for other computers, not only for this one."""
    pid = str(app_pid(r))
    command = ['netstat', '-ano', '-p', 'TCP'] if WINDOWS else ['lsof', '-nP', '-a', '-p', pid, '-iTCP', '-sTCP:LISTEN'] if MACOS else ['ss', '-ltnpH']
    lines = subprocess.run(command, capture_output=True, text=True).stdout.splitlines()
    mine = [l for l in lines if (l.split()[-1:] == [pid] and 'LISTENING' in l if WINDOWS else MACOS or f'pid={pid},' in l)]
    return [l for l in mine if re.search(r'(\*|0\.0\.0\.0|\[::\]):[1-9]\d*\s', l)]


def sharing(r):
    path = r.work / 'data/nuzky/telemetry/settings.json'
    return json.loads(path.read_text()) if path.exists() else None


@flow('welcome', 'Setup opens once: the first cut, keys and drafts from CapCut, a restart in the middle, nothing shared without '
      'a click, and running it again from Settings changes nothing', before=before, home=True, welcome=True)
def welcome(r):
    r.check('the first launch opens setup over the home screen', at(r, 'take') and r.s.run(STATE)['view'] == 'home', r.s.run(STATE))
    r.check('with nobody signed in nothing listens on the network, so Windows asks nothing about it', open_to_network(r) == [], open_to_network(r))
    r.shot('1-one-take')
    press('s')
    r.check('S makes the first cut', at(r, 'editor'), r.s.run(STATE))
    r.check('a new profile has its own keys chosen', r.s.run(f"return document.querySelector('{PANEL} [role=radio][aria-checked=true]').dataset.editor") == 'nuzky')
    r.check('the drafts CapCut has are offered, and not brought over by themselves',
            wait(lambda: 'Bring over 2 CapCut drafts' in r.s.run(f"return document.querySelector('{PANEL}').innerText"), 10)
            and r.s.run(f"return document.querySelector('{PANEL} [role=switch]').getAttribute('aria-checked')") == 'false')
    r.s.run(f"document.querySelector('{PANEL} [data-editor=capcut]').click(); document.querySelector('{PANEL} [role=switch]').click()")
    r.shot('2-editor')
    r.s.run(CLICK, 'Continue', PANEL)
    r.check("CapCut's keys are in place", at(r, 'keys') and r.s.run(KEYS) == {'preset': 'capcut', 'changed': {}}, r.s.run(KEYS))
    r.s.run(PRESS_KEY, 'B')
    r.key('k', ctrlKey=True, code='KeyK')
    r.check('a key another action has asks first', wait(lambda: 'is the key of Projects. Use it for Split instead?' in r.s.run(f"return document.querySelector('{PANEL} [data-shortcut]').innerText"), 3))
    r.shot('3-key-taken')
    r.key('Escape')
    r.check('Esc keeps the key and does not leave setup', r.s.run(STATE)['open'] and r.s.run(KEYS)['changed'] == {}, r.s.run(STATE))
    r.s.run(PRESS_KEY, 'M')
    r.key('n', code='KeyN')
    r.check('another key is taken at once', r.s.run(KEYS)['changed'] == {'mute': ['N']}, r.s.run(KEYS))
    r.check('both drafts become projects', wait(lambda: len(list(projects_dir(r).glob('*.nuzky'))) == 3, 30), [p.name for p in projects_dir(r).glob('*.nuzky')])

    relaunch(r)
    r.check('a restart in the middle goes on at the same question with its answers',
            at(r, 'keys') and r.s.run(STATE)['clips'] == ['CapCut keys'] and r.s.run(KEYS) == {'preset': 'capcut', 'changed': {'mute': ['N']}}, [r.s.run(STATE), r.s.run(KEYS)])
    r.s.run(CLICK, 'Continue', PANEL)
    r.check('without an agent Just me is chosen', at(r, 'ai') and wait(lambda: r.s.run(
        f"return document.querySelector('{PANEL} [role=radio][aria-checked=true]')?.closest('[data-ai]').dataset.ai") == 'me', 15))
    r.s.run(CLICK, 'Continue', PANEL)
    r.check('the account waits for a choice', at(r, 'account'))
    r.s.run(CLICK, 'Not now', PANEL)
    r.check('both switches are off and nothing can be shared', at(r, 'improve') and not r.s.run(CLICK, 'Share', PANEL)
            and r.s.run(f"return [...document.querySelectorAll('{PANEL} [role=switch]')].map((s) => s.getAttribute('aria-checked'))") == ['false', 'false'])
    r.s.run(CLICK, "Don't share", PANEL)
    r.check('the answers stand on the clips', at(r, 'done') and r.s.run(STATE)['clips'] == [
        'CapCut keys', 'Split on ' + ('⌘B' if MACOS else 'Ctrl+B'), 'Just me', 'No account', 'Shares nothing', 'Your first video'], r.s.run(STATE)['clips'])
    r.check("Don't share is kept", wait(lambda: (s := sharing(r)) and s['asked'] and not s.get('problems') and not s.get('conversations'), 5), sharing(r))
    r.shot('4-nice-cut')
    r.s.run(CLICK, 'Look around first', SETUP)
    r.check('with projects of its own the profile is on the home screen', wait(lambda: not r.s.run(STATE)['open'], 5) and r.s.run(STATE)['view'] == 'home', r.s.run(STATE))
    r.check('and no key pressed in setup reached it', not r.s.run(STATE)['search'])

    relaunch(r)
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    time.sleep(1.5)
    r.check('neither setup nor its questions come back', not r.s.run(STATE)['open'] and r.s.run(QUESTIONS) == 0, r.s.run(STATE))
    r.s.run("window.__nuzky.openSettings('general')")
    wait(lambda: r.s.run("return !!document.querySelector('[data-setting=welcome] button')"), 5)
    r.s.run("document.querySelector('[data-setting=welcome] button').click()")
    r.check('Settings runs it again', at(r, 'take'), r.s.run(STATE))
    kept = r.s.run(KEYS), sharing(r)
    press('s')
    for step, go in (('editor', 'Continue'), ('keys', 'Continue'), ('ai', 'Continue'), ('account', 'Not now')):
        at(r, step)
        r.s.run(CLICK, go, PANEL)
    r.check('and going through it changes nothing', at(r, 'improve') and (r.s.run(KEYS), sharing(r)) == kept, [r.s.run(KEYS), sharing(r), kept])
    r.key('Escape')
    r.check('Esc goes back to where it was run', wait(lambda: not r.s.run(STATE)['open'], 5) and r.s.run(STATE)['view'] == 'editor', r.s.run(STATE))
    r.check('nothing went wrong', r.errors() == [], r.errors())
