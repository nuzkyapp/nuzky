"""Saving the transcript (#510). A Czech talk is transcribed, one word is corrected and two are cut; Save in the
Transcript tab copies the transcript or saves it as a .txt file, with or without the paragraphs' times, and the file
reads as the panel shows it. A name the save dialog did not ask to replace is never overwritten."""
import json, time

from e2e.chapters import setup
from e2e.harness import MACOS, Bridge, flow, wait
from e2e.reel import MODEL, poll

BUTTON = "document.querySelector('[data-save-transcript]')"
ITEMS = "return [...document.querySelectorAll('[role=menu] [role=menuitem]')].map((e) => e.textContent.trim())"
CHOOSE = """const item = [...document.querySelectorAll('[role=menu] [role=menuitem]')].find((e) => e.textContent.trim() === arguments[0]);
if (!item) return false; item.click(); return true;"""
# Each paragraph of the panel: its timecode and its words, without the pause and hesitation chips.
PARAGRAPHS = """return [...document.querySelectorAll('[role=listbox][aria-label=Transcript] [data-paragraph]')].map((p) => ({
  time: p.firstElementChild.textContent,
  words: [...p.querySelectorAll('[role=option][data-t]')].filter((e) => !e.hasAttribute('aria-label')).map((e) => e.textContent.trim())}))"""


APPLY = '(done) => window.__nuzky.store.getState().setSnap(done.snapshot)'


def view(r):
    return json.loads(r.s.call('window.__nuzky.api.transcriptView(3).then(JSON.stringify)')['value'])


def paragraphs(r):
    return r.s.run(PARAGRAPHS, retries=3) or []


def open_menu(r):
    r.s.run(f'{BUTTON}.click()')
    return wait(lambda: r.s.run(ITEMS), 5)


def toasts(r):
    return r.s.run('return window.__nuzky.store.getState().toasts.map((t) => ({kind: t.kind, text: t.text, action: t.action?.label ?? null}))',
                   retries=3) or []


def choose(r, label, to=None):
    """Opens Save and chooses `label`; a save dialog it opens answers `to` as Save does (`answerNextSave`). Returns the toasts
    that follow."""
    shown = len(toasts(r))
    if to is not None:
        r.s.run('window.__nuzky.answerNextSave(arguments[0])', str(to))
    open_menu(r)
    r.s.run(CHOOSE, label)
    return wait(lambda: toasts(r)[shown:], 10)


@flow('transcript-save', 'Save in the Transcript tab copies the transcript or saves it as text, with or without times, as the '
      'panel shows it after a correction and a cut, and never overwrites a file the save dialog did not ask about',
      before=setup, reuse_transcripts=True)
def transcript_save(r):
    r.s.call("window.__nuzky.store.getState().edit({type: 'renameProject', name: 'Morning routine'})")
    bridge = Bridge(r, r.saved_project())
    try:
        job = poll(bridge, bridge.call('transcribe', {'language': 'cs', 'model': MODEL}), 600)
        r.check('the talk is transcribed', job['status'] == 'done', job)
    finally:
        bridge.close()
    r.s.run("window.__nuzky.store.setState({panelTab: 'transcript'})")
    r.check('the Transcript tab shows the words', wait(lambda: len(paragraphs(r)) > 1, 20), paragraphs(r))

    epoch = r.state()['epoch']
    first = view(r)
    word = first['words'][1]
    # As the panel does: the answer's snapshot becomes the editor's.
    fixed = r.s.call(f'window.__nuzky.api.correctWords(arguments[0], arguments[1], arguments[2]).then({APPLY})', first['key'],
                     [{'i': 1, 'text': 'Opraveno', 'expected': word['text']}], epoch)
    r.check(f'the user corrects "{word["text"].strip()}" to "Opraveno"', fixed['ok'], fixed)
    corrected = view(r)
    cut = r.s.call(f'window.__nuzky.api.cutWords(arguments[0], [[3, 4]], [], 3, arguments[1]).then({APPLY})', corrected['key'], epoch)
    r.check('and cuts two words', cut['ok'], cut)
    shown = wait(lambda: (lambda p: p if 'Opraveno' in p[0]['words'] and sum(len(x['words']) for x in p) == len(first['words']) - 2
                          else None)(paragraphs(r)), 10)
    r.check('the panel shows the correction and not the cut words', shown, paragraphs(r)[:1])

    items = open_menu(r)
    r.check('Save beside Chapters opens a menu with Copy text, Save as text… and Save with times…',
            items == ['Copy text', 'Save as text…', 'Save with times…'], items)
    time.sleep(0.4)
    r.shot('save-menu')
    r.key('Escape')
    r.check('Esc closes the menu and focus returns to Save', wait(lambda: not r.s.run(ITEMS), 5)
            and r.s.run(f'return document.activeElement === {BUTTON}'))

    shown = paragraphs(r)
    plain = '\n\n'.join(' '.join(p['words']) for p in shown) + '\n'
    timed = '\n\n'.join(f"{p['time']} {' '.join(p['words'])}" for p in shown) + '\n'

    r.s.run('window.__copied = null; navigator.clipboard.writeText = async (t) => { window.__copied = t; };')
    toast = choose(r, 'Copy text')
    copied = r.s.run('return window.__copied')
    r.check('Copy text puts the transcript on the clipboard as the panel shows it', copied == plain, copied and copied[:300])
    r.check('and a toast says so', toast and toast[0]['text'] == 'Copied the transcript', toast)

    if not MACOS:
        # Only macOS lets a flow answer the system's save dialog (src-tauri/src/test_bridge.rs).
        r.check('no error toast', not r.errors(), r.errors())
        return
    folder = r.work / 'exports'
    folder.mkdir()
    text, with_times = folder / 'Morning routine transcript.txt', folder / 'Morning routine times.txt'
    toast = choose(r, 'Save as text…', text)
    asked = r.s.run('return window.__nuzky.savesAsked.at(-1)')
    r.check('the save dialog offers "Morning routine transcript.txt"', asked and asked.endswith('/Morning routine transcript.txt'), asked)
    saved = text.read_text(encoding='utf-8') if text.exists() else None
    r.check('Save as text… saves the paragraphs the panel shows, corrected and without the cut words', saved == plain,
            {'file': saved and saved[:300], 'panel': plain[:300]})
    said = [w['text'].strip() for w in view(r)['words']]
    r.check("and has every word of the project's transcript in order", saved and saved.split() == ' '.join(said).split(),
            said[:20])
    r.check('a toast names the file and offers Show in folder', toast and toast[0]['text'] == f'Saved the transcript as {text.name}'
            and toast[0]['action'] == 'Show in folder', toast)
    r.shot('saved-toast')

    choose(r, 'Save with times…', with_times)
    saved_timed = with_times.read_text(encoding='utf-8') if with_times.exists() else None
    r.check('Save with times… leads each paragraph with its time as the panel does', saved_timed == timed,
            {'file': saved_timed and saved_timed[:300], 'panel': timed[:300]})

    text.write_text('notes the user keeps', encoding='utf-8')
    toast = choose(r, 'Save as text…', folder / 'Morning routine transcript')
    r.check('a name the dialog did not ask about is not overwritten: a toast says it exists',
            toast and toast[0]['kind'] == 'error' and toast[0]['text'] == f'{text.name} already exists. Save again with another name.', toast)
    r.check('and the file stays as it was', text.read_text(encoding='utf-8') == 'notes the user keeps')
    choose(r, 'Save as text…', text)
    r.check('a name the dialog asked about is replaced', text.read_text(encoding='utf-8') == plain)
    (r.work / 'transcript-preview.txt').write_text(saved_timed or '', encoding='utf-8')
