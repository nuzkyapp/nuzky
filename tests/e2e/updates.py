"""Update checks and installing. The foot of the home sidebar says when a newer Nuzky was released, from a latest.json
served here in place of GitHub's. The automatic check runs 10 s after start and at most once a day, also across launches,
says nothing when it fails and can be turned off; Check for updates always answers in a toast. Update downloads the
package latest.json names, signed here with a throwaway key, with its progress and a Stop, and keeps it; left alone
meanwhile, Nuzky then installs it and restarts, otherwise only when the user chooses Restart to update, which waits for
running work. This debug build
installs into a folder that stands in for the installed copy (NUZKY_UPDATE_INSTALL) and is never started again: the
flow reloads the page where a release would restart."""
import gzip, json, os, re, subprocess, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from e2e import diagnostics
from e2e.harness import FIXTURES, MACOS, ROOT, WINDOW, WINDOWS, Bridge, close_window, flow, leave_editor, press, wait, webdriver

# npm puts a .cmd beside the script on Windows, which runs no script by its first line.
TAURI = str(ROOT / 'node_modules/.bin' / ('tauri.cmd' if WINDOWS else 'tauri'))

ROW = """const b = document.querySelector('[data-version]');
return b && {text: b.textContent, focused: document.activeElement === b};"""
MENU = """const m = document.querySelector('[role=menu][aria-label=Updates]');
return m && [...m.querySelectorAll('[role^=menuitem]')].map((i) => ({label: i.textContent, checked: i.getAttribute('aria-checked')}));"""
FIRST_ITEM = """const i = document.querySelector('[role=menu][aria-label=Updates] [role^=menuitem]');
return i && {label: i.textContent, disabled: i.getAttribute('aria-disabled'), reason: i.title,
             active: i.parentElement.getAttribute('aria-activedescendant') === i.id};"""
CHOOSE = """const i = [...document.querySelectorAll('[role=menu][aria-label=Updates] [role^=menuitem]')]
  .find((i) => i.textContent.startsWith(arguments[0]));
if (!i) return false; i.click(); return true;"""
# A click without a pointer, as Enter or Space on the focused row sends it.
OPEN_MENU = "const b = document.querySelector('[data-version]'); b.focus(); b.click();"
OPEN_EDITOR_MENU = "const b = document.querySelector('[data-update-button]'); b.focus(); b.click();"
IN_MENU = "return !!document.activeElement?.closest('[role=menu][aria-label=Updates]')"
AUTO_SWITCH = """const b = document.querySelector('[role=dialog][data-settings] [data-setting=auto-update] [role=switch]');
return b && {on: b.getAttribute('aria-checked') === 'true', focused: document.activeElement === b};"""
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => ({kind: t.kind, text: t.text}));"
CHOICES = """return window.__nuzky.store.getState().toasts.map((t) => ({kind: t.kind, text: t.text,
  choices: [t.secondary?.label, t.action?.label].filter(Boolean)}));"""
# A click focuses the button it lands on, as WebKitGTK does for a person's click.
TOAST_BUTTON = """const b = [...document.querySelectorAll('[data-toast] button')].find((b) => b.textContent === arguments[0]);
if (!b) return false; b.focus(); b.click(); return true;"""
# `shown`: the texts drawn larger than the 1 px of one kept only for screen readers.
PROGRESS = """const p = document.querySelector('[data-update-progress]');
return p && {text: p.textContent, stop: p.querySelector('button')?.textContent ?? null, width: p.getBoundingClientRect().width,
             stopFocused: document.activeElement === p.querySelector('button'),
             shown: [...p.querySelectorAll('span, button')].filter((e) => !e.children.length && e.getBoundingClientRect().width > 1).map((e) => e.textContent)};"""
INSTALL = 'return window.__nuzky.updates.getState().install'
RELOAD = "window.__oldPage = true; location.reload()"
EDITOR_BUTTON = """const b = document.querySelector('[data-update-button]');
return b && {label: b.getAttribute('aria-label') ?? b.innerText.trim(), text: b.innerText.trim(), focused: document.activeElement === b,
             disabled: b.getAttribute('aria-disabled') === 'true', width: Math.round(b.getBoundingClientRect().width),
             fill: getComputedStyle(b).backgroundColor};"""
AVAILABLE = 'Nuzky 99.0.0 is available.'
# Why Restart to update waits, in the top bar: a status, not a disabled button.
WAITING = """const w = document.querySelector('[data-update-waiting]');
return w && {tag: w.tagName, role: w.getAttribute('role'), text: w.textContent, title: w.title, color: getComputedStyle(w).color,
             opacity: getComputedStyle(w).opacity, width: Math.round(w.getBoundingClientRect().width),
             shown: [...w.querySelectorAll('span')].filter((e) => e.getBoundingClientRect().width > 1).map((e) => e.textContent)};"""
MUTED = 'rgb(161, 161, 169)'
# Where the top bar's update control, the project's name, its save state and an AI run capsule are, left to right.
HEADER = """const h = document.querySelector('header'), x = (e) => e && [Math.round(e.getBoundingClientRect().left), Math.round(e.getBoundingClientRect().right)];
const statuses = [...h.querySelectorAll('[role=status]')];
return {update: x(h.querySelector('[data-update-button], [data-update-waiting], [data-update-progress]')),
        name: x(h.querySelector(':scope > div:nth-child(2) > div')?.firstElementChild),
        saved: x(statuses.find((s) => /^(Saved|Saving)/.test(s.textContent.trim()))),
        run: x(h.querySelector('[data-spot=run-bar]'))};"""
# The sidebar row's text, percentage and Stop as drawn: hidden or covered, the percentage is not what a point on it hits.
ROW_PROGRESS = """const b = document.querySelector('[data-version]'), stop = b.parentElement.querySelector('button:not([data-version])');
const pct = [...b.querySelectorAll('span')].find((s) => !s.children.length && /^\\d+%$/.test(s.textContent)), label = pct?.parentElement;
if (!pct || !stop) return null;
const p = pct.getBoundingClientRect(), s = stop.getBoundingClientRect();
const at = (r) => document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
return {text: label.textContent, cut: label.scrollWidth > label.clientWidth, focused: document.activeElement === b, percentShown: at(p) === pct,
        stopShown: getComputedStyle(stop).opacity === '1' && at(s)?.closest('button') === stop, apart: p.right <= s.left};"""
ROW_LINES = """const b = document.querySelector('[data-version]');
return b && [...b.querySelectorAll('span')].filter((s) => !s.children.length).map((s) => ({text: s.textContent, cut: s.scrollWidth > s.clientWidth}));"""
BUG_TEXT = "const t = document.getElementById('bug-report-text'); return t && t.closest('dialog')?.open ? t.value : null"
REVISION = 'return window.__nuzky.store.getState().snap.revision'

# What the toasts show and the order Tab reaches their buttons in.
SHOWN = """return [...document.querySelectorAll('[data-toast]')].map((t) => ({text: t.querySelector('span').textContent,
  buttons: [...t.querySelectorAll('button')].map((b) => b.getAttribute('aria-label') ?? b.textContent)}));"""
NAME = 'return window.__nuzky.store.getState().snap.project.name'
RENAME = "window.__nuzky.store.getState().edit({type: 'renameProject', name: arguments[0]})"
VIEW = 'return window.__nuzky.store.getState().view'
DRAFT = 'return window.__nuzky.agent.getState().draft'
OPEN_DOWNLOAD = "Download from GitHub…"
LOADED = "return !window.__oldPage && !!window.__nuzky?.store.getState().snap"
RELEASE_PAGE = 'https://github.com/nuzkyapp/nuzky/releases/latest'
# The keys of the release pipeline's latest.json, and the one a build without a bundle looks for on Linux.
RELEASE_KEYS = ['darwin-aarch64-app', 'darwin-aarch64', 'windows-x86_64-nsis', 'windows-x86_64', 'linux-x86_64-appimage', 'linux-x86_64-rpm',
                'linux-x86_64-deb']
UNBUNDLED_KEY = 'linux-x86_64'
CHUNK = 64 * 1024


class Server:
    """latest.json as the release would serve it, counting the requests, and the package it names."""
    def __init__(self):
        self.status, self.body, self.requests, self.gzip, self.delay = 200, b'', 0, False, 0
        self.package, self.package_status, self.pace, self.sent, self.package_requests = b'', 200, 0, 0, 0
        # The latest.json of each earlier version's own release, by version.
        self.earlier, self.earlier_requests = {}, []
        server = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path == '/package':
                    return server.send_package(self)
                if version := re.fullmatch(r'/v(.+)/latest\.json', self.path):
                    server.earlier_requests.append(version[1])
                    body = server.earlier.get(version[1])
                    self.send_response(200 if body else 404)
                    self.send_header('Content-Length', str(len(body or b'')))
                    self.end_headers()
                    self.wfile.write(body or b'')
                    return
                server.requests += 1
                time.sleep(server.delay)
                self.send_response(server.status)
                self.send_header('Content-Type', 'application/json')
                if server.gzip:
                    self.send_header('Content-Encoding', 'gzip')
                self.send_header('Content-Length', str(len(server.body)))
                self.end_headers()
                self.wfile.write(server.body)

            def log_message(self, *args):
                pass

        self.http = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        threading.Thread(target=self.http.serve_forever, daemon=True).start()
        self.root = f'http://127.0.0.1:{self.http.server_port}'
        self.url = self.root + '/latest.json'

    def serve(self, version, status=200, pad=0, packed=False, signature='', keys=(), url=None):
        """`packed`: gzip, so a large file travels in a few kilobytes. `keys`: the installs a package is offered for,
        at `url`, by default this server."""
        self.status, self.gzip = status, packed
        file = {'version': version, 'pub_date': '2026-10-09T00:00:00Z'}
        if keys:
            file['platforms'] = {key: {'url': url or self.root + '/package', 'signature': signature} for key in keys}
        if pad:
            file['notes'] = 'x' * pad
        body = json.dumps(file).encode() if status == 200 else b'Not Found'
        self.body = gzip.compress(body) if packed else body

    def serve_earlier(self, version, signature, named=None):
        """The release of an earlier `version`, whose file names it, or `named`."""
        platforms = {key: {'url': self.root + '/package', 'signature': signature} for key in RELEASE_KEYS + [UNBUNDLED_KEY]}
        self.earlier[version] = json.dumps({'version': named or version, 'platforms': platforms}).encode()

    def send_package(self, handler):
        """In chunks `pace` seconds apart, so the download takes a moment; `sent` counts what the newest request got.
        A stopped download's request may still be writing when the next one starts."""
        self.package_requests += 1
        handler.send_response(self.package_status)
        handler.send_header('Content-Length', str(len(self.package) if self.package_status == 200 else 0))
        handler.end_headers()
        self.newest, self.sent = handler, 0
        try:
            for start in range(0, len(self.package) if self.package_status == 200 else 0, CHUNK):
                handler.wfile.write(self.package[start:start + CHUNK])
                handler.wfile.flush()
                if self.newest is handler:
                    self.sent += len(self.package[start:start + CHUNK])
                time.sleep(self.pace)
        except (BrokenPipeError, ConnectionResetError):
            pass


def sign(r, path, version):
    """Signs `path` as the release job does, with the flow's throwaway key; returns the signature for latest.json."""
    subprocess.run([TAURI, 'signer', 'sign', '-f', str(r.signing_key), '-p', '', '--app-version', version, str(path)],
                   check=True, capture_output=True)
    return path.with_name(path.name + '.sig').read_text()


def serve_releases(r):
    r.updates = Server()
    r.updates.serve('99.0.0')
    r.env.pop('NUZKY_NO_UPDATE_CHECK', None)
    r.env['NUZKY_UPDATE_URL'] = r.updates.url
    keys = r.work / 'update-key'
    keys.mkdir()
    r.signing_key = keys / 'test.key'
    subprocess.run([TAURI, 'signer', 'generate', '--ci', '-p', '', '-w', str(r.signing_key)], check=True, capture_output=True)
    r.env['NUZKY_UPDATE_PUBKEY'] = (keys / 'test.key.pub').read_text().strip()
    r.updates.package = os.urandom(3 * 1024 * 1024)
    (keys / 'package').write_bytes(r.updates.package)
    r.signature = sign(r, keys / 'package', '99.0.0')
    # A valid signature from the same key, of other bytes: what a swapped download would carry.
    (keys / 'other').write_bytes(r.updates.package[:-1] + b'x')
    r.other_signature = sign(r, keys / 'other', '99.0.0')
    r.opened = r.work / 'opened.txt'
    r.env['NUZKY_OPENED_URLS'] = str(r.opened)
    # Stands in for the installed copy; while it exists this copy can install.
    r.installed = r.work / 'installed-copy'
    r.installed.mkdir()
    r.env['NUZKY_UPDATE_INSTALL'] = str(r.installed)
    r.note = r.work / 'data/nuzky/update-note.json'


def row(r):
    return r.s.run(ROW) or {}


def toasts(r):
    return r.s.run(TOASTS)


def accent_fill(fill):
    """`accent` at 16 %, as rgba or as the oklab Tailwind writes it."""
    return fill in ('rgba(41, 151, 255, 0.16)', 'oklab(0.669028 -0.056345 -0.171775 / 0.16)')


def available_toasts(r):
    return [t for t in r.s.run(CHOICES) or [] if t['text'] == AVAILABLE]


def manual_check(r):
    """Check for updates from the row's menu; returns the toast it answered with. Earlier toasts go first, as
    an identical toast replaces the one before it."""
    r.s.run('window.__nuzky.store.setState({toasts: []})')
    r.s.run(OPEN_MENU)
    if not wait(lambda: r.s.run(MENU), 3) or not r.s.run(CHOOSE, 'Check for updates'):
        return None
    wait(lambda: toasts(r), 15)
    return (toasts(r) or [None])[-1]


@flow('updates', 'the home sidebar and the editor say when a newer version is out; checks run daily, quietly, and can be turned off',
      before=serve_releases, home=True)
def updates(r):
    server = r.updates
    try:
        version = r.s.run('return window.__nuzky.updates.getState().version')
        r.check('the sidebar foot names this version at start, before anything was asked',
                row(r).get('text') == f'Nuzky {version}' and server.requests == 0, (row(r), server.requests))

        r.check('about 10 s after start it finds the newer version and says so in the sidebar',
                wait(lambda: row(r).get('text') == 'Nuzky 99.0.0 is available', 20) and server.requests == 1, (row(r), server.requests))
        r.check('the automatic check shows no toast', toasts(r) == [], toasts(r))
        r.shot('update-available')

        r.s.run(OPEN_MENU)
        menu = wait(lambda: r.s.run(MENU), 3)
        r.check("its menu offers to update to it, what's new, a check and the update settings",
                menu == [{'label': 'Update to Nuzky 99.0.0', 'checked': None}, {'label': "What's new in Nuzky 99.0.0…", 'checked': None},
                         {'label': "What's new in this version…", 'checked': None}, {'label': 'Check for updates', 'checked': None},
                         {'label': 'Go back to an earlier version…', 'checked': None}, {'label': 'Update settings…', 'checked': None}], menu)
        r.check('opened from the keyboard, the menu has the focus', wait(lambda: r.s.run(IN_MENU), 3))
        # The menu fades in.
        time.sleep(0.5)
        r.shot('update-menu')
        r.key('Escape')
        r.check('Esc closes the menu and focus returns to the row', wait(lambda: not r.s.run(MENU) and row(r).get('focused'), 3), row(r))

        webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
        if wait(lambda: r.s.run('return window.innerWidth') == 1024, 5):
            r.check('in a 1024 x 640 window the notice still sits at the foot of the sidebar, in full',
                    r.s.run("""const b = document.querySelector('[data-version]').getBoundingClientRect();
                               const list = document.querySelector('[data-sidebar-list]').getBoundingClientRect();
                               return b.bottom <= window.innerHeight - 6 && b.top >= list.bottom && b.width > 180;"""))
            r.shot('update-available-small')
        webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
        wait(lambda: r.s.run('return window.innerWidth') == WINDOW[0], 5)

        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        button = wait(lambda: (b := r.s.run(EDITOR_BUTTON)) and b['width'] > 100 and b, 5) or r.s.run(EDITOR_BUTTON)
        r.check('in the editor an accent capsule next to Projects says Update available, naming the version to screen readers',
                button and button['label'] == 'Update available: Nuzky 99.0.0' and button['text'] == 'Update available'
                and accent_fill(button['fill']) and button['width'] > 100 and not button['focused'], button)
        r.check('and a toast offers the update once the editor shows',
                wait(lambda: available_toasts(r) == [{'kind': 'info', 'text': AVAILABLE, 'choices': ['Update']}], 3), r.s.run(CHOICES))
        r.shot('editor-update')
        r.s.run("const b = document.querySelector('[data-update-button]'); b.focus(); b.click();")
        menu = wait(lambda: r.s.run(MENU), 3)
        r.check('the capsule opens the same menu, with the focus in it',
                (menu or [{}])[0].get('label') == 'Update to Nuzky 99.0.0' and wait(lambda: r.s.run(IN_MENU), 3), menu)
        r.shot('editor-update-menu')
        r.key('Escape')
        r.check('Esc closes it and focus returns to the capsule', wait(lambda: not r.s.run(MENU) and (r.s.run(EDITOR_BUTTON) or {}).get('focused'), 3))
        webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
        if wait(lambda: r.s.run('return window.innerWidth') == 1024, 5):
            button = wait(lambda: (b := r.s.run(EDITOR_BUTTON)) and b['text'] == 'Update' and b, 3) or r.s.run(EDITOR_BUTTON)
            header = r.s.run(HEADER)
            r.check('in a 1024 px window the capsule says only Update and leaves the project name clear',
                    button and button['text'] == 'Update' and accent_fill(button['fill']) and header['update'][1] <= header['name'][0], (button, header))
            r.shot('editor-update-small')
        webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
        wait(lambda: r.s.run('return window.innerWidth') == WINDOW[0], 5)
        r.s.run("window.__nuzky.store.setState({view: 'home', toasts: []})")
        time.sleep(0.5)
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        time.sleep(1)
        r.check('back in the editor in the same launch, the toast does not come again, only the capsule stays',
                available_toasts(r) == [] and r.s.run(EDITOR_BUTTON), (r.s.run(CHOICES), r.s.run(EDITOR_BUTTON)))
        r.s.run("window.__nuzky.store.setState({view: 'home'})")

        server.serve('99.1.0-alpha.12')
        manual_check(r)
        r.check('a long pre-release version shows whole in the card',
                wait(lambda: r.s.run(ROW_LINES), 5) == [{'text': 'Nuzky 99.1.0-alpha.12 is available', 'cut': False}],
                r.s.run(ROW_LINES))
        r.shot('update-available-long')

        server.serve(version)
        answer = manual_check(r)
        r.check('Check for updates answers that this is the latest version, and the notice goes',
                answer == {'kind': 'success', 'text': f'Nuzky {version} is the latest version.'}
                and row(r).get('text') == f'Nuzky {version}' and server.requests == 3, (answer, row(r), server.requests))
        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        r.check('and the editor shows no button', wait(lambda: r.s.run("return !document.querySelector('[data-update-button]') && !!document.querySelector('header')"), 3))
        r.s.run("window.__nuzky.store.setState({view: 'home'})")

        server.serve(version, status=404)
        answer = manual_check(r)
        r.check('when the release cannot be read, Check for updates says so and what to try',
                answer == {'kind': 'error', 'text': "Couldn't check for updates. Check your internet connection or try again later."}
                and row(r).get('text') == f'Nuzky {version}', (answer, row(r)))

        server.serve('99.0.0', pad=70_000)
        answer = manual_check(r)
        r.check('a file larger than latest.json can be is not read, even when it names a newer version',
                (answer or {}).get('kind') == 'error' and row(r).get('text') == f'Nuzky {version}', (answer, row(r)))
        server.serve('99.0.0', pad=20_000_000, packed=True)
        answer = manual_check(r)
        r.check('nor is one that arrives small and unpacks large',
                len(server.body) < 65_536 and (answer or {}).get('kind') == 'error' and row(r).get('text') == f'Nuzky {version}',
                (len(server.body), answer, row(r)))
        # The menu fades out over the toast.
        r.shot('check-failed')

        server.serve('99.0.0')
        asked = server.requests
        r.s.run(RELOAD)
        wait(lambda: r.s.run(LOADED, retries=3), 30)
        time.sleep(13)
        r.check('after a restart within a day it does not ask again', server.requests == asked and row(r).get('text') == f'Nuzky {version}',
                (server.requests, asked, row(r)))

        r.s.run(OPEN_MENU)
        wait(lambda: r.s.run(IN_MENU), 3)
        r.key('End')
        r.key('Enter')
        r.check('chosen from the keyboard, Update settings… opens Settings › General with the keyboard on Check automatically, which is on',
                wait(lambda: r.s.run(AUTO_SWITCH) == {'on': True, 'focused': True}, 5), r.s.run(AUTO_SWITCH))
        r.shot('update-settings')
        press('space')
        r.check('Space turns it off', wait(lambda: r.s.run('return window.__nuzky.updates.getState().auto') is False
                                            and (r.s.run(AUTO_SWITCH) or {}).get('on') is False, 3), r.s.run(AUTO_SWITCH))
        r.key('Escape')
        r.check('Esc closes Settings', wait(lambda: not r.s.run(AUTO_SWITCH), 3))
        # A day passes.
        r.s.run("const s = JSON.parse(localStorage.getItem('nuzky.updates')); s.checkedAt = Date.now() - 25 * 3600e3;"
                "localStorage.setItem('nuzky.updates', JSON.stringify(s));" + RELOAD)
        wait(lambda: r.s.run(LOADED, retries=3), 30)
        time.sleep(13)
        r.check('turned off, it does not ask even a day later', server.requests == asked, (server.requests, asked))

        r.s.run(OPEN_MENU)
        wait(lambda: r.s.run(MENU), 3)
        r.s.run(CHOOSE, 'Update settings…')
        wait(lambda: r.s.run(AUTO_SWITCH), 5)
        r.s.run("document.querySelector('[data-setting=auto-update] [role=switch]').click()")
        r.key('Escape')
        r.check('turned on again a day after the last check, it asks at once and finds the newer version',
                wait(lambda: row(r).get('text') == 'Nuzky 99.0.0 is available', 15) and server.requests == asked + 1 and toasts(r) == [],
                (row(r), server.requests, toasts(r)))
        # Another day passes, on a slow connection; Check for updates is chosen while the automatic check runs.
        asked, server.delay = server.requests, 3
        r.s.run("const s = JSON.parse(localStorage.getItem('nuzky.updates')); s.checkedAt = Date.now() - 25 * 3600e3;"
                "localStorage.setItem('nuzky.updates', JSON.stringify(s));" + RELOAD)
        wait(lambda: r.s.run(LOADED, retries=3), 30)
        wait(lambda: server.requests == asked + 1, 15)
        r.s.call('window.__nuzky.checkForUpdates(true)')
        r.check('Check for updates during the automatic check answers once it is done, without asking twice',
                wait(lambda: toasts(r), 10) and toasts(r)[-1] == {'kind': 'info', 'text': 'Nuzky 99.0.0 is available.'}
                and server.requests == asked + 1, (toasts(r), server.requests, asked))
        server.delay = 0
        r.check('nothing went wrong on the way', [t for t in toasts(r) if t['kind'] == 'error'] == [], toasts(r))
        r.check('its toast offers to update', (r.s.run(CHOICES) or [{}])[-1].get('choices') == ['Update'], r.s.run(CHOICES))
        install(r, server, version)
    finally:
        server.http.shutdown()


def opened(r):
    return r.opened.read_text().splitlines() if r.opened.exists() else []


def choices_after(r, start):
    """Runs `start` with no toasts shown and returns the toast it ended with, with its choices."""
    r.s.run('window.__nuzky.store.setState({toasts: []})')
    start()
    wait(lambda: r.s.run(CHOICES), 30)
    return (r.s.run(CHOICES) or [None])[-1]


def from_row(r, item):
    """Chooses the menu item starting with `item` from the sidebar foot's menu."""
    r.s.run(OPEN_MENU)
    wait(lambda: r.s.run(MENU), 3)
    return r.s.run(CHOOSE, item)


def offered(r):
    """Check for updates, as the user would after a failure that changed what is offered."""
    r.s.run(OPEN_MENU if r.s.run(VIEW) == 'home' else OPEN_EDITOR_MENU)
    wait(lambda: r.s.run(MENU), 3)
    return choices_after(r, lambda: r.s.run(CHOOSE, 'Check for updates'))


def editor(r):
    r.s.run("window.__nuzky.store.setState({view: 'editor'})")
    wait(lambda: r.s.run('return !!document.querySelector("header")'), 5)


def home(r):
    r.s.run("window.__nuzky.store.setState({view: 'home'})")
    wait(lambda: r.s.run('return !!document.querySelector("[data-version]")'), 5)


def start_export(r):
    started = r.s.call('window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], arguments[3])',
                       str(r.work / 'long.mp4'), {'resolution': 720, 'fps': 30, 'quality': 'small'}, r.state()['epoch'], True)
    wait(lambda: r.s.run("return window.__nuzky.store.getState().jobs[arguments[0]]?.status", started.get('value')) == 'running', 10)
    return started['value']


def stop_export(r, job):
    r.s.call('window.__nuzky.api.cancelJob(arguments[0])', job)
    wait(lambda: r.s.run("return window.__nuzky.store.getState().jobs[arguments[0]]?.status", job) != 'running', 15)


def ready_toast(r):
    return next((t for t in r.s.run(SHOWN) or [] if t['text'].startswith('Nuzky 99.0.0 is ready.')), None)


def install(r, server, version):
    """The release now carries signed packages, as the release job makes them."""
    keys = RELEASE_KEYS + [UNBUNDLED_KEY]
    server.serve('99.0.0', signature=r.signature, keys=keys)

    # A copy that cannot replace itself, such as a build from source, gets the installers on GitHub as before.
    r.installed.rmdir()
    answer = offered(r)
    r.s.run(OPEN_MENU)
    menu = wait(lambda: r.s.run(MENU), 3)
    r.check('a copy that cannot install itself is offered the download from GitHub, in the toast and first in the menu',
            answer == {'kind': 'info', 'text': 'Nuzky 99.0.0 is available.', 'choices': [OPEN_DOWNLOAD]}
            and (menu or [{}])[0].get('label') == 'Download Nuzky 99.0.0…', (answer, menu))
    r.shot('cannot-install')
    r.s.run(CHOOSE, 'Download Nuzky')
    r.check('which opens the release page and downloads nothing', wait(lambda: opened(r) == [RELEASE_PAGE], 5) and server.package_requests == 0,
            (opened(r), server.package_requests))
    r.installed.mkdir()
    answer = offered(r)
    r.check('a copy that can install itself is offered Update', (answer or {}).get('choices') == ['Update'], answer)

    # latest.json can name any address; only GitHub's release downloads are fetched (the debug build also takes 127.0.0.1).
    server.serve('99.0.0', signature=r.signature, keys=keys, url=f'http://localhost:{server.http.server_port}/package')
    answer = choices_after(r, lambda: from_row(r, 'Update'))
    r.check('a package that is not on the release downloads is refused before anything downloads, and GitHub is offered',
            answer == {'kind': 'error', 'text': "The update isn't on Nuzky's GitHub releases, so it wasn't downloaded. Download the new version from GitHub instead.",
                       'choices': [OPEN_DOWNLOAD]} and server.package_requests == 0, (answer, server.package_requests))
    r.s.run(OPEN_MENU)
    r.check('and the menu then offers the download from GitHub first', ((wait(lambda: r.s.run(MENU), 3) or [{}])[0]).get('label') == 'Download Nuzky 99.0.0…')
    r.key('Escape')

    server.serve('99.0.0', signature=r.other_signature, keys=keys)
    offered(r)
    answer = choices_after(r, lambda: from_row(r, 'Update'))
    r.check("a download whose signature doesn't match is not installed; the toast says the copy is unchanged and offers a bug report, not GitHub",
            answer == {'kind': 'error', 'text': "The update's signature doesn't match, so Nuzky didn't install it. Your copy is unchanged.",
                       'choices': ['Report a bug…']} and row(r).get('text') == 'Nuzky 99.0.0 is available', (answer, row(r)))
    r.shot('update-bad-signature')
    r.s.run(TOAST_BUTTON, 'Report a bug…')
    r.check('its Report a bug… opens the bug report', wait(lambda: r.s.run(BUG_TEXT) is not None, 5) and opened(r) == [RELEASE_PAGE], opened(r))
    r.s.run("document.getElementById('bug-report-text').focus()")
    r.key('Escape')
    wait(lambda: r.s.run(BUG_TEXT) is None, 3)
    r.s.call(RENAME, 'After the update failed')
    r.check('and the app keeps working', wait(lambda: r.s.run(NAME) == 'After the update failed', 5), r.s.run(NAME))

    # The download from the editor, with its Stop.
    server.serve('99.0.0', signature=r.signature, keys=keys)
    offered(r)
    editor(r)
    r.import_media(FIXTURES / 'filmstrip-long.mp4')
    r.add_clip('filmstrip-long.mp4')
    server.pace = 0.15
    r.s.run(OPEN_EDITOR_MENU)
    wait(lambda: r.s.run(IN_MENU), 3)
    r.key('Enter')
    progress = wait(lambda: (p := r.s.run(PROGRESS)) and re.search(r'\d%', p['text']) and p, 10)
    # The menu passes the focus on in the frame after it closes, which on macOS can come after the first percentage.
    progress = wait(lambda: (p := r.s.run(PROGRESS)) and p['stopFocused'] and p, 1) or progress
    r.check('Update from the keyboard downloads in the background, with its percentage and Stop, which has the focus',
            progress and re.fullmatch(r'Downloading update\d{1,2}%Stop', progress['text']) and progress['stopFocused'], progress)
    r.shot('update-downloading-editor')
    later = wait(lambda: (p := r.s.run(PROGRESS)) and p['text'] != progress['text'] and p, 5)
    r.check('the capsule keeps its width while the percentage grows', later and progress and later['width'] == progress['width'], (progress, later))
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    if wait(lambda: r.s.run('return window.innerWidth') == 1024, 5):
        small = wait(lambda: (p := r.s.run(PROGRESS)) and len(p['shown']) == 2 and p, 3) or r.s.run(PROGRESS)
        r.check('in a 1024 px window it shows only the spinner, the percentage and Stop, and gives the project name the room',
                small and len(small['shown']) == 2 and re.fullmatch(r'\d{1,3}%', small['shown'][0]) and small['shown'][1] == 'Stop'
                and small['width'] < progress['width'] - 100 and (h := r.s.run(HEADER))['update'][1] <= h['name'][0], (small, progress, r.s.run(HEADER)))
        r.shot('update-downloading-editor-small')
    webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
    wait(lambda: r.s.run('return window.innerWidth') == WINDOW[0], 5)
    r.s.run("document.querySelector('[data-update-progress] button').focus()")
    r.s.run('document.activeElement.click()')
    stopped = wait(lambda: r.s.run(INSTALL) is None and (b := r.s.run(EDITOR_BUTTON)) and b['focused'] and b, 5)
    r.check('Stop ends the download at once, without an error; the update stays offered and its button has the focus',
            stopped and stopped['focused'] and 0 < server.sent < len(server.package) and not r.errors(), (stopped, server.sent, r.errors()))

    home(r)
    r.s.run('window.__nuzky.store.setState({toasts: []})')
    server.pace = 0.04
    from_row(r, 'Update')
    downloading = wait(lambda: re.fullmatch(r'Downloading\d{1,2}%', row(r).get('text', '')) and r.s.run(ROW_PROGRESS), 10)
    downloading = wait(lambda: (p := r.s.run(ROW_PROGRESS)) and p['focused'] and p, 1) or downloading
    r.check('on the home screen the sidebar foot shows the download with its percentage beside its Stop, also with the row focused after the menu',
            downloading and downloading['focused'] and re.fullmatch(r'Downloading\d{1,2}%', downloading['text']) and not downloading['cut']
            and downloading['percentShown'] and downloading['stopShown'] and downloading['apart'], (row(r), downloading))
    r.s.run(OPEN_MENU)
    menu = wait(lambda: r.s.run(MENU), 3) or []
    check_item = next((i for i in menu if i['label'] == 'Check for updates'), None)
    reason = r.s.run("""return [...document.querySelectorAll('[role=menu][aria-label=Updates] [role^=menuitem]')]
                        .find((i) => i.textContent === 'Check for updates')?.title""")
    r.check('while it downloads the menu offers Stop downloading, and Check for updates waits and says why',
            menu[:1] == [{'label': 'Stop downloading', 'checked': None}] and check_item and reason == 'The update is downloading.', (menu, reason))
    r.key('Escape')
    # The menu fades out and gives the focus back to the row.
    time.sleep(0.4)
    r.s.run("document.querySelector('[data-version]').focus()")
    r.shot('update-downloading')
    r.s.run("document.querySelector('[data-version]').parentElement.querySelector('button:not([data-version])').click()")
    r.check('and stops the download', wait(lambda: r.s.run(INSTALL) is None and row(r).get('text') == 'Nuzky 99.0.0 is available', 5), row(r))

    # A download that fails, and Try again while an agent edits: the package is kept for when the AI is done.
    server.pace = 0
    server.package_status = 404
    answer = choices_after(r, lambda: from_row(r, 'Update'))
    r.check('a download GitHub answers with an error says to try again later, with Download from GitHub… and Try again',
            answer == {'kind': 'error', 'text': "Couldn't download the update. Try again later.", 'choices': [OPEN_DOWNLOAD, 'Try again']}, answer)
    shown = (r.s.run(SHOWN) or [{}])[-1]
    r.check('Tab reaches its actions before Dismiss', shown.get('buttons') == [OPEN_DOWNLOAD, 'Try again', 'Dismiss'], shown)
    r.shot('update-download-failed')
    # A port nothing listens on, as when the computer is offline.
    closed = ThreadingHTTPServer(('127.0.0.1', 0), BaseHTTPRequestHandler)
    port = closed.server_port
    closed.server_close()
    server.serve('99.0.0', signature=r.signature, keys=keys, url=f'http://127.0.0.1:{port}/package')
    r.s.run(TOAST_BUTTON, 'Try again')
    answer = wait(lambda: next((t for t in r.s.run(CHOICES) or [] if 'internet' in t['text']), None), 15)
    r.check('one that cannot reach the server says to check the internet connection',
            answer == {'kind': 'error', 'text': "Couldn't download the update. Check your internet connection and try again.",
                       'choices': [OPEN_DOWNLOAD, 'Try again']}, answer)
    server.serve('99.0.0', signature=r.signature, keys=keys)
    server.package_status = 200
    asked = server.package_requests
    bridge = Bridge(r, r.saved_project())
    try:
        run = bridge.call('begin_run', {'label': 'Tighten the intro'})
        wait(lambda: r.state()['aiRun'], 10)
        r.s.run(TOAST_BUTTON, 'Try again')
        r.check('Try again downloads it while an agent edits', wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'ready', 30)
                and server.package_requests == asked + 1 and server.sent == len(server.package), (r.s.run(INSTALL), server.package_requests))
        time.sleep(1)
        r.check('with work running no ready toast offers a restart', ready_toast(r) is None, r.s.run(SHOWN))
        r.check('the sidebar foot says it restarts when the AI edit finishes', row(r).get('text') == 'Restart when an AI edit finishes', row(r))
        r.s.run(OPEN_MENU)
        item = wait(lambda: r.s.run(FIRST_ITEM), 3)
        r.check('its menu says so in the item, which is disabled, and the keyboard starts on the next one',
                item == {'label': 'Restart when an AI edit finishes', 'disabled': 'true', 'reason': 'Restart when an AI edit finishes.', 'active': False}, item)
        r.shot('restart-waits-home')
        r.key('Escape')
        editor(r)
        waiting = wait(lambda: r.s.run(WAITING), 3)
        r.check('in the editor the top bar says the same in a muted status, not a disabled button',
                waiting and waiting['tag'] == 'SPAN' and waiting['role'] == 'status' and waiting['shown'] == ['Restart when an AI edit finishes']
                and waiting['color'] == MUTED and waiting['opacity'] == '1' and not r.s.run(EDITOR_BUTTON), waiting)
        r.shot('restart-waits-editor')
        bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
        wait(lambda: not r.state()['aiRun'], 10)
    finally:
        bridge.close()
    button = wait(lambda: (b := r.s.run(EDITOR_BUTTON)) and not b['disabled'] and b, 5)
    r.check('once the AI is done it offers Restart to update', button and button['label'].strip() == 'Restart to update', button)
    r.shot('restart-to-update')
    time.sleep(6)
    r.check('and never restarts by itself', not (r.installed / 'installed').exists() and (r.s.run(INSTALL) or {}).get('stage') == 'ready', r.s.run(INSTALL))

    export = start_export(r)
    waiting = wait(lambda: r.s.run(WAITING), 5)
    r.check('during an export it says it restarts when the export finishes', waiting and waiting['shown'] == ['Restart when the export finishes'], waiting)
    r.s.run("document.querySelector('[data-update-waiting]').click()")
    time.sleep(0.5)
    r.check('and a click does nothing', not (r.installed / 'installed').exists() and (r.s.run(INSTALL) or {}).get('stage') == 'ready', r.s.run(INSTALL))
    stop_export(r, export)

    # Windows starts its installer after the hook saved the project; when Windows refuses to start it, Nuzky goes on.
    (r.installed / 'refuse').touch()
    asked = server.package_requests
    r.s.call(RENAME, 'Before the installer')
    answer = choices_after(r, lambda: r.s.run("document.querySelector('[data-update-button]').click()"))
    r.check('when the installer cannot start, the toast says to try again, with GitHub beside it',
            answer == {'kind': 'error', 'text': "Couldn't install the update. Try again.", 'choices': [OPEN_DOWNLOAD, 'Try again']}, answer)
    saved = json.loads(r.saved_project().read_text())['name']
    r.s.call(RENAME, 'After the installer failed')
    r.check('the project was saved before it, and Nuzky goes on editing and saving',
            saved == 'Before the installer' and wait(lambda: json.loads(r.saved_project().read_text())['name'] == 'After the installer failed', 5)
            and r.s.run(VIEW) == 'editor', (saved, r.s.run(NAME)))
    (r.installed / 'refuse').unlink()

    # A failure trying again cannot fix drops the package; the next one downloads anew, here with nothing running.
    r.installed.rmdir()
    r.s.run(TOAST_BUTTON, 'Try again')
    answer = wait(lambda: (t := r.s.run(CHOICES)) and t[-1]['text'].startswith('Nuzky can') and t[-1], 10)
    r.check('Try again uses the package it has without downloading it again; a failure trying again cannot fix drops it',
            server.package_requests == asked and (answer or {}).get('text') == "Nuzky can't update this copy by itself. Download the new version from GitHub.",
            (server.package_requests, answer))
    r.installed.mkdir()

    # Downloaded with nothing running and Nuzky left alone meanwhile: it installs at once, as Restart to update does.
    # The install is held, then refused as Windows can refuse it, so the package stays for what follows.
    (r.installed / 'hold').touch()
    (r.installed / 'refuse').touch()
    answer = offered(r)
    server.pace = 0.03
    r.s.run(OPEN_EDITOR_MENU)
    wait(lambda: r.s.run(MENU), 3)
    r.s.run(CHOOSE, 'Update')
    r.check("Check for updates' toast loses its Update once the update downloads, chosen here from the menu",
            (answer or {}).get('choices') == ['Update'] and wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'downloading'
                                                                 and not any(t['text'] == 'Nuzky 99.0.0 is available.' for t in r.s.run(SHOWN) or []), 2),
            (answer, r.s.run(INSTALL), r.s.run(SHOWN)))
    progress = wait(lambda: (p := r.s.run(PROGRESS)) and p['text'] == 'Installing update…' and p, 30)
    r.check('left alone while it downloads, Nuzky installs it by itself, with no toast to click', progress and ready_toast(r) is None,
            (progress, r.s.run(SHOWN)))
    r.shot('installing-left-alone')
    (r.installed / 'hold').unlink()
    answer = wait(lambda: (t := r.s.run(CHOICES)) and t[-1]['kind'] == 'error' and t[-1], 10)
    (r.installed / 'refuse').unlink()
    r.check('an install that fails then leaves Nuzky as it was, with Try again',
            (answer or {}).get('text') == "Couldn't install the update. Try again." and (r.s.run(INSTALL) or {}).get('stage') == 'ready'
            and r.s.run(VIEW) == 'editor', (answer, r.s.run(INSTALL)))

    # Touched while it downloads: a toast says it is ready, and nothing restarts until the user says so.
    r.installed.rmdir()
    r.s.run(TOAST_BUTTON, 'Try again')
    wait(lambda: (t := r.s.run(CHOICES)) and t[-1]['text'].startswith('Nuzky can'), 10)
    r.installed.mkdir()
    offered(r)
    r.s.run('window.__nuzky.store.setState({toasts: []})')
    server.pace = 0.1
    asked = server.package_requests
    r.s.run(OPEN_EDITOR_MENU)
    wait(lambda: r.s.run(MENU), 3)
    r.s.run(CHOOSE, 'Update')
    wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'downloading', 3)
    time.sleep(0.5)
    press('Escape')
    toast = wait(lambda: ready_toast(r), 30)
    r.check('touched while it downloads (Escape here), a toast says it is ready, with Restart now',
            toast == {'text': 'Nuzky 99.0.0 is ready.', 'buttons': ['Restart now', 'Dismiss']}, toast)
    r.shot('ready')
    name, view, revision = r.s.run(NAME), r.s.run(VIEW), r.s.run(REVISION)
    time.sleep(10)
    r.check('10 s later nothing has restarted: nothing installed, no note for a restart, the editor and the project as they were',
            (r.s.run(INSTALL) or {}).get('stage') == 'ready' and not (r.installed / 'installed').exists() and not r.note.exists()
            and (r.s.run(NAME), r.s.run(VIEW), r.s.run(REVISION)) == (name, view, revision) and server.package_requests == asked + 1,
            (r.s.run(INSTALL), r.s.run(NAME), r.s.run(VIEW)))
    button = r.s.run(EDITOR_BUTTON)
    r.check('the top bar offers Restart to update', button and button['label'] == 'Restart to update' and not button['disabled'], button)
    webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
    if wait(lambda: r.s.run('return window.innerWidth') == 1024, 5):
        button = wait(lambda: (b := r.s.run(EDITOR_BUTTON)) and b['width'] == 34 and b, 3) or r.s.run(EDITOR_BUTTON)
        r.check('in a 1024 px window as a round 34 px button named in its tooltip',
                button and button['label'] == 'Restart to update to Nuzky 99.0.0' and button['width'] == 34
                and r.s.run("return document.querySelector('[data-update-button]').title") == button['label']
                and (h := r.s.run(HEADER))['update'][1] <= h['name'][0], (button, r.s.run(HEADER)))
        r.shot('restart-to-update-small')
    webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
    wait(lambda: r.s.run('return window.innerWidth') == WINDOW[0], 5)

    # Once more, ready while the Report a bug dialog is open and the user types in it.
    r.installed.rmdir()
    r.s.run("document.querySelector('[data-update-button]').click()")
    wait(lambda: (r.s.run(CHOICES) or [{}])[-1].get('kind') == 'error', 10)
    r.installed.mkdir()
    offered(r)
    r.s.run('window.__nuzky.store.setState({toasts: []})')
    server.pace = 0.1
    asked = server.package_requests
    r.s.run(OPEN_EDITOR_MENU)
    wait(lambda: r.s.run(MENU), 3)
    r.s.run(CHOOSE, 'Update')
    r.s.run("document.querySelector('header [data-feedback]').click()")
    wait(lambda: r.s.run("return !!document.querySelector('[role=menu][aria-label=\"Send feedback\"]')"), 3)
    r.s.run("""[...document.querySelectorAll('[role=menu][aria-label="Send feedback"] [role^=menuitem]')]
               .find((i) => i.textContent.startsWith('Report a bug')).click()""")
    wait(lambda: r.s.run(BUG_TEXT) is not None, 3)
    r.s.run("document.getElementById('bug-report-text').focus()")
    for key in 'the sound is late':
        press('space' if key == ' ' else key)
    # On macOS the page gets the keys a moment after they are pressed.
    wait(lambda: r.s.run(BUG_TEXT) == 'the sound is late', 5)
    typed, stage = r.s.run(BUG_TEXT), (r.s.run(INSTALL) or {}).get('stage')
    ready = wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'ready', 30)
    r.check('the update finished downloading while the user typed in the dialog', typed == 'the sound is late' and stage == 'downloading' and ready, (typed, stage))
    for key in ' again':
        press('space' if key == ' ' else key)
    r.shot('ready-dialog-open')
    time.sleep(10)
    r.check('ready while a dialog is open, 10 s later the dialog is still open with what was typed before and after, and nothing restarted',
            r.s.run(BUG_TEXT) == 'the sound is late again' and (r.s.run(INSTALL) or {}).get('stage') == 'ready'
            and not (r.installed / 'installed').exists() and not r.note.exists() and r.s.run(VIEW) == 'editor', (r.s.run(BUG_TEXT), r.s.run(INSTALL)))
    press('Escape')
    wait(lambda: r.s.run(BUG_TEXT) is None, 3)

    # Restart to update while the install is held: the editor's keys do nothing, closing the window says why it stays,
    # and an export started meanwhile postpones the restart.
    (r.installed / 'hold').touch()
    clips = [c['id'] for c in r.track()]
    r.s.run('window.__nuzky.store.getState().select([arguments[0]])', clips[0])
    revision = r.s.run(REVISION)
    r.s.run("document.querySelector('[data-update-button]').click()")
    progress = wait(lambda: (p := r.s.run(PROGRESS)) and p['text'] == 'Installing update…' and p, 10)
    r.check('Restart to update installs, saying so in place of the button, with nothing to choose', progress and progress['stop'] is None, progress)
    r.shot('installing')
    r.s.run("window.__keys = []; addEventListener('keydown', (e) => __keys.push(e.key), true)")
    for key in ('Delete', 's', 'BackSpace', 'q'):
        press(key)
    # An edit they made would land a moment after them.
    wait(lambda: len(r.s.run('return __keys')) == 4, 5)
    time.sleep(1)
    keys = r.s.run('return __keys')
    r.check('while it installs, Delete, S (split), Backspace and Q (delete left) change nothing in the project',
            keys == ['Delete', 's', 'Backspace', 'q'] and [c['id'] for c in r.track()] == clips and r.s.run(REVISION) == revision,
            (keys, [c['id'] for c in r.track()], clips, r.s.run(REVISION), revision))
    close_window()
    closing = wait(lambda: next((t for t in r.s.run(SHOWN, retries=3) or [] if t['text'].startswith('Installing the update')), None), 5)
    r.check('closing the window meanwhile neither quits nor leaves the editor, and says why',
            closing == {'text': 'Installing the update. Nuzky restarts in a moment.', 'buttons': ['Dismiss']} and r.s.run(VIEW, retries=3) == 'editor', closing)
    r.shot('close-while-installing')
    export = start_export(r)
    (r.installed / 'hold').unlink()
    toast = wait(lambda: next((t for t in r.s.run(SHOWN) or [] if t['text'].startswith('Nuzky 99.0.0 is installed')), None), 10)
    r.check('work that started while it installed keeps Nuzky running, and the toast says the update starts at the next restart, offering nothing',
            toast == {'text': 'Nuzky 99.0.0 is installed and starts at the next restart.', 'buttons': ['Dismiss']}
            and (r.installed / 'installed').read_bytes() == server.package and not r.note.exists(), toast)
    r.shot('installed-waits')
    waiting = r.s.run(WAITING)
    r.check('the top bar waits for the export', waiting and waiting['shown'] == ['Restart when the export finishes'], waiting)
    stop_export(r, export)
    button = wait(lambda: r.s.run(EDITOR_BUTTON), 5)
    r.check('once the export stops, the top bar offers Restart to update again', button and button['label'] == 'Restart to update' and not button['disabled'], button)
    home(r)
    r.check('and so does the sidebar foot', wait(lambda: row(r).get('text') == 'Nuzky 99.0.0 is ready', 3), row(r))
    editor(r)

    # Restart to update, with the AI panel's draft and the editor to come back to.
    r.s.run("window.__nuzky.agent.setState({draft: 'Cut the long pauses'})")
    r.s.call(RENAME, 'Survives the update')
    button = wait(lambda: r.s.run(EDITOR_BUTTON), 5)
    r.s.run("document.querySelector('[data-update-button]').click()")
    note = wait(lambda: r.note.exists() and json.loads(r.note.read_text()), 10)
    r.check('Restart to update saves the project and leaves the restarted Nuzky where to go on, without installing again',
            button and note == {'from': version, 'view': 'editor', 'draft': 'Cut the long pauses'}
            and json.loads(r.saved_project().read_text())['name'] == 'Survives the update' and server.package_requests == asked + 1, (button, note))
    # Started as the newer version: this debug build stays the same, so the note and the last check say they came from
    # an older one.
    r.note.write_text(json.dumps(dict(note, **{'from': '0.0.9'})))
    r.s.run("const s = JSON.parse(localStorage.getItem('nuzky.updates')); s.by = '0.0.9';"
            "localStorage.setItem('nuzky.updates', JSON.stringify(s)); window.__nuzky.agent.setState({draft: ''});" + RELOAD)
    wait(lambda: r.s.run(LOADED, retries=3), 30)
    updated = {'kind': 'success', 'text': f'Updated to Nuzky {version.replace("-", "\u2011")}.'}
    r.check('the restarted Nuzky says it updated and opens on the editor with the project and the draft, offering no update',
            wait(lambda: updated in (toasts(r) or []), 5) and r.s.run(VIEW) == 'editor' and r.s.run(NAME) == 'Survives the update'
            and r.s.run(DRAFT) == 'Cut the long pauses' and not r.note.exists() and not r.s.run(EDITOR_BUTTON),
            (toasts(r), r.s.run(VIEW), r.s.run(DRAFT), r.s.run(EDITOR_BUTTON)))
    offers = next((t['choices'] for t in r.s.run(CHOICES) or [] if t['text'] == updated['text']), None)
    r.check("it offers What's new", offers == ["What's new"], offers)
    wait(lambda: r.s.run("return !!document.querySelector('header')"), 10)
    time.sleep(0.5)
    r.shot('updated')
    r.s.run(RELOAD)
    wait(lambda: r.s.run(LOADED, retries=3), 30)
    time.sleep(1)
    r.check('only once', updated not in toasts(r) and r.s.run(VIEW) == 'home', (toasts(r), r.s.run(VIEW)))
    r.check('no other error on the way', not [t for t in toasts(r) if t['kind'] == 'error'], toasts(r))
    toast_layout(r)


@flow('update_over_video_map', 'an update does not wait while Nuzky looks at the videos for an agent, and quitting stops that at once',
      before=serve_releases)
def update_over_video_map(r):
    server, bridge = r.updates, None
    looking = "return Object.values(window.__nuzky.store.getState().jobs).find((j) => j.label === 'Looking at your videos')?.status"
    try:
        r.import_media(FIXTURES / 'filmstrip-long.mp4')
        r.add_clip('filmstrip-long.mp4')
        server.serve('99.0.0', signature=r.signature, keys=RELEASE_KEYS + [UNBUNDLED_KEY])
        server.pace = 0.05
        r.s.call('window.__nuzky.checkForUpdates(true)')
        r.s.run(TOAST_BUTTON, 'Update')
        wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'downloading', 3)
        press('Escape')
        wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'ready', 30)

        bridge = Bridge(r, r.saved_project())
        bridge.call('get_state', {})
        busy = wait(lambda: r.s.run(looking) == 'running', 10)
        time.sleep(0.5)
        button, waiting = r.s.run(EDITOR_BUTTON), r.s.run(WAITING)
        r.check('while Nuzky looks at the videos for an agent, the top bar offers Restart to update',
                busy and r.s.run(looking) == 'running' and button and button['label'] == 'Restart to update' and not button['disabled'] and not waiting,
                (r.s.run(looking), button, waiting))
        r.shot('restart-over-video-map')
        package = r.installed / 'installed'
        r.s.run("document.querySelector('[data-update-button]')?.click()")
        r.check('which installs the update and restarts while it still looks',
                wait(lambda: r.note.exists() and package.exists() and package.read_bytes() == server.package, 10) and r.s.run(looking) == 'running',
                (r.s.run(INSTALL), r.s.run(looking), toasts(r)))

        leave_editor(r)
        close_window()
        gone = wait(lambda: (r.app.poll() is not None) if MACOS else diagnostics.app_pid(r) is None, 10)
        log = diagnostics.log_text(r)
        r.check('Nuzky quits without asking, and stops looking first',
                gone and 'Quitting before every cancelled job stopped' not in log, log[-600:])
    finally:
        if bridge:
            bridge.close()
        server.http.shutdown()


GO_BACK = 'Go back to an earlier version'
DIALOG = """const d = document.querySelector('[data-go-back]'); if (!d?.open) return null;
return {text: d.innerText, versions: [...d.querySelectorAll('input')].map((i) => i.value), chosen: d.querySelector('input:checked').value,
        focused: d.contains(document.activeElement), buttons: [...d.querySelectorAll('button')].map((b) => b.textContent),
        fits: d.scrollHeight <= d.clientHeight};"""
CONFIRM = "[...document.querySelectorAll('[data-go-back] button')].at(-1).click()"
SAVED = "return JSON.parse(localStorage.getItem('nuzky.updates'))"


def serve_with_command(r):
    serve_releases(r)
    # The nuzky command goes to a folder of this run, never where the user's own terminal looks.
    (r.work / 'bin').mkdir()
    r.env['NUZKY_COMMAND_DIRS'] = str(r.work / 'bin')


def choose_earlier(r):
    r.s.run('window.__nuzky.store.setState({toasts: []})')
    from_row(r, GO_BACK)
    return wait(lambda: r.s.run(DIALOG), 5) or {}


@flow('go_back', 'the updates menu goes back to one of the last three versions, only with a valid signature, and is not offered an update at once',
      before=serve_with_command, home=True)
def go_back(r):
    server = r.updates
    try:
        version = r.s.run('return window.__nuzky.updates.getState().version')
        number = lambda v: [int(n) for n in v.split('-')[0].split('.')]
        released = sorted((p.stem for p in (ROOT / 'src/whats-new').glob('*.md')), key=number, reverse=True)
        three = [v for v in released if number(v) < number(version)][:3]
        target = three[1]
        keys = r.work / 'update-key'
        signature = sign(r, keys / 'package', target)
        swapped = sign(r, keys / 'other', target)
        server.serve(version)
        # A check at start answers before the flow counts what going back asks for.
        wait(lambda: server.requests == 1, 20)

        dialog = choose_earlier(r)
        r.check('the updates menu opens a choice of the last three versions, the newest of them chosen, with the keyboard on it',
                dialog.get('versions') == three and dialog['chosen'] == three[0] and dialog['focused'], (dialog, three))
        r.check('it says which version this is, what happens to projects of this version and to updates, before anything is asked or downloaded',
                all(said in dialog['text'] for said in (f'You have Nuzky {version}.', 'Your projects stay', 'only to look at', 'after a day'))
                and dialog['buttons'] == ['Cancel', f'Go back to Nuzky {three[0]}'] and not server.earlier_requests and not server.package_requests,
                (dialog, server.earlier_requests))
        time.sleep(0.5)
        r.shot('go-back')
        webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
        if wait(lambda: r.s.run('return window.innerWidth') == 1024, 5):
            r.check('all of it fits a 1024 x 640 window', (r.s.run(DIALOG) or {}).get('fits'), r.s.run(DIALOG))
            r.shot('go-back-small')
        webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
        press('Down')
        r.check('the arrow keys choose another version', wait(lambda: (r.s.run(DIALOG) or {}).get('chosen') == target, 3), r.s.run(DIALOG))
        press('Escape')
        r.check('Esc closes it with nothing asked or downloaded, and the keyboard is back on the version row',
                wait(lambda: not r.s.run(DIALOG) and row(r).get('focused'), 3) and not server.earlier_requests, (row(r), server.earlier_requests))

        r.check('without the nuzky command in the terminal it says nothing of it', 'nuzky command' not in dialog['text'], dialog)
        first = lambda version: f"Remove the nuzky command in Settings › General first, as it would only open Nuzky {version}'s window."
        r.s.call('window.__nuzky.api.setTerminalCommand(true)')
        choose_earlier(r)
        last_without, first_with = '0.1.21-alpha', '0.1.22-alpha'
        r.s.run("window.__nuzky.updates.setState((s) => ({choosing: {...s.choosing, versions: arguments[0].map((version) => ({version, date: null}))}}))", [first_with, last_without])
        choose = "document.querySelector(`[data-go-back] input[value='${arguments[0]}']`).click()"
        r.s.run(choose, last_without)
        r.check('with it there, it says to remove it first, as that version would open its window',
                wait(lambda: first(last_without) in (r.s.run(DIALOG) or {}).get('text', ''), 3), r.s.run(DIALOG))
        webdriver('POST', r.s.path + '/window/rect', {'width': 1024, 'height': 640})
        wait(lambda: r.s.run('return window.innerWidth') == 1024, 5)
        time.sleep(0.5)
        r.check('which still fits a 1024 x 640 window', (r.s.run(DIALOG) or {}).get('fits'), r.s.run(DIALOG))
        r.shot('go-back-command')
        webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
        r.s.run(choose, first_with)
        r.check('and nothing for a version that has the command',
                wait(lambda: (d := r.s.run(DIALOG)) and d['chosen'] == first_with and 'nuzky command' not in d['text'], 3), r.s.run(DIALOG))
        press('Escape')
        r.s.call('window.__nuzky.api.setTerminalCommand(false)')

        def go(to=target):
            choose_earlier(r)
            r.s.run(choose, to)
            r.s.run(CONFIRM)

        refused = {'kind': 'error', 'text': f"Nuzky {target}'s signature doesn't match, so Nuzky didn't install it. Your copy is unchanged.",
                   'choices': ['Report a bug…']}
        unchanged = lambda: not (r.installed / 'installed').exists() and row(r).get('text') == f'Nuzky {version}'
        for what, signed in (('of other bytes', swapped), ('of another version', r.signature)):
            server.serve_earlier(target, signed)
            go()
            answer = wait(lambda: (r.s.run(CHOICES) or [None])[-1], 20)
            r.check(f'a package with a signature {what} is not installed, and the toast says so', answer == refused and unchanged(), (answer, row(r)))
        r.shot('go-back-bad-signature')

        server.serve_earlier(target, signature, named='99.0.0')
        asked = server.package_requests
        go()
        answer = wait(lambda: (r.s.run(CHOICES) or [None])[-1], 20)
        r.check('a release whose file names another version downloads nothing',
                answer == {'kind': 'error', 'text': f"Couldn't download Nuzky {target}. Try again later.", 'choices': [OPEN_DOWNLOAD, 'Try again']}
                and server.package_requests == asked and unchanged(), (answer, server.package_requests))
        r.s.run(TOAST_BUTTON, OPEN_DOWNLOAD)
        page = f'https://github.com/nuzkyapp/nuzky/releases/tag/v{target}'
        r.check("Download from GitHub… opens that version's release page", wait(lambda: opened(r) == [page], 5), opened(r))

        r.installed.rmdir()
        dialog = choose_earlier(r)
        r.check('a copy that cannot replace itself offers the release page instead',
                'from its release page on GitHub' in dialog.get('text', '') and dialog['buttons'] == ['Cancel', 'Open release page…'], dialog)
        time.sleep(0.5)
        r.shot('go-back-cannot-install')
        offers = 'Nuzky soon offers the update again'
        r.s.run('window.__nuzky.updates.setState({auto: false})')
        silent = wait(lambda: (d := r.s.run(DIALOG)) and offers not in d['text'] and d, 3)
        r.check('it says that version offers the newest one again only while Check automatically is on',
                offers in dialog['text'] and silent, (dialog, silent))
        r.s.run('window.__nuzky.updates.setState({auto: true})')
        r.s.run(CONFIRM)
        first = f'https://github.com/nuzkyapp/nuzky/releases/tag/v{three[0]}'
        r.check('which opens the page of the chosen version and downloads nothing',
                wait(lambda: opened(r) == [page, first], 5) and server.package_requests == asked, opened(r))
        r.installed.mkdir()

        server.serve_earlier(target, signature)
        server.pace = 0.05
        go()
        wait(lambda: (r.s.run(INSTALL) or {}).get('stage') == 'downloading', 5)
        r.shot('go-back-downloading')
        press('Tab')
        ready = wait(lambda: next((t for t in r.s.run(SHOWN) or [] if t['text'] == f'Nuzky {target} is ready.'), None), 30)
        r.check('touched while it downloads, it waits for the restart, naming the version it goes back to',
                ready and ready['buttons'] == ['Restart now', 'Dismiss'] and row(r).get('text') == f'Nuzky {target} is ready', (ready, row(r)))
        r.s.run(OPEN_MENU)
        menu = [i['label'] for i in wait(lambda: r.s.run(MENU), 3) or []]
        r.check('its menu restarts or stays on this version', menu[:2] == ['Restart to go back', f'Stay on Nuzky {version}'], menu)
        time.sleep(0.4)
        r.shot('go-back-ready-menu')
        r.s.run(CHOOSE, 'Stay on')
        r.check('Stay drops it and nothing was installed', wait(unchanged, 5) and r.s.run(SAVED)['by'] == version, (row(r), r.s.run(SAVED)))

        r.s.run("window.__nuzky.store.setState({view: 'editor'})")
        r.s.call(RENAME, 'Survives going back')
        home(r)
        # Slow enough that the dialog has faded out once it is downloaded.
        server.pace, asked = 0.03, server.package_requests
        go()
        # The note is there before the install starts.
        package = r.installed / 'installed'
        installed = wait(lambda: package.exists() and package.read_bytes() == server.package, 30)
        note = r.note.exists() and json.loads(r.note.read_text())
        r.check('left alone, it installs the earlier version, whose signature matches, with the project saved',
                installed and note and server.package_requests == asked + 1
                and server.earlier_requests[-1] == target and json.loads(r.saved_project().read_text())['name'] == 'Survives going back', note)
        saved = r.s.run(SAVED)
        r.check('the earlier version finds its own check of this moment, which found nothing newer, and no word of an update',
                saved['by'] == target and saved['latest'] is None and saved['auto'] and abs(saved['checkedAt'] - time.time() * 1000) < 60_000
                and note['from'] == target, (saved, note))

        # This debug build stays the version it is, so what it left for the earlier one is renamed to it.
        r.note.unlink()
        server.serve('99.0.0')
        asked = server.requests
        r.s.run("const s = JSON.parse(localStorage.getItem('nuzky.updates')); s.by = arguments[0];"
                "localStorage.setItem('nuzky.updates', JSON.stringify(s));" + RELOAD, version)
        wait(lambda: r.s.run(LOADED, retries=3), 30)
        time.sleep(13)
        r.check('after going back, the version it left is not offered again by itself',
                server.requests == asked and row(r).get('text') == f'Nuzky {version}' and toasts(r) == [], (server.requests, asked, row(r), toasts(r)))
        answer = manual_check(r)
        r.check('but Check for updates offers it at once',
                answer == {'kind': 'info', 'text': AVAILABLE} and row(r).get('text') == 'Nuzky 99.0.0 is available', (answer, row(r)))
        r.check('no other error on the way', not r.errors(), r.errors())
    finally:
        server.http.shutdown()


def toast_layout(r):
    """Over a library narrower than a toast a long text keeps its width, so its action sits under it, clear of Dismiss, as
    two always do; a full screen window can have room for one beside it. Tab reaches actions before Dismiss."""
    for width, height in (WINDOW, (1024, 640)):
        webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
        wait(lambda: r.s.run('return window.innerWidth') == width, 5)
        editor(r)
        r.s.run("""const st = window.__nuzky.store.getState(); window.__nuzky.store.setState({toasts: []});
                   st.toast({kind: 'error', text: 'Export failed: The disk is full. Free some space and export again.', action: {label: 'Details', run: () => {}}});
                   st.toast({kind: 'error', text: 'The update failed.', action: {label: 'Try again', run: () => {}},
                             secondary: {label: 'Download from GitHub…', run: () => {}}});""")
        time.sleep(0.5)
        # A small window keeps the older one behind the newest one's count.
        r.s.run("document.querySelector('[data-toast] button[aria-expanded=false]')?.click()")
        time.sleep(0.3)
        place = r.s.run("""const t = document.querySelector('[data-toast]'), text = t.querySelector('span').getBoundingClientRect();
                           const b = [...t.querySelectorAll('button')].find((b) => b.textContent === 'Details').getBoundingClientRect();
                           return {narrow: t.offsetWidth < 336, under: b.top >= text.bottom, buttons: [...t.querySelectorAll('button')].map((b) => b.getAttribute('aria-label') ?? b.textContent)}""")
        r.check(f'at {width} x {height} a failed export has Details under its text when the library is narrow, then Dismiss',
                place['under'] == place['narrow'] and (place['narrow'] or width > 1024) and place['buttons'] == ['Details', 'Dismiss'], place)
        gap = r.s.run("""const t = document.querySelectorAll('[data-toast]')[1], b = (l) => [...t.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === l).getBoundingClientRect();
                         return Math.round(b('Try again').top - b('Dismiss').bottom)""")
        r.check(f'at {width} x {height} two actions sit under the text, clear of Dismiss', gap is not None and gap >= 2, gap)
        r.shot(f'toasts-{width}')
    webdriver('POST', r.s.path + '/window/rect', {'width': WINDOW[0], 'height': WINDOW[1]})
