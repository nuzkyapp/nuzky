"""A project a newer Nuzky saved, opened in this one: it says why it does not open to edit, then opens it to look at
without changing the file, or edits a copy. A project of Nuzky 0.1.15 opens to edit and saves as it was, saying which
Nuzky saved it. A settings file that is not valid is kept aside with a message."""
import json, os, time

from e2e.harness import FIXTURES, flow, wait
from e2e.home import DAY, make, projects_dir

CLICK = """const el = [...document.querySelectorAll(arguments[1] + ' button')].find((b) => b.textContent.trim() === arguments[0]);
if (!el) return false; el.click(); return true;"""
DIALOG = """const d = document.querySelector('dialog[aria-labelledby=newer-title]');
return d?.open ? {title: d.querySelector('h2').textContent, text: d.querySelector('p').textContent} : null;"""
SNAP = "const s = window.__nuzky.store.getState().snap; return {name: s.project.name, path: s.path, readOnly: s.readOnly};"
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => t.text);"
STATUS = "return document.querySelector('header [role=status]')?.textContent ?? null;"


def seed(r):
    newer = make(r, 'future.nuzky', 'From the future', [FIXTURES / 'talk.mp4'], 1)
    project = json.loads(newer.read_text())
    # A newer Nuzky saved it with a field this one does not know.
    project['savedBy'] = '9.0.0'
    project['tracks'][0]['clips'][0]['content']['glow'] = 0.5
    newer.write_text(json.dumps(project, indent=2))
    old = make(r, 'old.nuzky', 'Old trip', [FIXTURES / 'talk.mp4'], 2)
    project = json.loads(old.read_text())
    project.pop('savedBy')
    old.write_text(json.dumps(project, indent=2))
    for path, days in ((newer, 1), (old, 2)):
        os.utime(path, (time.time() - days * DAY,) * 2)
    (r.work / 'data/nuzky/caption-styles.json').write_text('{damaged')


@flow('project-format', 'A project a newer Nuzky saved opens only to look at or as a copy and stays as it was; a project '
      'of 0.1.15 saves as it was with the Nuzky that saved it; a damaged settings file is kept aside', before=seed, home=True)
def project_format(r):
    newer, old = projects_dir(r) / 'future.nuzky', projects_dir(r) / 'old.nuzky'
    newer_bytes, newer_mtime, old_bytes = newer.read_bytes(), newer.stat().st_mtime, old.read_bytes()

    # The newest project is the newer Nuzky's, so the one before it opens, and Nuzky says why.
    opened = r.s.run(SNAP)
    toasts = r.s.run(TOASTS)
    r.check('Nuzky starts on the project before the newer one and says why',
            opened['name'] == 'Old trip' and any(t.startswith('“From the future” was saved by a newer Nuzky, so “Old trip” opened instead.') for t in toasts),
            {'opened': opened, 'toasts': toasts})
    r.check('opening the project of 0.1.15 changes nothing and needs no backup',
            old.read_bytes() == old_bytes and not list(projects_dir(r).glob('*.bak')), sorted(p.name for p in projects_dir(r).iterdir()))
    r.s.call("window.__nuzky.store.getState().edit({type: 'renameProject', name: 'Old trip, edited'})")
    saved = wait(lambda: (p := json.loads(old.read_text()))['name'] == 'Old trip, edited' and p, 10)
    before = dict(json.loads(old_bytes), name='Old trip, edited')
    r.check('an edit saves it in format 1 as it was, with the Nuzky that saved it',
            saved and saved['version'] == 1 and saved.pop('savedBy', None) and saved == before,
            saved and {k: saved.get(k) for k in ('version', 'savedBy')})

    # A settings file that is not valid is kept aside, with a message, and starts anew.
    styles = r.s.call('window.__nuzky.api.captionStyles().then(JSON.stringify)')
    aside = list((r.work / 'data/nuzky').glob('caption-styles.json.unreadable-*'))
    said = wait(lambda: next((t for t in r.s.run(TOASTS) if t.startswith('Your caption styles could not be read.')), None), 5)
    r.check('a damaged caption styles file is kept aside and Nuzky says where',
            styles['ok'] and json.loads(styles['value']) == [] and len(aside) == 1 and aside[0].read_text() == '{damaged'
            and said and aside[0].name in said, {'styles': styles, 'aside': [p.name for p in aside], 'said': said})

    r.s.run("window.__nuzky.store.setState({view: 'home'})")
    r.s.run("window.__nuzky.openProject({path: arguments[0], name: 'From the future'})", str(newer))
    dialog = wait(lambda: r.s.run(DIALOG), 10)
    time.sleep(0.6)
    r.check('opening it says why it does not open to edit and offers to look at it or edit a copy',
            dialog and dialog['title'] == 'Open “From the future” to look at?'
            and dialog['text'].startswith('“From the future” was saved by Nuzky 9.0.0 with things this Nuzky')
            and 'A copy leaves those things out.' in dialog['text'], dialog)
    r.shot('newer-dialog')

    r.s.run(CLICK, 'Open to look at', 'dialog[aria-labelledby=newer-title]')
    looked = wait(lambda: (s := r.s.run(SNAP))['name'] == 'From the future' and s, 15)
    r.check('Open to look at opens it read-only', looked and looked['readOnly'], looked)
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    status = wait(lambda: (r.s.run(STATUS) or '').strip(), 5)
    r.check('the top bar says it is read-only with a way to edit a copy', status == 'Read-onlyEdit a copy', status)
    # The closed dialog's copy fades out for 230 ms (src/lib/exit.ts).
    wait(lambda: not r.s.run("return !!document.querySelector('.exit-ghost')"), 2)
    r.shot('read-only')
    r.s.call("window.__nuzky.store.getState().edit({type: 'renameProject', name: 'Changed'})")
    refused = wait(lambda: any(t.startswith('This project is open to look at only.') for t in r.s.run(TOASTS)), 5)
    time.sleep(1.5)
    r.check('an edit is refused, says why, and the file stays as it was',
            refused and r.s.run(SNAP)['name'] == 'From the future' and newer.read_bytes() == newer_bytes and newer.stat().st_mtime == newer_mtime,
            r.s.run(TOASTS))
    r.check('no backup is made of a project this Nuzky does not save', not list(projects_dir(r).glob('future.nuzky.v*')))

    r.s.run(CLICK, 'Edit a copy', 'header')
    copy = wait(lambda: (s := r.s.run(SNAP))['name'] == 'From the future copy' and s, 15)
    r.check('Edit a copy opens a copy to edit, and the read-only notice goes',
            copy and not copy['readOnly'] and not any(t.startswith('This project is open to look at only.') for t in r.s.run(TOASTS)),
            {'copy': copy, 'toasts': r.s.run(TOASTS)})
    r.s.call("window.__nuzky.store.getState().edit({type: 'renameProject', name: 'My copy'})")
    copied = wait(lambda: (p := json.loads(open(copy['path']).read()))['name'] == 'My copy' and p, 10) if copy else None
    r.check('the copy saves, without what this Nuzky does not know, and the original stays',
            copied and 'glow' not in copied['tracks'][0]['clips'][0]['content'] and newer.read_bytes() == newer_bytes,
            copied and copied['tracks'][0]['clips'][0]['content'].keys())
    r.shot('copy')
