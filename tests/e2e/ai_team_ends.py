import json, time

from e2e.ai_panel import alive, bridges, runs, send, setup
from e2e.ai_team import TEAM, choose, copies, left, open_panel
from e2e.diagnostics import app_pid, restart
from e2e.harness import WINDOWS, close_window, flow, kill_hard, leave_editor, wait


def at_work(r):
    """Three agents at work on their copies, and the project as the first one left it."""
    open_panel(r)
    choose(r, 3, 'Different looks')
    r.key('Escape')
    send(r, 'This will take long')
    working = lambda: (t := r.s.run(TEAM)) and not t['ended'] and all('steps' in m['items'] for m in t['members'])
    r.check('three agents work on copies', wait(working, 30) and wait(lambda: len(bridges(r)) == 4, 10) and len(copies(r)) == 1, r.s.run(TEAM))
    return r.state()['tracks']


def processes(r):
    return [pid for pid in [run['pid'] for run in runs(r)] + [b['bridge'] for b in bridges(r)] if alive(pid)]


@flow('ai_team_crash', 'Nuzky killed while three agents work: their processes end, and the next start removes their copies and opens '
      'the project as the first agent left it, without a question', before=setup)
def ai_team_crash(r):
    tracks = at_work(r)
    kill_hard(app_pid(r))
    if not WINDOWS:
        r.check('their processes end within seconds', wait(lambda: processes(r) == [], 8), processes(r))
    restart(r)
    r.check('the project is as the first agent left it', wait(lambda: r.state()['tracks'] == tracks, 10), r.state()['tracks'])
    r.check('nothing asks about an unfinished edit', not r.s.run('return window.__nuzky.store.getState().snap.recovery'))
    r.check('their copies are gone', wait(lambda: copies(r) == [], 10), copies(r))
    r.shot('after')


@flow('ai_team_quit', 'Quitting while three agents work ends their processes, removes their copies and keeps the project', before=setup)
def ai_team_quit(r):
    at_work(r)
    project = r.work / 'data/nuzky/projects/panel.nuzky'
    leave_editor(r)
    pid = app_pid(r)
    close_window()
    r.check('Nuzky quits', wait(lambda: not alive(pid), 15), pid)
    r.check('and leaves no agent and no copy', left(r) == [], left(r))
    r.check('the project keeps the shared cut and is whole', len(json.loads(project.read_text())['tracks'][0]['clips']) == 2
            and not project.with_name(project.name + '.checkpoint.json').exists(), project.read_text()[:200])
