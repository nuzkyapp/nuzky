
from e2e.harness import wait, webdriver

# Nulls while the editor is still drawing after a reload.
SIZES = """const width = (e) => e ? Math.round(e.getBoundingClientRect().width) : null;
const timeline = document.querySelector('section[aria-label=Timeline]');
return {library: width(document.querySelector('[data-library-pane]')),
        rail: width(document.querySelector('[role=tablist][aria-label=Library]')),
        inspector: width(document.querySelector('aside[aria-label=Inspector]')),
        preview: width(document.querySelector('section[aria-label=Preview]')),
        timeline: timeline ? Math.round(timeline.getBoundingClientRect().height) : null,
        window: [window.innerWidth, window.innerHeight]};"""
GAP = "document.querySelector(`[role=separator][aria-label='Resize ${arguments[0]}']`)"
DRAG = GAP + """; const b = s.getBoundingClientRect();
const at = (type, dx, dy) => new PointerEvent(type, {bubbles: true, button: 0, pointerId: 1,
  clientX: b.left + b.width / 2 + dx, clientY: b.top + b.height / 2 + dy});
s.dispatchEvent(at('pointerdown', 0, 0));
window.dispatchEvent(at('pointermove', arguments[1], arguments[2]));
window.dispatchEvent(at('pointerup', arguments[1], arguments[2]));"""


def sizes(r):
    return r.s.run(SIZES, retries=3)


def drag(r, what, dx, dy=0):
    r.s.run('const s = ' + DRAG, what, dx, dy)


def resize(r, width, height):
    webdriver('POST', r.s.path + '/window/rect', {'width': width, 'height': height})
    return wait(lambda: sizes(r)['window'] == [width, height], 5)
