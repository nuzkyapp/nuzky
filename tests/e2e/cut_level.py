"""One slider from Natural to Aggressive sets how tight the Transcript's cuts are. It starts from the pauses in the
creator's style, the buttons say how many cuts and how long they are while it moves, Natural keeps the pauses after
sentences that Aggressive cuts, the step stays for next time, an agent reads and moves it, and Remove retakes and
pauses cuts what its button said."""
import json, re

from e2e.harness import FIXTURES, MODELS, Bridge, flow, link_models, press, wait

TAKE = FIXTURES / 'reel-1.mp4'
MODEL = 'large-v3-turbo-q5_0'
LIST = '[role=listbox][aria-label=Transcript]'
SLIDER = "document.querySelector('input[type=range][aria-label=\"How tight cuts are\"]')"
OPEN = """const d = document.querySelector('[role=dialog][aria-label="How tight cuts are"]'); if (d) return true;
const b = document.querySelector('[data-cut-settings]'); if (!b) return false; b.click(); return true;"""
SHOWN = f"""const buttons = [...document.querySelectorAll('button')];
const pauses = buttons.find((b) => /^Remove (\\d+ pauses?|pauses)/.test(b.textContent.trim()));
const over = [...document.querySelectorAll('span')].find((s) => s.textContent.startsWith('Pauses over'));
return {{level: Number({SLIDER}.value), title: {SLIDER}.closest('[title]')?.title ?? null,
         pauses: pauses?.textContent.trim() ?? null, over: over?.textContent ?? null,
         rough: document.querySelector('[data-remove-retakes]')?.textContent.trim() ?? null,
         summary: document.querySelector('[data-cut-summary]')?.textContent.trim() ?? null}};"""
VIEW = 'window.__nuzky.api.transcriptView(arguments[0]).then((v) => JSON.stringify(v))'
SHOW = """const label = [...document.querySelectorAll('label')].find((l) => /^Show \\d+ cuts?$/.test(l.textContent.trim()));
return label ? label.textContent.trim() : null;"""
TOAST = "return window.__nuzky.store.getState().toasts.map((t) => t.text).filter((t) => t.startsWith('Removed'))"
STYLE = ('# Editing style\n\n## Settings\n\n| Setting | Value |\n|---|---|\n'
         '| edit_transcript shorten_pauses_us | 300000 |\n\n## Pauses\n\nShorten every pause longer than 300 ms.\n')


def setup(r):
    missing = [str(p) for p in (TAKE, MODELS / f'ggml-{MODEL}.bin') if not p.exists()]
    if missing:
        raise RuntimeError(f'run scripts/fixtures.sh first, missing: {missing}')
    link_models(r, ('ggml-silero-v5.1.2.bin', f'ggml-{MODEL}.bin'))
    (r.work / 'data/nuzky/EDIT.md').write_text(STYLE)


def seconds(text):
    found = re.findall(r'(\d+\.\d) s', text or '')
    return float(found[-1]) if found else 0.0


def cuts(text):
    found = re.search(r'(\d+) cuts?', text or '')
    return int(found.group(1)) if found else 0


def view(r, level):
    answer = r.s.call(VIEW, level)
    return json.loads(answer['value']) if answer.get('ok') else None


def move(r, key, level, over):
    """A real key on the focused slider, then the buttons once they show that step's pause length and cuts."""
    r.s.run(OPEN)
    r.s.run(f'{SLIDER}.focus()')
    press(key)
    return wait(lambda: (s := r.s.run(SHOWN))['level'] == level and s['over'] == over and ' s' in (s['rough'] or '') and s, 5) or r.s.run(SHOWN)


@flow('cut-level', 'One slider from Natural to Aggressive starts from the style, shows live in the buttons what the cuts '
      'take, keeps pauses after sentences when natural, stays for next time, is read and moved by an agent, and '
      'Remove retakes and pauses cuts what its button said', before=setup, reuse_transcripts=True)
def cut_level(r):
    r.import_media(TAKE)
    r.add_clip('reel-1.mp4')
    r.s.run("window.__nuzky.speech.setState({model: arguments[0], language: 'cs'})", MODEL)
    r.s.run("document.querySelector('[data-tab=transcript]').click()")
    if not r.check('the Transcript tab offers to transcribe', wait(lambda: r.s.run("return !!document.querySelector('[data-transcribe]')"), 10)):
        return
    r.s.run("document.querySelector('[data-transcribe]').click()")
    if not r.check('the slider shows once the words are there', wait(lambda: r.s.run(OPEN) and r.s.run(f'return !!{SLIDER}'), 600, 1)):
        return
    jobs = "return Object.entries(window.__nuzky.store.getState().jobs).some(([id, j]) => id.startsWith('audio:') && j.status === 'running')"
    wait(lambda: not r.s.run(jobs), 120, 0.5)
    styled = wait(lambda: (s := r.s.run(SHOWN))['rough'] and 'cut' in s['rough'] and s, 30) or r.s.run(SHOWN)
    r.check('with nothing chosen the slider starts at the step closest to the style\'s 300 ms pauses, and says so',
            styled['level'] == 4 and 'Set from your style' in (styled['title'] or '') and styled['over'] == 'Pauses over 0.3 s', styled)
    r.shot('from-style')

    natural = move(r, 'Home', 1, 'Pauses over 0.8 s')
    r.check('Natural shows longer pauses and a shorter cut in both buttons at once',
            natural['level'] == 1 and natural['over'] == 'Pauses over 0.8 s' and seconds(natural['rough']) < seconds(styled['rough']),
            {'style': styled, 'natural': natural})
    r.check('the line under Remove retakes and pauses names the step and the pauses',
            natural['summary'] == 'Natural · pauses over 0.8 s, cut', natural)
    r.shot('natural')
    aggressive = move(r, 'End', 5, 'Pauses over 0.2 s')
    r.check('Aggressive cuts more pauses and more time than Natural',
            aggressive['over'] == 'Pauses over 0.2 s' and seconds(aggressive['rough']) > seconds(natural['rough'])
            and seconds(aggressive['pauses']) > seconds(natural['pauses']), {'natural': natural, 'aggressive': aggressive})
    r.shot('aggressive')

    loose, tight = view(r, 1), view(r, 5)

    def kept_after_sentences(v):
        """The silence each pause between two words keeps after a word that ends a sentence."""
        words = v['words']
        kept = []
        for p in v['pauses']:
            before = [w for w in words if w['endUs'] <= p['startUs']]
            if before and any(w['startUs'] >= p['endUs'] for w in words) and re.search(r'[.!?…]$', before[-1]['text'].strip()):
                kept.append(p['gapUs'] - (p['endUs'] - p['startUs']))
        return kept
    natural_kept, aggressive_kept = kept_after_sentences(loose), kept_after_sentences(tight)
    r.check('after a sentence Natural keeps 1.2 s of a long pause and Aggressive 0.2 s',
            natural_kept and all(abs(k - 1_200_000) <= 1_000 for k in natural_kept)
            and aggressive_kept and all(abs(k - 200_000) <= 1_000 for k in aggressive_kept),
            {'natural': natural_kept, 'aggressive': aggressive_kept})
    r.check('a step keeps more silence around words when natural',
            loose['tightness']['afterWordUs'] > tight['tightness']['afterWordUs'] and len(loose['pauses']) < len(tight['pauses']),
            {'natural': loose['tightness'], 'aggressive': tight['tightness']})

    saved = r.work / 'data/nuzky/cut-level.json'
    r.check('the step the user chose stays for next time', wait(lambda: saved.exists() and json.loads(saved.read_text()).get('level') == 5, 5),
            saved.read_text() if saved.exists() else None)
    bridge = Bridge(r, r.saved_project())
    try:
        read = bridge.call('get_transcript', {'detail': 'sentences'})['cut_level']
        r.check('an agent reads the step, where it comes from and what it cuts',
                read['level'] == 5 and read['source'] == 'chosen' and read['tightness']['pauseUs'] == 200_000, read)
        bridge.call('set_cut_level', {'level': 2})
        moved = wait(lambda: (s := r.s.run(SHOWN))['level'] == 2 and s['over'] == 'Pauses over 0.6 s' and s, 5) or r.s.run(SHOWN)
        r.check('an agent moves the slider in the open app', moved['level'] == 2, moved)
        r.shot('agent-moved')
        refused = bridge.rpc('tools/call', {'name': 'set_cut_level', 'arguments': {'level': 9}})
        r.check('a step outside 1 to 5 is refused', 'INVALID_CUT_LEVEL' in json.dumps(refused), refused)
    finally:
        bridge.close()

    before = move(r, 'End', 5, 'Pauses over 0.2 s')
    clips = lambda: len(r.state()['tracks'][0]['clips'])
    shown_clips = clips()
    r.s.run(OPEN)
    r.s.run(f'{SLIDER}.focus()')
    press('Delete')
    press('BackSpace')
    r.check('Delete and Backspace on the focused slider leave the selected clip alone',
            not wait(lambda: clips() != shown_clips, 2) and r.s.run(f'return document.activeElement === {SLIDER}'), clips())
    said = {'cuts': cuts(before['rough']), 'seconds': seconds(before['rough'])}
    r.s.run("document.querySelector('[data-remove-retakes]').click()")
    toast = wait(lambda: r.s.run(TOAST), 10) or []
    r.check('Remove retakes and pauses removes the time its button said',
            toast and abs(seconds(toast[0]) - said['seconds']) <= 0.1, {'button': before['rough'], 'toast': toast})
    show = wait(lambda: r.s.run(SHOW), 5)
    r.check('and leaves as many cuts as it said', show == f"Show {said['cuts']} cut{'' if said['cuts'] == 1 else 's'}", {'button': before['rough'], 'show': show})
    r.check('no error was shown', not r.errors(), r.errors())
    r.shot('cut')
