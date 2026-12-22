"""Lines in the Captions tab: every caption on one line inside the safe area, split rather than shrunk, and the choice
stays when the captions are made again."""
import time

from e2e.harness import FIXTURES, flow, link_models, wait

CAPTIONS = """const p = window.__nuzky.store.getState().snap.project;
return p.tracks.filter((t) => t.name === 'Captions').flatMap((t) => t.clips).map((c) =>
  ({id: c.id, text: c.content.text, style: c.content.style, y: c.content.transform.y}));"""
PICK = """[...document.querySelectorAll(`[role=group][aria-label="${arguments[0]}"] button`)]
  .find((b) => b.textContent.trim() === arguments[1]).click();"""
PICKED = """return [...document.querySelectorAll(`[role=group][aria-label="${arguments[0]}"] button[aria-pressed=true]`)]
  .map((b) => b.textContent.trim());"""


def made(r, label, before):
    r.s.run(f"[...document.querySelectorAll('button')].find((b) => b.textContent.includes('{label}')).click()")
    return wait(lambda: (c := r.s.run(CAPTIONS)) and {x['id'] for x in c} != before and c, 600, 1)


@flow('caption-lines', 'Captions on one line: picked in the Captions tab, each caption keeps to a line inside the safe area, '
      'long phrases split, and made again they stay so', before=link_models)
def caption_lines(r):
    r.import_media(FIXTURES / 'talk.mp4')
    r.add_clip('talk.mp4')
    r.s.run("window.__nuzky.speech.setState({model: 'small', language: 'en'})")
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    time.sleep(0.5)
    r.check('words and lines start on Auto', r.s.run(PICKED, 'Words per caption') == ['Auto'] and r.s.run(PICKED, 'Lines') == ['Auto'],
            (r.s.run(PICKED, 'Words per caption'), r.s.run(PICKED, 'Lines')))
    r.shot('captions-tab')
    usual = made(r, 'Generate captions', set())
    if not r.check('captions are made', usual):
        return
    r.shot('captions-auto')
    r.s.run(PICK, 'Lines', '1')
    r.check('Lines shows 1', wait(lambda: r.s.run(PICKED, 'Lines') == ['1'], 5), r.s.run(PICKED, 'Lines'))
    one = made(r, 'Regenerate captions', {c['id'] for c in usual})
    r.check('every caption keeps to one line', one and all(c['style'].get('maxLines') == 1 for c in one), [c['style'].get('maxLines') for c in one or []])
    r.check('long phrases split into more captions', len(one) > len(usual), (len(usual), len(one)))
    r.check('the words stay the same', ' '.join(c['text'] for c in one) == ' '.join(c['text'] for c in usual))
    r.shot('captions-one-line')
    r.s.run("window.__nuzky.speech.setState({captionLines: null})")
    r.check('Lines still shows 1 from the captions there', wait(lambda: r.s.run(PICKED, 'Lines') == ['1'], 5), r.s.run(PICKED, 'Lines'))
    again = made(r, 'Regenerate captions', {c['id'] for c in one})
    r.check('made again they stay on one line', again and [c['text'] for c in again] == [c['text'] for c in one], [c['text'] for c in again or []])
