"""What's new. Once Nuzky starts as a newer version than the profile ran before, the foot of the home sidebar says What's
new beside the version until it is opened. The dialog lists every released version beside its notes, newest first, opens
on this one, marks the versions since the one run before New, moves with the arrow keys, Home and End, folds the fixes,
keeps the keys from the screens under it and closes with Esc, Done or a click beside it, giving the keyboard back. The
updates menu, the launcher and Settings › General open it too; a new profile is shown nothing, and a profile used before
whose last version is unknown is shown this version's notes."""
import re, time

from e2e.actions import ROWS, open_launcher, search
from e2e.harness import ROOT, flow, press, wait
from e2e.home import resize
from e2e.updates import CHOOSE, LOADED, MENU, OPEN_MENU, RELOAD, VIEW, serve_releases

BUTTON = """const b = document.querySelector('[data-whats-new-button]');
return b && {text: b.textContent, color: getComputedStyle(b).color, row: document.querySelector('[data-version]')?.textContent ?? null,
             apart: b.getBoundingClientRect().left >= [...document.querySelector('[data-version]').querySelectorAll('span')]
               .reduce((right, s) => Math.max(right, s.getBoundingClientRect().left + s.scrollWidth), 0)};"""
DIALOG = """const d = document.querySelector('[role=dialog][data-whats-new]');
if (!d) return null;
const options = [...d.querySelectorAll('[role=option]')], r = d.getBoundingClientRect(), done = [...d.querySelectorAll('button')].find((b) => b.textContent === 'Done');
const fixes = d.querySelector('[aria-expanded]'), a = document.activeElement;
return {title: d.querySelector('h2').textContent, date: d.querySelector('h2 + p')?.textContent ?? null,
        versions: options.map((o) => o.dataset.notes), fresh: options.filter((o) => o.textContent.endsWith('New')).map((o) => o.dataset.notes),
        chosen: options.find((o) => o.getAttribute('aria-selected') === 'true')?.dataset.notes,
        focused: a?.dataset.notes ?? (a?.getAttribute('aria-label') || a?.textContent || a?.tagName), inDialog: d.contains(a),
        features: [...d.querySelectorAll('h3')].map((h) => h.textContent), items: d.querySelector('[tabindex="0"][aria-label] > div')?.children.length,
        fixes: fixes && {text: fixes.textContent, open: fixes.getAttribute('aria-expanded') === 'true', items: d.querySelectorAll('ul li').length},
        inside: r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight,
        done: !!done && done.getBoundingClientRect().bottom <= r.bottom};"""
SAVED = "return JSON.parse(localStorage.getItem('nuzky.whatsNew'))"
FIXES_SHOWN = """const d = document.querySelector('[data-whats-new]'), box = d.querySelector('[tabindex="0"][aria-label]').getBoundingClientRect();
const fixes = d.querySelector('[aria-expanded]').parentElement.getBoundingClientRect();
return (fixes.top >= box.top - 1 && fixes.bottom <= box.bottom + 1) || Math.abs(fixes.top - box.top - 4) <= 1;"""
FOCUSED_ROW = "return document.activeElement === document.querySelector('[data-version]')"
VERSION = 'return window.__nuzky.updates.getState().version'
CHECKED_BY = ("localStorage.removeItem('nuzky.whatsNew');"
              "localStorage.setItem('nuzky.updates', JSON.stringify({auto: false, checkedAt: 0, latest: null, canInstall: false, by: arguments[0]}));")


def order(version):
    core, _, pre = version.partition('-')
    return [int(n) for n in core.split('.')], pre == '', pre


def notes():
    """Each version with notes, newest first, with its features' names, its number of items and of fixes."""
    found = {}
    for path in (ROOT / 'src/whats-new').glob('*.md'):
        added, _, fixes = path.read_text().partition('## Fixes')
        found[path.stem] = {'features': re.findall(r'^- \*\*([^*]+)\.\*\*', added, re.M), 'items': len(re.findall(r'^- ', added, re.M)),
                            'fixes': len(re.findall(r'^- ', fixes, re.M))}
    return {v: found[v] for v in sorted(found, key=order, reverse=True)}


def after(versions, since, version):
    return [v for v in versions if order(since) < order(v) <= order(version)]


def reload(r, script='', *args):
    r.s.run(script + RELOAD, *args)
    wait(lambda: r.s.run(LOADED, retries=3), 30)
    wait(lambda: r.s.run("return !!document.querySelector('[data-version]')", retries=3), 10)


def dialog(r):
    return r.s.run(DIALOG)


def closed(r):
    return wait(lambda: not r.s.run("return !!document.querySelector('[role=dialog][data-whats-new]')"), 3)


@flow('whats-new', "after an update the sidebar foot says What's new until it is opened; the dialog shows every version's "
      'notes and marks the new ones; the menu, the launcher and Settings open it too', before=serve_releases, home=True)
def whats_new(r):
    resize(r, 1440, 900)
    version = r.s.run(VERSION)
    released = notes()
    versions = list(released)
    r.check('a new profile is shown nothing new, and Nuzky keeps the version it ran',
            not r.s.run(BUTTON) and r.s.run(SAVED) == {'ran': version, 'since': None}, (r.s.run(BUTTON), r.s.run(SAVED)))

    reload(r, CHECKED_BY, '0.1.15-alpha')
    button = wait(lambda: r.s.run(BUTTON), 5)
    r.check("after an update from 0.1.15-alpha, named by the last update check, the sidebar foot says What's new at the right "
            'of the version, in accent, clear of it',
            button and button['text'] == "What's new" and button['row'] == f'Nuzky {version}' and button['color'] == 'rgb(41, 151, 255)'
            and button['apart'], button)
    r.shot('row')
    reload(r)
    r.check('it stays at the next start until it is opened', wait(lambda: r.s.run(BUTTON), 5), r.s.run(SAVED))

    r.s.run("const b = document.querySelector('[data-whats-new-button]'); b.focus(); b.click();")
    d = wait(lambda: (d := dialog(r)) and d['focused'] == version and d, 5)
    r.check("it opens What's new on this version, with the keyboard on it in the list of every version with notes, newest first",
            d and d['title'] == f"What's new in Nuzky {version}" and d['chosen'] == version and d['versions'] == versions and d['date'], d)
    r.check('the versions since 0.1.15-alpha say New', d and d['fresh'] == after(versions, '0.1.15-alpha', version), d)
    count = released[version]['fixes']
    r.check('each feature shows its name, and the fixes are folded with how many',
            d and d['features'] == released[version]['features']
            and d['fixes'] == ({'text': f'Fixes{count}', 'open': False, 'items': 0} if count else None), d)
    r.check('the dialog fits the window, its Done in view', d and d['inside'] and d['done'], d)
    time.sleep(0.4)
    r.shot('dialog')
    r.check("the sidebar foot's What's new is gone once it opened", not r.s.run(BUTTON) and r.s.run(SAVED) == {'ran': version, 'since': None}, r.s.run(SAVED))

    press('a')
    press('Down')
    d = wait(lambda: (d := dialog(r)) and d['chosen'] == versions[1] and d, 3)
    r.check('a letter typed stays in the dialog, and ↓ shows the version before, keeping the keyboard on it and the New marks',
            d and d['inDialog'] and d['title'] == f"What's new in Nuzky {versions[1]}" and d['focused'] == versions[1]
            and d['fresh'] == after(versions, '0.1.15-alpha', version) and d['features'] == released[versions[1]]['features'], d)
    time.sleep(0.3)
    r.shot('older-version')
    press('End')
    d = wait(lambda: (d := dialog(r)) and d['chosen'] == '0.1.1-alpha' and d, 3)
    r.check('End shows the first version with notes', d and d['features'][0] == 'AI editing on Windows', d)
    r.s.run("document.querySelector('[data-notes=\"0.1.10-alpha\"]').click()")
    d = wait(lambda: (d := dialog(r)) and d['chosen'] == '0.1.10-alpha' and d, 3)
    r.check('a click shows that version; 0.1.10-alpha, which grouped its features, lists every one',
            d and d['features'] == released['0.1.10-alpha']['features'] and d['items'] == released['0.1.10-alpha']['items'] == 21, d)
    press('Home')
    d = wait(lambda: (d := dialog(r)) and d['chosen'] == version and d, 3)
    r.check('Home goes back to this version', d and d['focused'] == version, d)

    press('Tab')
    d = wait(lambda: (d := dialog(r)) and d['focused'] == f"What's new in Nuzky {version}" and d, 3)
    r.check('Tab moves the keyboard to the notes, which scroll', d, dialog(r))
    if count:
        press('Tab')
        press('Return')
        d = wait(lambda: (d := dialog(r)) and d['fixes']['open'] and d, 3)
        shown = wait(lambda: r.s.run(FIXES_SHOWN), 3)
        r.check('Tab then Enter on Fixes unfolds them and scrolls them into view', d and d['fixes']['items'] == count and shown, d)
        time.sleep(0.3)
        r.shot('fixes')
    press('Escape')
    r.check('Esc closes it and the keyboard goes to the version row', closed(r) and wait(lambda: r.s.run(FOCUSED_ROW), 3))
    reload(r)
    r.check("What's new does not come back at the next start", not r.s.run(BUTTON) and r.s.run(SAVED) == {'ran': version, 'since': None}, r.s.run(SAVED))

    r.s.run(OPEN_MENU)
    menu = wait(lambda: r.s.run(MENU), 3)
    r.check("the version row's menu offers What's new in this version… before the update check",
            menu and [i['label'] for i in menu] == ["What's new in this version…", 'Check for updates', 'Update settings…'], menu)
    r.s.run(CHOOSE, "What's new in this version…")
    d = wait(lambda: dialog(r), 5)
    r.check('it opens on this version with nothing New', d and d['chosen'] == version and d['fresh'] == [], d)
    r.s.run("document.querySelector('[data-scrim]').dispatchEvent(new PointerEvent('pointerdown', {bubbles: true}))")
    r.check('a click beside the dialog closes it', closed(r))

    reload(r, "localStorage.setItem('nuzky.whatsNew', JSON.stringify({ran: arguments[0], since: null}));", versions[1])
    r.check("after another update What's new shows again", wait(lambda: r.s.run(BUTTON), 5), r.s.run(SAVED))
    resize(r, 1024, 640)
    r.s.run("document.querySelector('[data-whats-new-button]').click()")
    d = wait(lambda: dialog(r), 5)
    r.check('at 1024 x 640 it fits the window with Done in view, and only this version is New',
            d and d['inside'] and d['done'] and d['fresh'] == [version], d)
    time.sleep(0.4)
    r.shot('dialog-1024')
    r.s.run("[...document.querySelectorAll('[data-whats-new] button')].find((b) => b.textContent === 'Done').click()")
    r.check('Done closes it', closed(r))
    resize(r, 1440, 900)

    reload(r, "localStorage.removeItem('nuzky.whatsNew'); localStorage.removeItem('nuzky.updates');")
    button = wait(lambda: r.s.run(BUTTON), 5)
    r.s.run("document.querySelector('[data-whats-new-button]').click()")
    d = wait(lambda: dialog(r), 5)
    r.check('a profile used before whose last version is unknown is shown this version as New', button and d and d['fresh'] == [version], (button, d))
    press('Escape')
    closed(r)

    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    wait(lambda: r.s.run(VIEW) == 'editor' and r.s.run('return !!document.querySelector("header")'), 5)
    open_launcher(r)
    search(r, 'novinky')
    rows = r.s.run(ROWS)
    r.check("the launcher finds What's new by a Czech word", rows and rows[0]['text'].startswith("What's new") and not rows[0]['disabled'], rows)
    press('Return')
    d = wait(lambda: dialog(r), 5)
    r.check('Enter opens it over the editor', d and d['chosen'] == version, d)
    r.key('k', ctrlKey=True)
    time.sleep(0.3)
    d = dialog(r)
    r.check('Ctrl+K in the dialog leaves the launcher shut and the keyboard in the dialog',
            d and d['inDialog'] and not r.s.run('return window.__nuzky.store.getState().launcherOpen'), d)
    press('Escape')
    closed(r)

    r.s.run("window.__nuzky.openSettings('general')")
    wait(lambda: r.s.run("return !!document.querySelector('[role=dialog][data-settings]')"), 5)
    clicked = r.s.run("""const b = [...document.querySelectorAll('[data-settings] button')].find((b) => b.textContent === "What's new in this version…");
                         if (!b) return false; b.click(); return true;""")
    d = wait(lambda: dialog(r), 5)
    r.check("Settings › General's What's new in this version… closes Settings and opens it",
            clicked and d and not r.s.run("return !!document.querySelector('[role=dialog][data-settings]')"), (clicked, d))
    press('Escape')
    closed(r)
    r.check('no error on the way', not [t for t in r.s.run('return window.__nuzky.store.getState().toasts') if t['kind'] == 'error'])
