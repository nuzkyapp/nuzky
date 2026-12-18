"""A sentence said more than once shows its takes in rows: the best one is checked and says why, the others say what
keeps them from it. Choosing another take keeps it and cuts the others as one undo step, before Remove retakes and
pauses and after it, when the take to keep is struck through; with Show N cuts off a settled sentence reads as one line."""
import time

from e2e.harness import FIXTURES, MODELS, flow, link_models, wait

TAKE = FIXTURES / 'reel-1.mp4'
MODEL = 'large-v3-turbo-q5_0'
LIST = '[role=listbox][aria-label=Transcript]'
GROUPS = f"""return [...document.querySelectorAll('{LIST} [role=radiogroup]')].map((g) => [...g.querySelectorAll('[role=radio]')]
    .map((r) => {{ const row = r.parentElement; return {{checked: r.getAttribute('aria-checked') === 'true', label: r.getAttribute('aria-label'),
        text: row.textContent, struck: row.querySelectorAll('[aria-label^="Cut "]').length,
        live: [...row.querySelectorAll('[role=option][data-t]')].filter((e) => !e.hasAttribute('aria-label')).length}}; }}));"""
LENGTH = "return window.__nuzky.store.getState().snap.project.tracks[0].clips.reduce((s, c) => Math.max(s, c.startUs + c.durationUs), 0)"
TOAST = "return window.__nuzky.store.getState().toasts.map((t) => t.text).filter((t) => t.startsWith(arguments[0]))"
UNDO_LABEL = 'window.__nuzky.api.peekHistory(window.__nuzky.store.getState().snap.sessionEpoch, false).then((p) => p?.label ?? null)'
SHOW = "[...document.querySelectorAll('label')].find((l) => /^Show \\d+ cuts?$/.test(l.textContent.trim()))?.querySelector('input')"


SETTLED = """const jobs = Object.values(window.__nuzky.store.getState().jobs);
return jobs.some((j) => j.kind === 'transcript' && j.status === 'done') && !jobs.some((j) => j.status === 'running');"""


def settle(r):
    """Waits for recognition and sound preparing to end and closes the toasts, so a screenshot shows the text alone."""
    wait(lambda: r.s.run(SETTLED), 120, 0.5)
    r.s.run("const st = window.__nuzky.store.getState(); st.toasts.forEach((t) => st.dismissToast(t.id))")
    time.sleep(0.6)


def setup(r):
    missing = [str(p) for p in (TAKE, MODELS / f'ggml-{MODEL}.bin') if not p.exists()]
    if missing:
        raise RuntimeError(f'run scripts/fixtures.sh first, missing: {missing}')
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))


def choose(r, group, take):
    r.s.run(f"document.querySelectorAll('{LIST} [role=radiogroup]')[{group}].querySelectorAll('[role=radio]')[{take}].click()")


def checked(groups):
    return [next((k for k, t in enumerate(g) if t['checked']), None) for g in groups]


@flow('transcript-takes', 'A sentence said more than once shows its takes in rows with the best one checked and why, and '
      'another take is kept with one click as one undo step, also once the takes are struck through', before=setup,
      reuse_transcripts=True)
def transcript_takes(r):
    r.import_media(TAKE)
    r.add_clip('reel-1.mp4')
    r.s.run("window.__nuzky.speech.setState({model: arguments[0], language: 'cs'})", MODEL)
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    if not r.check('the Transcript tab offers to transcribe', wait(lambda: r.s.run("return !!document.querySelector('[data-transcribe]')"), 10)):
        return
    r.s.run("document.querySelector('[data-transcribe]').click()")
    groups = lambda: r.s.run(GROUPS, retries=3) or []
    if not r.check('the restarted sentence shows its three takes in rows', wait(lambda: len(groups()) >= 1 and len(groups()[0]) == 3, 600, 1), groups()):
        return
    first = groups()[0]
    r.check('the best take is checked: the only whole one, said last', checked([first]) == [2] and 'best: only whole take' in first[2]['label'], first)
    r.check('the best take says why and the others what keeps them from it',
            'Best · only whole take' in first[2]['text'] and all('cut short' in t['text'] for t in first[:2]), [t['text'] for t in first])
    original = r.s.run(LENGTH)
    settle(r)
    r.shot('takes')

    choose(r, 0, 0)
    r.check('choosing the first take keeps it and cuts the other two',
            wait(lambda: checked(groups()[:1]) == [0] and groups()[0][0]['struck'] == 0 and all(t['struck'] and not t['live'] for t in groups()[0][1:]), 10),
            groups())
    r.check('the video is shorter by the takes cut', r.s.run(LENGTH) < original, [original, r.s.run(LENGTH)])
    r.check('a toast names the choice with Undo', wait(lambda: r.s.run(TOAST, 'Kept take 1 of 3'), 3), r.s.run(TOAST, 'Kept'))
    r.shot('first-take-kept')
    r.s.run("window.__nuzky.store.getState().undo()")
    r.check('one undo brings every take back', wait(lambda: r.s.run(LENGTH) == original and checked(groups()[:1]) == [2], 5), [r.s.run(LENGTH), groups()])

    r.s.run("document.querySelector('[data-remove-retakes]').click()")
    r.check('Remove retakes and pauses keeps the best take and strikes the others in their rows',
            wait(lambda: checked(groups()[:1]) == [2] and all(t['struck'] for t in groups()[0][:2]) and groups()[0][2]['live'] > 0, 10), groups())
    rough = r.s.run(LENGTH)
    settle(r)
    r.shot('after-rough-cut')

    choose(r, 0, 1)
    r.check('choosing a struck take brings it back and cuts the take that stayed',
            wait(lambda: checked(groups()[:1]) == [1] and groups()[0][1]['live'] > 0 and groups()[0][1]['struck'] == 0 and groups()[0][2]['struck'] > 0, 10),
            groups())
    r.check('the history names it as one step', r.s.call(UNDO_LABEL)['value'] == 'Choose take', r.s.call(UNDO_LABEL))
    r.check('the video length changed by the swap only', r.s.run(LENGTH) != rough, [rough, r.s.run(LENGTH)])
    r.shot('struck-take-kept')
    r.s.run("window.__nuzky.store.getState().undo()")
    r.check('one undo leaves the best take again', wait(lambda: r.s.run(LENGTH) == rough and checked(groups()[:1]) == [2], 5), [r.s.run(LENGTH), groups()])

    r.s.run(f"{SHOW}.click()")
    r.check('with Show N cuts off the settled sentence reads as one line', wait(lambda: not groups(), 3), groups())
    r.shot('cuts-hidden')
    r.s.run(f"{SHOW}.click()")
    r.check('no error was shown', not r.errors(), r.errors())
