"""Effects, transitions and colour looks of the gallery in their tabs, from the local server of plugins_gallery.py that
serves the three examples of this repository."""
import json, shutil

from e2e.harness import FIXTURES, ROOT, flow, wait
from e2e.plugins_gallery import Gallery, record

EXAMPLES = ROOT / 'skills/nuzky-plugin/examples'
LOOKS = ('rain-on-glass', 'paper-tear', 'dusk')
TAB = "window.__nuzky.store.setState({panelTab: arguments[0]})"
BROWSE = """const b = [...document.querySelectorAll('[data-shared] button')].find((b) => b.textContent.startsWith('Browse'));
if (!b) return false; b.click(); return true;"""
SHOW = "document.querySelector('[data-shared]').scrollIntoView({block: 'end'})"
TILE = """const t = document.querySelector(`[data-shared-look="${arguments[0]}/${arguments[0]}"]`);
return t && {text: t.innerText, label: t.querySelector('button').getAttribute('aria-label'),
  off: t.querySelector('button').getAttribute('aria-disabled') === 'true', shown: !!t.querySelector('[data-shared-preview]')};"""
ADD = """document.querySelector(`[data-shared-look="${arguments[0]}/${arguments[0]}"] button`).click()"""
PRESS = """const b = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === arguments[0]);
if (!b) return false; b.click(); return true;"""
ISSUE = "return document.querySelector(`[data-effect-issue^=\"${arguments[0]}/\"]`)?.innerText ?? null"
TOASTS = "return window.__nuzky.store.getState().toasts.map((t) => ({text: t.text, action: t.action?.label ?? null}))"


def example(name, version=None):
    folder = EXAMPLES / name
    files = {str(f.relative_to(folder)).replace('\\', '/'): f.read_bytes() for f in folder.rglob('*') if f.is_file()}
    manifest = json.loads(files['plugin.json'])
    if version:
        manifest['version'] = version
        files['plugin.json'] = json.dumps(manifest).encode()
    return manifest, files


def prepare(r):
    r.gallery = Gallery()
    r.env['NUZKY_GALLERY_URL'] = r.gallery.root
    for name in LOOKS:
        r.gallery.add(*example(name))


def project(r):
    return r.s.run('return window.__nuzky.store.getState().snap.project')


def media(r):
    return FIXTURES / 'talk.mp4'


@flow('gallery-looks', 'Effects, transitions and colours of the gallery show in their tabs only once asked for, one '
      'click adds one to the clip or the cut, a project without them says what is missing and gets them back, and an '
      'installed one keeps working offline and says when its version is another', before=prepare)
def gallery_looks(r):
    r.import_media(media(r))
    r.add_clip(media(r).name)
    clip = r.track()[0]
    r.focus_clip(clip['id'])
    r.seek(clip['durationUs'] // 2)
    r.key('s')
    wait(lambda: len(r.track()) == 2, 5)
    first, second = [c['id'] for c in r.track()]
    r.focus_clip(first)
    r.seek(400_000)

    for tab in ('effects', 'transitions', 'filters'):
        r.s.run(TAB, tab)
        r.check(f'the {tab} tab offers the gallery and has read nothing',
                wait(lambda: r.s.run("return !!document.querySelector('[data-shared] button')"), 5) and not r.gallery.log, r.gallery.log)

    r.s.run(TAB, 'effects')
    r.s.run(BROWSE)
    wait(lambda: r.s.run(TILE, 'rain-on-glass'), 10)
    r.s.run(SHOW)
    rain = wait(lambda: (t := r.s.run(TILE, 'rain-on-glass')) and t['shown'] and t, 10)
    r.check('an effect shows its picture, author, licence and size',
            rain and all(part in rain['text'] for part in ('Rain on glass', 'Ann Example', 'GPL-3.0-or-later', 'KB')), rain)
    r.check('browsing reads the list and pictures and none of the shaders',
            not any(path.endswith(('.wgsl', 'plugin.json')) for path in r.gallery.files_asked()), r.gallery.files_asked())
    r.shot('effects-gallery')
    r.s.run(ADD, 'rain-on-glass')
    on = lambda id: next(c for c in project(r)['tracks'][0]['clips'] if c['id'] == id)
    r.check('one click puts it on the clip, with its version',
            wait(lambda: [(e['effect'], e['version']) for e in on(first).get('effects') or []] == [('rain-on-glass', '1.0.0')], 15), on(first))
    r.check('it moves from the gallery to the plugins', wait(lambda: not r.s.run(TILE, 'rain-on-glass'), 5) and 'rain-on-glass' in record(r))
    r.shot('effect-added')

    r.s.run(TAB, 'filters')
    r.s.run(SHOW)
    r.check('a colour look is there without asking again', wait(lambda: (t := r.s.run(TILE, 'dusk')) and t['shown'], 10))
    r.shot('colours-gallery')
    r.s.run(ADD, 'dusk')
    r.check('one click puts the colour on the clip', wait(lambda: [e['effect'] for e in on(first).get('effects') or []] == ['rain-on-glass', 'dusk'], 15), on(first))

    r.s.run('window.__nuzky.store.getState().selectCut(arguments[0])', second)
    r.s.run(TAB, 'transitions')
    r.s.run(SHOW)
    r.check('a transition shows its picture', wait(lambda: (t := r.s.run(TILE, 'paper-tear')) and t['shown'], 10))
    r.shot('transitions-gallery')
    r.s.run(ADD, 'paper-tear')
    r.check('one click puts it on the cut, with a dissolve for computers without it', wait(lambda: (t := on(second)['transitionIn']) and
            t['kind'] == 'dissolve' and t['look']['effect'] == 'paper-tear' and t['look']['version'] == '1.0.0', 15), on(second)['transitionIn'])
    r.seek(clip['durationUs'] // 2)
    r.shot('transition-added')
    r.check('nothing went wrong on the way', not r.errors(), r.errors())
    r.wait_saved()

    # Another computer: the project without the plugins.
    plugins = r.work / 'data/nuzky/plugins'
    asked = len(r.gallery.log)
    for name in LOOKS:
        shutil.move(plugins / name, r.work / f'kept-{name}')
    missing = wait(lambda: (i := r.s.run(ISSUE, 'paper-tear')) and "isn't installed" in i and i, 10)
    r.check('the cut says what is missing and what it shows instead', missing and 'plain transition' in missing and 'Get from gallery' in missing, missing)
    r.focus_clip(first)
    r.s.run("document.querySelector('[data-effect-issue]')?.scrollIntoView({block: 'center'})")
    r.shot('missing')
    r.check('nothing is downloaded by itself', len(r.gallery.log) == asked, r.gallery.log[asked:])
    r.s.run('window.__nuzky.store.getState().selectCut(arguments[0])', second)
    wait(lambda: r.s.run(ISSUE, 'paper-tear'), 5)
    r.s.run(PRESS, 'Get from gallery')
    r.check('one click gets it back', wait(lambda: (plugins / 'paper-tear/plugin.json').exists() and not r.s.run(ISSUE, 'paper-tear'), 15), r.s.run(TOASTS))

    r.gallery.stop()
    manifest, files = example('rain-on-glass', '1.1.0')
    shutil.copytree(r.work / 'kept-rain-on-glass', plugins / 'rain-on-glass')
    shutil.copytree(r.work / 'kept-dusk', plugins / 'dusk')
    r.focus_clip(first)
    r.check('installed looks draw without a connection', wait(lambda: not r.s.run(ISSUE, 'rain-on-glass') and not r.s.run(ISSUE, 'dusk'), 10))
    (plugins / 'rain-on-glass/plugin.json').write_bytes(files['plugin.json'])
    other = wait(lambda: (i := r.s.run(ISSUE, 'rain-on-glass')) and '1.1.0' in i and i, 10)
    r.check('another installed version says that the look may differ', other and 'made with version 1.0.0' in other, other)
    r.shot('other-version')
    r.s.run(PRESS, 'Use version 1.1.0')
    r.check('taking the installed version settles it', wait(lambda: not r.s.run(ISSUE, 'rain-on-glass') and on(first)['effects'][0]['version'] == '1.1.0', 10))
