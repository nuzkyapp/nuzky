"""Cut like a video: the AI panel's starter opens the dialog, a finished video is measured on this computer as a job,
the summary lists what it teaches with a checkbox each and what it could not measure, Use for this project sets the
rules left on as the project's template with Undo and the AI panel's chip, Add to my style shows EDIT.md first and
writes it as a version, Your style says where a rule came from, and a file without a picture says so."""
import json, subprocess, time

from pathlib import Path

from e2e.harness import FIXTURES, MODELS, flow, link_models, wait
from e2e.home import CLICK_TEXT, resize

FAKE = Path(__file__).resolve().parent / 'fake_agent'
DIALOG = '[role=dialog][aria-labelledby=template-title]'
LEARN = '[role=dialog][aria-labelledby=learn-title]'
PAGE = 'main[aria-label="Your style"]'
AI = 'aside[aria-label=AI]'
STATE = """const t = window.__nuzky.template.getState(); const j = t.jobId && window.__nuzky.store.getState().jobs[t.jobId];
return {view: t.view, leaveOut: t.leaveOut.project, error: t.error, preview: t.preview, open: t.open, job: j && {status: j.status, phase: j.phase}};"""
PROJECT = "return window.__nuzky.store.getState().snap.project.template ?? null"
TEXT = "return document.querySelector(arguments[0])?.innerText ?? ''"
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => ({text: t.text, action: t.action?.label ?? null}))"
TOAST_ACTION = """const t = window.__nuzky.store.getState().toasts.find((t) => t.text.startsWith(arguments[0]));
if (!t?.action) return false; t.action.run(); return true;"""
CHECKBOX = f"""const box = [...document.querySelectorAll('{DIALOG} input[type=checkbox]')].find((c) => c.getAttribute('aria-label') === arguments[0]);
if (!box) return false; box.focus(); box.click(); return true;"""


def ffmpeg(*args):
    subprocess.run(['ffmpeg', '-v', 'error', '-y', *args], check=True)


def template_video(out):
    """A 14 s reel someone else cut: jump cuts in a close shot of a face, every other one punched in to 1.25x, a
    cutaway to a test pattern, and speech under it all."""
    head, pattern, speech = FIXTURES / 'close-head.mp4', FIXTURES / 'portrait.mp4', FIXTURES / 'speech.wav'
    pieces = [('h', 0.0, 1.5, 1.0), ('h', 2.5, 4.0, 1.25), ('p', 0.0, 1.2, 1.0), ('h', 4.0, 5.5, 1.0), ('h', 0.5, 2.0, 1.25),
              ('h', 3.0, 4.5, 1.0), ('p', 2.0, 3.2, 1.0), ('h', 1.0, 2.5, 1.25), ('h', 4.5, 6.0, 1.0), ('h', 2.0, 3.4, 1.25)]
    chains, names = [], []
    for k, (src, start, end, zoom) in enumerate(pieces):
        crop = f',crop=iw/{zoom}:ih/{zoom},scale=1080:1920' if zoom != 1.0 else ''
        chains.append(f"[{0 if src == 'h' else 1}:v]trim={start}:{end},setpts=PTS-STARTPTS,fps=30{crop},setsar=1[v{k}]")
        names.append(f'[v{k}]')
    graph = ';'.join(chains) + f";{''.join(names)}concat=n={len(pieces)}:v=1:a=0[v]"
    ffmpeg('-i', str(head), '-i', str(pattern), '-i', str(speech), '-filter_complex', graph, '-map', '[v]', '-map', '2:a',
           '-shortest', '-c:v', 'libx264', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-ar', '48000', str(out))


def setup(r):
    missing = [str(p) for p in (FIXTURES / 'close-head.mp4', FIXTURES / 'portrait.mp4', FIXTURES / 'talk.mp4', MODELS / 'ggml-small.bin') if not p.exists()]
    if missing:
        raise RuntimeError(f'run scripts/fixtures.sh first, missing: {missing}')
    link_models(r)
    r.template = r.work / 'template.mp4'
    template_video(r.template)
    r.env.update(NUZKY_AGENT_CLAUDE=str(FAKE), NUZKY_AGENT_CODEX=str(r.work / 'no-codex'), NUZKY_FAKE_AGENT_LOG=str(r.work / 'fake'))


def shot(r, name):
    """A screenshot once the dialog has faded in or changed."""
    time.sleep(0.5)
    r.shot(name)


def edit_md(r):
    path = r.work / 'data/nuzky/EDIT.md'
    return path.read_text() if path.exists() else None


@flow('template', 'Cut like a video: measured on this computer as a job, a summary with a checkbox for each thing it '
                  'teaches, used for this project with Undo and the AI panel\'s chip, added to the style after a preview '
                  'as a version, and a file without a picture refused', before=setup, reuse_transcripts=True)
def template(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.s.run("window.__nuzky.dock.setState({open: true})")
    starter = f"return [...document.querySelectorAll('{AI} button')].some((b) => b.textContent.trim() === 'Cut like a video you like…')"
    if not r.check('the AI panel offers Cut like a video you like among its starters', wait(lambda: r.s.run(starter), 15)):
        return
    shot(r, 'ai-starter')
    r.s.run(CLICK_TEXT, 'Cut like a video you like', AI)
    r.check('the starter opens Cut like a video', wait(lambda: r.s.run(f"return !!document.querySelector('{DIALOG}')"), 5))
    text = r.s.run(TEXT, DIALOG)
    r.check('which first offers a file or a YouTube link and says nothing of the video is used',
            'Choose a video…' in text and 'Nothing of the video itself goes into yours' in text
            and r.s.run(f"return !!document.querySelector('{DIALOG} input[aria-label=\"Link to a YouTube video\"]')"), text)
    shot(r, 'choose')

    r.s.run("window.__nuzky.measureTemplate({path: arguments[0]}, 'project')", str(r.template))
    running = wait(lambda: (s := r.s.run(STATE))['job'] and s['job']['status'] == 'running' and s, 10)
    if running:
        r.check('measuring is a job with its phase in the dialog', 'Keeps running if you close this.' in r.s.run(TEXT, DIALOG), r.s.run(TEXT, DIALOG))
        shot(r, 'measuring')
    measured = wait(lambda: (s := r.s.run(STATE))['view'] and s, 300, 0.5)
    if not r.check('the video is measured', measured, r.s.run(STATE)):
        return
    rules = {x['title']: x['summary'] for x in measured['view']['rules']}
    r.check('it sees the jump cuts and punch-ins of the reel',
            'Cuts' in rules and 'Punches in to 1.2' in rules.get('Zoom', '') and rules.get('Format and length', '').startswith('9:16'), rules)
    r.check('and the cutaways to another picture', rules.get('Cutaways', '').startswith('Cuts away'), rules)
    rows = r.s.run(f"return [...document.querySelectorAll('{DIALOG} ul[aria-label=\"What it teaches\"] input[type=checkbox]')].map((c) => [c.getAttribute('aria-label'), c.checked])")
    r.check('each thing it teaches is a row with a checkbox, all on', rows and all(on for _, on in rows) and {t for t, _ in rows} == set(rules), rows)
    r.check('and what it could not measure is listed with why', 'Overlays, colour and sound effects' in r.s.run(TEXT, DIALOG))
    shot(r, 'measured')
    if resize(r, 1024, 640):
        shot(r, 'measured-small')
        resize(r, 1440, 900)

    r.check('a row turns off from the keyboard', r.s.run(CHECKBOX, 'Opening'))
    r.check('and is left out', wait(lambda: r.s.run(STATE)['leaveOut'] == ['Opening'], 5), r.s.run(STATE)['leaveOut'])
    shot(r, 'one-off')
    r.s.run(CLICK_TEXT, 'Use for this project', DIALOG)
    used = wait(lambda: r.s.run(PROJECT), 10)
    r.check('Use for this project sets the rules left on as the project\'s template',
            used and used['name'] == 'template.mp4' and len(used['summaries']) == len(rules) - 1 and 'Opening' not in used['text'], used)
    r.check('the dialog closes and a toast offers Undo',
            wait(lambda: not r.s.run(STATE)['open'], 5) and {'text': 'The AI will cut this project like template.mp4', 'action': 'Undo'} in r.s.run(TOASTS), r.s.run(TOASTS))
    draft = r.s.run("return window.__nuzky.agent.getState().draft")
    r.check('the AI panel has the request in its field, not sent', draft == 'Cut this video like template.mp4', draft)
    chip = f"return document.querySelector('{AI} button[aria-label=\"Stop cutting like template.mp4 in this project\"]')?.parentElement?.innerText ?? null"
    r.check('and its field shows the template as a chip', wait(lambda: r.s.run(chip) == 'Like template.mp4', 5), r.s.run(chip))
    shot(r, 'chip')
    r.s.run(f"document.querySelector('{AI} button[aria-label=\"Stop cutting like template.mp4 in this project\"]').click()")
    r.check('the chip\'s × stops using it, with Undo', wait(lambda: r.s.run(PROJECT) is None, 5) and r.s.run(TOAST_ACTION, 'The AI no longer cuts'))
    r.check('and Undo brings it back', wait(lambda: (r.s.run(PROJECT) or {}).get('name') == 'template.mp4', 5), r.s.run(PROJECT))

    r.s.run("window.__nuzky.template.setState({open: true})")
    wait(lambda: r.s.run(f"return !!document.querySelector('{DIALOG}')"), 5)
    r.s.run(CLICK_TEXT, 'Add to my style…', DIALOG)
    preview = wait(lambda: r.s.run(STATE)['preview'], 10)
    shown = r.s.run(TEXT, DIALOG)
    r.check('Add to my style first shows EDIT.md as it would be and what changes',
            preview and '## Zoom' in preview['text'] and '| Punch in |' in preview['text'] and 'Adds ' in shown and edit_md(r) is None, shown[:300])
    shot(r, 'preview')
    r.s.run(CLICK_TEXT, 'Add to my style', f'{DIALOG} section ~ div')
    written = wait(lambda: (t := edit_md(r)) and '| Punch in |' in t and t, 10)
    r.check('and writes it, with Undo in a toast', written and wait(lambda: any(t['text'].startswith('Added what template.mp4 teaches') for t in r.s.run(TOASTS)), 5), r.s.run(TOASTS))
    versions = r.s.run("return window.__nuzky.style.getState().view?.versions.map((v) => v.label) ?? []")
    r.check('as a version of the style', versions[:1] == ['Learned from template.mp4'], versions)
    r.s.run(f"document.querySelector('{DIALOG} button[aria-label=Close]').click()")

    r.s.run("window.__nuzky.library.setState({page: 'style'}); window.__nuzky.store.setState({view: 'home'})")
    row = f"""return [...document.querySelectorAll('{PAGE} section[aria-label="Learned rules"] li')].find((l) => l.firstElementChild.textContent === 'Zoom')?.innerText ?? null"""
    r.check('Your style says the rule came from the template', wait(lambda: 'From template.mp4' in (r.s.run(row) or ''), 10), r.s.run(row))
    shot(r, 'style-page')
    r.s.run("window.__nuzky.style.setState({learnOpen: true, learnTab: 'liked'})")
    learn = wait(lambda: r.s.run(TEXT, LEARN), 5) or ''
    r.check('Learn my style has the same panel as A video you like, for the style alone',
            'A video you like' in learn and 'Add to my style…' in learn and 'Use for this project' not in learn, learn[:400])
    shot(r, 'learn-tab')
    r.s.run(CLICK_TEXT, 'Choose another', LEARN)
    r.s.run("window.__nuzky.measureTemplate({path: arguments[0]}, 'style')", str(FIXTURES / 'speech.wav'))
    failed = wait(lambda: (s := r.s.run(STATE))['error'] and s, 120, 0.5)
    r.check('a file without a picture says so and keeps the choice open',
            failed and 'has no picture' in r.s.run(TEXT, LEARN) and 'Choose a video…' in r.s.run(TEXT, LEARN), failed and failed['error'])
    shot(r, 'error')

    # Measured from the editor and nothing chosen yet, the style's tab still starts with the video's length off.
    r.s.run("window.__nuzky.measureTemplate({path: arguments[0]}, 'project')", str(r.template))
    wait(lambda: r.s.run(STATE)['view'], 300, 0.5)
    rows = f"""return Object.fromEntries([...document.querySelectorAll('{LEARN} input[type=checkbox]')].map((c) => [c.getAttribute('aria-label'), c.checked]))"""
    shown = wait(lambda: (x := r.s.run(rows)) and 'Format and length' in x and x, 10) or {}
    r.check('Your style\'s tab starts with Format and length off, the rest on',
            shown.get('Format and length') is False and all(v for k, v in shown.items() if k != 'Format and length'), shown)
