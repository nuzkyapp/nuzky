"""What a transcript cut takes out stays in the text struck through and comes back: Remove retakes and pauses leaves
its cuts struck through with their kind, a click selects one and Restore (or R) brings it back as one undo step, a
double-click brings one back at once, Show N cuts hides them, and Restore by kind brings back every cut of a kind. Once
all came back, the timeline and its captions are as they were before the cut, as Undo would leave them."""

from e2e.harness import FIXTURES, MODELS, flow, link_models, press, wait

TAKE = FIXTURES / 'reel-2.mp4'
MODEL = 'large-v3-turbo-q5_0'
LIST = '[role=listbox][aria-label=Transcript]'
STRUCK = f"""return [...document.querySelectorAll('{LIST} [role=option][aria-label^="Cut "]')]
    .map((e) => ({{t: Number(e.dataset.t), label: e.getAttribute('aria-label'), text: e.textContent,
                   line: getComputedStyle(e).textDecorationLine, selected: e.getAttribute('aria-selected') === 'true'}}));"""
WORDS = f"""return [...document.querySelectorAll('{LIST} [role=option][data-t]')]
    .filter((e) => !e.hasAttribute('aria-label')).map((e) => e.textContent);"""
BAR = f"""const bar = document.querySelector('{LIST}').nextElementSibling;
return bar ? {{text: bar.querySelector('span')?.textContent ?? null,
               buttons: [...bar.querySelectorAll('button')].map((b) => b.textContent.trim())}} : null;"""
LENGTH = "return window.__nuzky.store.getState().snap.project.tracks[0].clips.reduce((s, c) => Math.max(s, c.startUs + c.durationUs), 0)"
CAPTIONS = """const t = window.__nuzky.store.getState().snap.project.tracks.find((t) => t.name === 'Captions');
return t ? t.clips.map((c) => [c.startUs, c.durationUs, c.content.text]) : null;"""
SHOW = """const label = [...document.querySelectorAll('label')].find((l) => /^Show \\d+ cuts?$/.test(l.textContent.trim()));
return label ? {text: label.textContent.trim(), checked: label.querySelector('input')?.checked ?? null} : null;"""


def setup(r):
    missing = [str(p) for p in (TAKE, MODELS / f'ggml-{MODEL}.bin') if not p.exists()]
    if missing:
        raise RuntimeError(f'run scripts/fixtures.sh first, missing: {missing}')
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))


def click(r, selector_js):
    return r.s.run(f"const e = {selector_js}; if (!e) return false; e.click(); return true;")


def token(r, t):
    return f"document.querySelector('{LIST} [data-t=\"{t}\"]')"


def double_click(r, t):
    r.s.run(f"{token(r, t)}.dispatchEvent(new MouseEvent('dblclick', {{bubbles: true, detail: 2}}))")


def select(r, t):
    r.s.run(f"""const e = {token(r, t)}; document.querySelector('{LIST}').focus();
        e.dispatchEvent(new PointerEvent('pointerdown', {{bubbles: true, button: 0, isPrimary: true}}));
        e.dispatchEvent(new PointerEvent('pointerup', {{bubbles: true, button: 0, isPrimary: true}}));""")


def menu_item(r, start):
    return click(r, f"[...document.querySelectorAll('[role=menuitem]')].find((m) => m.textContent.trim().startsWith({start!r}))")


def open_transcript(r, words):
    """The take on the timeline and its words, which the script `words` reads, in the Transcript tab."""
    r.import_media(TAKE)
    r.add_clip('reel-2.mp4')
    r.s.run("window.__nuzky.speech.setState({model: arguments[0], language: 'cs'})", MODEL)
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    if not r.check('the Transcript tab offers to transcribe', wait(lambda: r.s.run("return !!document.querySelector('[data-transcribe]')"), 10)):
        return False
    r.s.run("document.querySelector('[data-transcribe]').click()")
    return r.check('the transcript shows the words', wait(lambda: len(r.s.run(words, retries=3) or []) > 12, 600, 1), r.s.run(words, retries=3))


@flow('transcript-cuts', 'What a transcript cut takes out stays struck through in the text and comes back one by one, '
      'by kind or all at once, each as one undo step, with the timeline and captions as they were', before=setup,
      reuse_transcripts=True)
def transcript_cuts(r):
    if not open_transcript(r, WORDS):
        return
    r.s.run("[...document.querySelectorAll('[role=tab]')].find((t) => t.textContent.trim() === 'Captions').click()")
    generate = "return [...document.querySelectorAll('button')].find((b) => b.textContent.includes('Generate captions') && !b.disabled)"
    if not r.check('the Captions tab offers to generate captions', wait(lambda: r.s.run(f"{generate} ? true : false"), 120, 1)):
        return
    r.s.run(f"{generate.removeprefix('return ')}.click()")
    if not r.check('captions are made from the transcript', wait(lambda: r.s.run(CAPTIONS), 300, 1)):
        return
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    wait(lambda: r.s.run(f"return !!document.querySelector('{LIST}')"), 10)
    original = {'length': r.s.run(LENGTH), 'captions': r.s.run(CAPTIONS), 'words': r.s.run(WORDS)}
    r.shot('before')

    click(r, "document.querySelector('[data-remove-retakes]')")
    struck = lambda: r.s.run(STRUCK) or []
    if not r.check('Remove retakes and pauses leaves its cuts in the text, struck through',
                   wait(lambda: len(struck()) >= 2, 10) and all(s['line'] == 'line-through' for s in struck()), struck()):
        return
    cut_length = r.s.run(LENGTH)
    r.check('the cut made the video shorter', cut_length < original['length'], [original['length'], cut_length])
    kinds = {s['label'].split(':')[0].split(',')[0].removeprefix('Cut ') for s in struck()}
    r.check('each cut says what it was', kinds and kinds <= {'retake', 'filler word', 'hesitation', 'pause', 'deleted passage'}, kinds)
    r.check('Show N cuts says how many and is on', (r.s.run(SHOW) or {}).get('checked') is True, r.s.run(SHOW))
    r.shot('struck')

    worded = next((s for s in struck() if ':' in s['label']), struck()[0])
    select(r, worded['t'])
    bar = lambda: r.s.run(BAR)
    r.check('a struck passage selects with a click and the bar offers Restore instead of Delete',
            wait(lambda: (bar() or {}).get('buttons') == ['Restore'], 3), bar())
    r.shot('struck-selected')
    before_restore = len(struck())
    press('r')
    r.check('R brings the selected cut back onto the timeline and out of the struck text',
            wait(lambda: len(struck()) == before_restore - 1 and r.s.run(LENGTH) > cut_length, 5), [len(struck()), r.s.run(LENGTH)])
    r.shot('one-restored')
    r.s.run("window.__nuzky.store.getState().undo()")
    r.check('one undo cuts it again', wait(lambda: len(struck()) == before_restore and r.s.run(LENGTH) == cut_length, 5),
            [len(struck()), r.s.run(LENGTH)])

    double_click(r, struck()[0]['t'])
    r.check('a double-click on a struck passage brings it back at once', wait(lambda: len(struck()) == before_restore - 1, 5), len(struck()))
    r.s.run("window.__nuzky.store.getState().undo()")
    wait(lambda: len(struck()) == before_restore, 5)

    click(r, "[...document.querySelectorAll('label')].find((l) => /^Show \\d+ cuts?$/.test(l.textContent.trim()))?.querySelector('input')")
    r.check('Show N cuts unchecked hides the struck words', wait(lambda: not struck(), 3), struck())
    r.shot('cuts-hidden')
    click(r, "[...document.querySelectorAll('label')].find((l) => /^Show \\d+ cuts?$/.test(l.textContent.trim()))?.querySelector('input')")
    r.check('checked again they show again', wait(lambda: len(struck()) == before_restore, 3), len(struck()))

    click(r, "[...document.querySelectorAll('button[aria-haspopup=menu]')].find((b) => b.textContent.trim() === 'Restore')")
    items = lambda: r.s.run("return [...document.querySelectorAll('[role=menuitem]')].map((m) => m.textContent.trim())") or []
    r.check('Restore lists each kind with its count and length', wait(lambda: len(items()) >= 1, 3), items())
    r.shot('restore-menu')
    everything = next((i for i in items() if i.startswith('All ')), None) or items()[0]
    menu_item(r, everything)
    r.check('restoring every cut leaves no struck words', wait(lambda: not struck(), 5), struck())
    r.check('the video is as long as before the cut', wait(lambda: r.s.run(LENGTH) == original['length'], 5),
            [original['length'], r.s.run(LENGTH)])
    r.check('the captions are as they were before the cut, as Undo would leave them', r.s.run(CAPTIONS) == original['captions'],
            {'before': original['captions'], 'after': r.s.run(CAPTIONS)})
    r.check('the transcript reads as before', r.s.run(WORDS) == original['words'])
    r.check('no error was shown', not r.errors(), r.errors())
    r.shot('all-restored')
