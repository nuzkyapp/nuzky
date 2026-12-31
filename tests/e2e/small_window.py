import time

from e2e.harness import FIXTURES, flow, link_models, wait
from e2e.screens import EDITOR, close_all, resize, set_ai

ST = 'window.__nuzky.store.getState()'
TABS = ('media', 'audio', 'text', 'captions', 'transcript', 'transitions', 'effects', 'filters', 'plugins', 'tools')

# What a person would see go wrong: a control something else lies over, and words cut off without an ellipsis.
AUDIT = """
const shownIn = (el) => {
  let box = el.getBoundingClientRect();
  let [l, t, r, b] = [Math.max(0, box.left), Math.max(0, box.top), Math.min(innerWidth, box.right), Math.min(innerHeight, box.bottom)];
  for (let p = el.parentElement; p; p = p.parentElement) {
    const s = getComputedStyle(p);
    if (s.overflowX === 'visible' && s.overflowY === 'visible') continue;
    const c = p.getBoundingClientRect();
    [l, t, r, b] = [Math.max(l, c.left), Math.max(t, c.top), Math.min(r, c.right), Math.min(b, c.bottom)];
  }
  return {box, l, t, r, b, whole: l <= box.left + 1 && t <= box.top + 1 && r >= box.right - 1 && b >= box.bottom - 1};
};
const name = (el) => (el.getAttribute('aria-label') || el.textContent.trim() || el.title || el.tagName).slice(0, 60);
// A dialog dims what is behind it on purpose.
const root = [...document.querySelectorAll('dialog[open], [role=dialog]')].filter((d) => d.checkVisibility()).at(-1) ?? document.body;
// A heading that sticks to the edge of what scrolls under it.
const sticks = (top, el) => {
  for (let p = top; p && !p.contains(el); p = p.parentElement) if (getComputedStyle(p).position === 'sticky') return true;
  return false;
};
const covered = [], cut = [];
// Past the edge of a box that hides it and does not scroll to it.
const unreachable = (el) => {
  const box = el.getBoundingClientRect();
  for (let p = el.parentElement; p; p = p.parentElement) {
    const y = getComputedStyle(p).overflowY;
    if (y === 'visible') continue;
    const c = p.getBoundingClientRect();
    if (box.top < c.top - 2 || box.bottom > c.bottom + 2) return y !== 'auto' && y !== 'scroll';
  }
  return false;
};
for (const el of root.querySelectorAll('button, select, input, textarea, [role=tab], [role=slider], [role=switch]')) {
  if (!el.checkVisibility({opacityProperty: true, visibilityProperty: true}) || el.closest('[inert]')) continue;
  if (el.closest('[data-lane]')) continue;
  const v = shownIn(el);
  if (unreachable(el)) cut.push(`${name(el)} out of reach`);
  if (el.tagName === 'BUTTON' && (el.scrollWidth > el.clientWidth + 1 || [...el.querySelectorAll('svg[width]')].some((i) => i.checkVisibility() && i.getBoundingClientRect().width < i.getAttribute('width') - 1))) cut.push(`${name(el)} wider than its button`);
  if (v.r - v.l < 8 || v.b - v.t < 8) continue;
  const corners = [[0.5, 0.5], [0.15, 0.5], [0.85, 0.5], [0.5, 0.15], [0.5, 0.85]];
  for (const [x, y] of corners) {
    const top = document.elementFromPoint(v.l + (v.r - v.l) * x, v.t + (v.b - v.t) * y);
    if (top && !top.closest('[role=separator]') && !el.contains(top) && !top.contains(el) && !el.closest('label')?.contains(top) && !el.parentElement.contains(top) && !sticks(top, el)) {
      covered.push(`${name(el)} under ${top.closest('[data-toast]') ? 'a toast' : name(top)}`);
      break;
    }
  }
}
const pen = document.createElement('canvas').getContext('2d');
for (const el of root.querySelectorAll('*')) {
  if (!el.checkVisibility() || el.closest('[data-lane], [data-ruler], [inert], svg, .sr-only')) continue;
  const s = getComputedStyle(el);
  if (el.tagName === 'SELECT') {
    pen.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
    const text = el.selectedOptions[0]?.textContent ?? '';
    if (pen.measureText(text).width > el.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight) + 1 && s.color !== 'rgba(0, 0, 0, 0)') cut.push(text);
  } else if ([...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) && el.scrollWidth > el.clientWidth + 1 && s.overflowX !== 'visible' && s.textOverflow !== 'ellipsis' && s.display !== 'inline') {
    cut.push(name(el));
  } else if (s.whiteSpace === 'nowrap' && [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) {
    const v = shownIn(el);
    if (v.r - v.l > 4 && v.b - v.t > 4 && (v.l > v.box.left + 1 || v.r < v.box.right - 1) && s.textOverflow !== 'ellipsis') cut.push(name(el));
  }
}
return {covered: [...new Set(covered)], cut: [...new Set(cut)], sideways: document.documentElement.scrollWidth > innerWidth || document.documentElement.scrollHeight > innerHeight};
"""


def audit(r, name):
    found = r.s.run(AUDIT)
    return r.check(f'{name}: nothing is covered or cut off', not found['covered'] and not found['cut'] and not found['sideways'], found)


def tab(r, name):
    r.s.run("document.querySelector('[role=tablist][aria-label=Library] [data-tab=\"' + arguments[0] + '\"]').click()", name)
    time.sleep(0.5)


def toast(r, text, kind='error', **more):
    r.s.run(f'{ST}.toast(Object.assign({{kind: arguments[0], text: arguments[1]}}, arguments[2]))', kind, text, more)
    time.sleep(0.4)


def clear_toasts(r):
    r.s.run(f'for (const t of [...{ST}.toasts]) {ST}.dismissToast(t.id)')
    time.sleep(0.3)


RAIL = """const rail = document.querySelector('[role=tablist][aria-label=Library]');
const at = [...rail.querySelectorAll('[role=tab]')].map((t) => ({icon: t.querySelector('svg').getBoundingClientRect(), label: t.querySelector('span')?.getBoundingClientRect(), box: t.getBoundingClientRect()}));
return at.map((t, i) => ({inside: t.label ? Math.round(t.label.top - t.icon.bottom) : null, after: at[i + 1] && t.label ? Math.round(at[i + 1].icon.top - t.label.bottom) : null, height: Math.round(t.box.height)}));"""
VISIBLE_TOASTS = "return [...document.querySelectorAll('[data-toast]')].filter((t) => t.checkVisibility()).map((t) => t.querySelector('span').textContent)"
GENERATE = "return Math.round(document.querySelector('[data-generate-captions]').getBoundingClientRect().top)"
READ = '“music.mp3” could not be read from the disk.'
FULL = 'The export failed: the disk is full. Free up some space and export again.'


@flow('small-window', 'In the smallest window, 1024 x 640, no control of the editor, the home screen, Settings or Export is covered, cut off or out '
      'of reach, with several tracks, a transcript, the AI docked and errors on screen', before=link_models, reuse_transcripts=True)
def small_window(r):
    wait(lambda: r.s.run(EDITOR), 20)
    resize(r, 1024, 640)
    close_all(r)
    tab(r, 'captions')
    audit(r, 'an empty project')
    foot = r.s.run(GENERATE)
    r.s.run("const lines = document.querySelector('[data-library-pane] [aria-label=Lines] [tabindex=\"0\"], [data-library-pane] [aria-label=Lines] button'); lines.focus()")
    toast(r, READ)
    audit(r, 'an error over Captions')
    toast(r, 'The song is shorter than the video.', 'warning')
    toast(r, FULL)
    r.shot('errors')
    audit(r, 'three notices over Captions')
    r.check('the footer stays where it was', r.s.run(GENERATE) == foot, [foot, r.s.run(GENERATE)])
    r.check('the control the keyboard is on stays in view', r.s.run("""const f = document.activeElement.getBoundingClientRect(), t = [...document.querySelectorAll('[data-toast]')].at(-1).getBoundingClientRect();
        return [document.activeElement.closest('[aria-label=Lines]') !== null, f.top >= 48, f.bottom <= t.top, f.top, f.bottom, t.top]""")[:3] == [True] * 3)
    r.check('only the newest notice shows', r.s.run(VISIBLE_TOASTS) == [FULL], r.s.run(VISIBLE_TOASTS))
    r.s.run("document.querySelector('[data-toast] button[aria-expanded]:not([hidden] *)').click()")
    r.check('its count opens the others', wait(lambda: len(r.s.run(VISIBLE_TOASTS)) == 3, 3), r.s.run(VISIBLE_TOASTS))
    r.shot('errors-open')
    r.s.run("document.querySelector('section[aria-label=Timeline]').dispatchEvent(new PointerEvent('pointerdown', {bubbles: true}))")
    r.check('a press elsewhere puts them away', wait(lambda: r.s.run(VISIBLE_TOASTS) == [FULL], 3), r.s.run(VISIBLE_TOASTS))
    r.key('F8')
    r.key('Escape')
    r.key('Escape')
    r.check('Esc goes through them and leaves the oldest error on screen, with the keyboard on it',
            wait(lambda: r.s.run(VISIBLE_TOASTS) == [READ], 3) and r.s.run("return !!document.activeElement.closest('[data-toast]')"), r.s.run(VISIBLE_TOASTS))
    clear_toasts(r)

    rail = r.s.run(RAIL)
    r.check("each of the rail's labels is nearer to its own icon than to the next one", len(rail) == 10 and all(t['height'] >= 40 and (t['after'] is None or t['after'] >= t['inside'] + 4) for t in rail), rail)

    r.import_media(FIXTURES / 'talk.mp4', FIXTURES / 'wide.mp4', FIXTURES / 'music.mp3')
    r.add_clip('talk.mp4')
    r.add_clip('wide.mp4')
    music = r.s.run(f"return {ST}.snap.project.assets.find((a) => a.name === 'music.mp3').id")
    r.s.call('window.__nuzky.store.getState().edit(arguments[0])', {'type': 'addClip', 'assetId': music, 'startUs': 0, 'trackId': None})
    r.s.call('window.__nuzky.store.getState().edit(arguments[0])', {'type': 'addText', 'startUs': 1000000, 'text': 'AIRTIME', 'style': {'fontSize': 120, 'color': '#ffffff'}})
    r.s.run(f'{ST}.select([]); {ST}.seek(1500000)')
    clear_toasts(r)
    whole = r.s.run("""const box = document.querySelector('[data-timeline]').getBoundingClientRect();
        return [...document.querySelectorAll('[data-track-id]')].map((t) => t.getBoundingClientRect()).map((t) => t.top >= box.top + 37 && t.bottom <= box.bottom)""")
    r.check('three tracks show whole', whole == [True] * 3, whole)
    for name in TABS:
        tab(r, name)
        audit(r, name)
        toast(r, READ)
        audit(r, f'{name} with an error')
        clear_toasts(r)
    for track in r.state()['tracks']:
        r.s.run(f'{ST}.select([arguments[0]])', track['clips'][0]['id'])
        time.sleep(0.4)
        audit(r, f"the inspector of the clip on {track['id']}")
    r.s.run(f'{ST}.select([]); document.activeElement?.blur()')
    left = "return Math.round(document.querySelector('section[aria-label=Timeline]').getBoundingClientRect().left)"
    before = r.s.run(left)
    for name, enter, leave in (
            ('Voiceover', "document.querySelector('[data-voiceover-button]').click()", "document.querySelector('[data-voiceover-button]').click()"),
            ('the cover editor', "window.__nuzky.cover.setState({open: 'cover_9x16'})", 'window.__nuzky.cover.setState({open: null})')):
        r.s.run(enter)
        time.sleep(0.6)
        toast(r, READ)
        audit(r, f'{name} with an error')
        r.check(f'{name} leaves the timeline where it was', r.s.run(left) == before, [before, r.s.run(left)])
        clear_toasts(r)
        r.s.run(leave)
    r.s.run('window.__nuzky.reels.setState({open: true})')
    time.sleep(0.6)
    r.shot('reels')
    audit(r, 'choosing reels')
    r.s.run('window.__nuzky.reels.setState({open: false})')

    tab(r, 'transcript')
    r.s.run("document.querySelector('[data-transcribe]').click()")
    words = "return document.querySelectorAll('[role=listbox][aria-label=Transcript] [data-t]').length"
    r.check('the transcript shows the words', wait(lambda: (r.s.run(words, retries=3) or 0) > 12, 300, 1))
    clear_toasts(r)
    # The first press gives the words the keyboard; the word must stay under the pointer, or the press picks another.
    press = """const at = () => Math.round(w.getBoundingClientRect().top), w = document.querySelector('[role=listbox][aria-label=Transcript] [data-t]');
        document.activeElement?.blur(); const before = at();
        for (const type of ['pointerdown', 'pointerup']) w.dispatchEvent(new PointerEvent(type, {bubbles: true, button: 0, isPrimary: true}));
        return [before, at()]"""
    moved = r.s.run(press)
    r.check('a press on a word leaves the text where it is', moved[0] == moved[1], moved)
    time.sleep(0.4)
    toast(r, READ)
    r.shot('transcript-error')
    audit(r, 'a transcript with a word selected and an error')
    bar = r.s.run("""const b = [...document.querySelectorAll('[data-below-toasts] button')].find((b) => b.textContent.trim() === 'Delete')?.getBoundingClientRect();
        const pane = document.querySelector('[data-library-pane]').getBoundingClientRect(); return b && [b.top, b.bottom, pane.bottom]""")
    r.check('Delete stays whole under the error', bar and bar[1] <= bar[2], bar)
    words = r.s.run("""const list = document.querySelector('[role=listbox][aria-label=Transcript]').getBoundingClientRect(); return Math.round(list.height)""")
    r.check('two lines of the transcript or more stay in view', words >= 72, words)
    clear_toasts(r)

    set_ai(r, True)
    r.s.run('window.__nuzky.store.setState({libraryOpen: false})')
    toast(r, READ)
    r.shot('ai-error')
    audit(r, 'the AI docked, with an error')
    over = r.s.run("""const box = (q) => document.querySelector(q).getBoundingClientRect(); return box('[data-toast]:not([hidden])').bottom <= box('[data-preview-frame]').top""")
    r.check('the video makes room for the error', over)
    # Beside the panel in each of its places, the error keeps to the preview's column and stays readable.
    beside = """const box = (q) => document.querySelector(q).getBoundingClientRect(), t = box('[data-toast]:not([hidden])'), p = box('section[aria-label=Preview]');
        return [t.left >= p.left && t.right <= p.right && t.height <= 60, t.left, t.right, p.left, p.right]"""
    r.s.run('window.__nuzky.reels.setState({open: true})')
    time.sleep(0.5)
    found = r.s.run(beside)
    r.check('choosing reels, with the AI in the shared column, the error stays beside it', found[0], found)
    r.s.run('window.__nuzky.reels.setState({open: false})')
    resize(r, 1280, 680)
    for place in ('left', 'right'):
        r.s.run('window.__nuzky.dock.setState({mode: arguments[0]})', place)
        time.sleep(0.5)
        found = r.s.run(beside)
        r.check(f'at 1280 x 680 with the AI docked {place}, the error stays over the preview', found[0], found)
    resize(r, 1024, 640)
    set_ai(r, False)
    r.s.run('window.__nuzky.store.setState({exportOpen: true})')
    time.sleep(0.6)
    audit(r, 'Export')
    close_all(r)
    r.s.run('window.__nuzky.openSettings()')
    time.sleep(0.6)
    audit(r, 'Settings')
    close_all(r)
    r.s.run("window.__nuzky.store.setState({view: 'home'})")
    time.sleep(0.8)
    r.shot('home-error')
    audit(r, 'the home screen, with an error')
