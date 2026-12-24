"""The graphics card ends Nuzky while it recognises speech, as whisper.cpp does on some old cards. The next start says once
that the processor recognises speech now, Settings › Models says it too, and the captions finish there. Use the graphics
card brings the card back; when it then fails without ending Nuzky, the captions still finish on the processor. A normal
restart says nothing."""
import json, subprocess, time

from e2e.diagnostics import log_text, restart
from e2e.harness import FIXTURES, MACOS, flow, link_models, wait

TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => t.text)"
CARD = "window.__nuzky.api.speechSetup('en').then((s) => JSON.stringify({gpu: s.gpu, failed: s.cardFailed}))"
GENERATE = "document.querySelector('[data-generate-captions]')"
USE = "[...document.querySelectorAll('[role=dialog] button')].find((b) => b.textContent.trim() === 'Use the graphics card')"
SAID = 'Your graphics card closed Nuzky while it recognised speech'


def setup(r):
    link_models(r)
    r.failure = r.work / 'speech-card'
    r.failure.write_text('crash')
    r.env['NUZKY_TEST_SPEECH_CARD'] = str(r.failure)


def generate(r):
    r.s.run("window.__nuzky.store.setState({view: 'editor'}); window.__nuzky.speech.setState({model: 'small', language: 'en'});"
            "window.__nuzky.store.getState().select([]);"
            "[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    if not wait(lambda: r.s.run(f'return !!{GENERATE} && !{GENERATE}.disabled'), 20):
        raise RuntimeError('Generate captions cannot be clicked')
    r.s.run(f'{GENERATE}.click()')


def finished(r, name):
    job = wait(lambda: next((j for j in r.state()['jobs'] if j['kind'] == 'captions' and j['status'] != 'running'), None), 600, 1)
    r.check(name, job and job['status'] == 'done', job)


def card(r):
    return json.loads(r.s.call(CARD)['value'])


@flow('speech_card', 'After the graphics card ends Nuzky while it recognises speech, the next start says once that the processor does '
      'it now, captions finish there, and Settings › Models brings the card back; a card that fails without a crash falls back at once',
      # Metal is not known to end Nuzky, so a Mac notes no such crash (crates/analysis/src/card.rs).
      before=setup, manual=MACOS)
def speech_card(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    wait(lambda: r.s.run("return window.__nuzky.store.getState().saveState === 'saved'"), 10)
    r.check('recognition starts on the graphics card', card(r) == {'gpu': True, 'failed': False}, card(r))
    generate(r)

    def gone():
        try:
            r.s.run('return 1')
            return False
        except Exception:
            return True
    r.check('the graphics card ends Nuzky', wait(gone, 120, 1))

    restart(r)
    said = lambda: [t for t in r.s.run(TOASTS) if t.startswith(SAID)]
    r.check('the next start says that the processor recognises speech now', wait(said, 10), r.s.run(TOASTS))
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    time.sleep(1)
    r.shot('said')
    r.check('recognition uses the processor', card(r) == {'gpu': False, 'failed': True}, card(r))
    generate(r)
    finished(r, 'the captions finish on the processor')

    restart(r)
    time.sleep(2)
    r.check('a normal restart does not say it again', not said(), r.s.run(TOASTS))
    r.check('and stays on the processor', card(r) == {'gpu': False, 'failed': True}, card(r))
    r.s.run("window.__nuzky.openSettings('models', 'speech')")
    r.check('Settings › Models offers the card again', wait(lambda: r.s.run(f'return !!{USE}'), 10))
    time.sleep(0.5)
    r.shot('settings')
    r.failure.write_text('recognition')
    r.s.run(f'{USE}.click()')
    r.check('Use the graphics card brings it back', wait(lambda: card(r) == {'gpu': True, 'failed': False}, 10), card(r))
    r.check('the focus moves to the chosen model', wait(lambda: r.s.run("return document.activeElement?.name === 'captions-model'"), 5))
    r.shot('settings-again')
    r.s.run("window.__nuzky.settings.setState({open: false})")

    short = r.work / 'short.mp4'
    subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', str(FIXTURES / 'talk.mp4'), '-t', '6', '-c', 'copy', str(short)], check=True)
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    r.import_media(short)
    r.add_clip('short.mp4')
    generate(r)
    finished(r, 'the captions finish although the card fails')
    r.check('the log says so', 'Speech recognition failed on the graphics card' in log_text(r))
    r.check('a failure without a crash keeps the card for next time', card(r) == {'gpu': True, 'failed': False}, card(r))
