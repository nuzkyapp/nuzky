"""Settings › General, Terminal: Add makes `nuzky` in the user's terminal run this copy, Remove takes it back, and another
program called nuzky stays as it is."""
import os, subprocess

from e2e.harness import WINDOWS, flow, press, wait

ROW = "document.querySelector('[data-settings] [data-setting=terminal]')"
TEXT = f"return {ROW}?.innerText ?? ''"
BUTTON = f"return {ROW}?.querySelector('button')?.innerText ?? null"
THEIRS = '#!/bin/sh\necho mine\n'


def folder(r):
    """The command goes to a folder of this run, never where the user's own terminal looks."""
    (r.work / 'bin').mkdir(parents=True)
    r.env['NUZKY_COMMAND_DIRS'] = str(r.work / 'bin')


def reopen(r):
    r.s.run("document.querySelector('[data-settings] button[aria-label=Close]')?.click()")
    wait(lambda: not r.s.run("return !!document.querySelector('[data-settings]')"), 5)
    r.s.call("window.__nuzky.openSettings('general')")
    wait(lambda: 'Looking' not in (r.s.run(TEXT) or 'Looking'), 10)
    r.s.run(f"{ROW}.scrollIntoView({{block: 'center'}})")


def push(r):
    r.s.run(f"{ROW}.querySelector('button').focus()")
    press('Return')


@flow('terminal_command', 'Settings › General adds the nuzky command to the terminal and removes it, runs this copy with it, '
      'and leaves another program called nuzky alone', before=folder, needs=lambda: 'a Unix shell' if WINDOWS else None)
def terminal_command(r):
    command = r.work / 'bin/nuzky'
    reopen(r)
    r.check('Terminal offers to add the command', r.s.run(BUTTON) == 'Add', r.s.run(TEXT))
    r.shot('terminal-missing')
    push(r)
    r.check('Add puts it there and says where it is', wait(lambda: r.s.run(BUTTON) == 'Remove', 10) and 'Runs this Nuzky' in r.s.run(TEXT), r.s.run(TEXT))
    r.shot('terminal-ready')
    made = subprocess.run([command, 'new', 'made.nuzky'], cwd=r.work, env={**os.environ, **r.env}, capture_output=True, text=True)
    r.check('it runs from a terminal, in the folder it was started in', made.returncode == 0 and (r.work / 'made.nuzky').exists(), made.stderr)
    push(r)
    r.check('Remove takes it away', wait(lambda: r.s.run(BUTTON) == 'Add', 10) and not command.exists(), r.s.run(TEXT))

    command.write_text(THEIRS)
    command.chmod(0o755)
    reopen(r)
    r.check('another program of that name is named and gets no button', r.s.run(BUTTON) is None and 'Another program' in r.s.run(TEXT), r.s.run(TEXT))
    r.check('and it stays as it was', command.read_text() == THEIRS)
    r.shot('terminal-another-program')
