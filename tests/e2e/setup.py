"""Parts of Get set up that its flows share."""
import os, signal, subprocess, time

from e2e.diagnostics import CRASHED, TOASTS, app_pid
from e2e.harness import MACOS, WINDOWS, Session, close_window, leave_editor, start_driver, stop, wait

BOX = '[aria-labelledby=setup-title]'
FOCUS_TEXT = """const el = [...document.querySelectorAll(arguments[1] + ' button')].find((b) => b.textContent.trim().startsWith(arguments[0]));
if (!el) return false; el.focus(); return document.activeElement === el;"""
CLICK = """const el = [...document.querySelectorAll(arguments[1] + ' button')].find((b) => b.textContent.trim().startsWith(arguments[0]) || b.getAttribute('aria-label') === arguments[0]);
if (!el) return false; el.click(); return true;"""


def relaunch(r):
    """Starts the app again, with r.env as it is now."""
    if MACOS or WINDOWS:
        # The harness started the app, and the next session starts it again.
        leave_editor(r)
        close_window()
        r.check('the window closes and Nuzky quits', wait(lambda: r.app.poll() is not None, 15))
        r.s.close()
    else:
        # Ending the session would make WebKitWebDriver kill the app, which leaves the crash marker; a SIGTERM ends it
        # as logging out does. A new WebKitWebDriver starts the app with r.env as it is now.
        os.kill(app_pid(r), signal.SIGTERM)
        r.check('Nuzky quits', wait(lambda: app_pid(r) is None, 15))
        # WebKit's network process writes localStorage half a second after a change and finishes after the app ends;
        # stopping the driver's process group before it does would lose the last choices.
        others = lambda: subprocess.run(['pgrep', '-g', str(r.driver.pid)], capture_output=True, text=True).stdout.split()
        r.check("WebKit's own processes end after the app", wait(lambda: others() == [str(r.driver.pid)], 15), others())
        r.s.close()
        stop(r.driver)
        start_driver(r)
    r.s = Session()
    if not wait(lambda: r.s.run('return !!window.__nuzky?.store.getState().snap', retries=3), 60):
        raise RuntimeError('the app did not start again')
    time.sleep(1)
    r.check('after quitting normally the next start says nothing about a crash',
            all(t['text'] != CRASHED for t in r.s.run(TOASTS)), r.s.run(TOASTS))
