"""Nuzky keeps the computer from going to sleep while it exports, transcribes or its AI agent edits, and lets it sleep
again as soon as the last of them ends, is stopped or fails. What keeps it awake is read from the system itself."""
import ctypes, re, shutil, subprocess, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from e2e.ai_panel import click, idle, panel, send, setup_jobs
from e2e.diagnostics import app_pid
from e2e.harness import LINUX, MACOS, WINDOWS, flow, kill_hard, wait

START_EXPORT = 'window.__nuzky.api.startExport(arguments[0], arguments[1], arguments[2], arguments[3])'
START_TRANSCRIPT = 'window.__nuzky.api.startTranscript(arguments[0], arguments[1], arguments[2], false, arguments[3])'
REASON = 'Finishing an export, a transcription or an AI edit'
JOBS = "return Object.values(window.__nuzky.store.getState().jobs).map((j) => ({id: j.id, kind: j.kind, status: j.status}))"


def needs():
    if LINUX and not shutil.which('systemd-inhibit'):
        return 'systemd-inhibit, which lists what keeps the computer awake'
    if WINDOWS and not ctypes.windll.shell32.IsUserAnAdmin():
        return 'an administrator, as only one sees what keeps Windows awake (powercfg /requests)'
    return None


def holds(r, pid=None):
    """What keeps the computer from sleeping for this run's app, or the process `pid`, as the system lists it: the
    hold of the work by its reason, as on macOS the flows' test bridge keeps an assertion of its own."""
    pid = pid or app_pid(r)
    if pid is None:
        return []
    if LINUX:
        listed = subprocess.run(['systemd-inhibit', '--list', '--no-pager', '--no-legend'], capture_output=True, text=True, check=True).stdout
        return [line for line in listed.splitlines() if line.split()[:1] == ['Nuzky'] and line.split()[3] == str(pid) and REASON in line]
    if MACOS:
        listed = subprocess.run(['pmset', '-g', 'assertions'], capture_output=True, text=True, check=True).stdout
        return [line.strip() for line in listed.splitlines()
                if re.match(rf'\s*pid {pid}\(', line) and f'PreventUserIdleSystemSleep named: "{REASON}"' in line]
    listed = subprocess.run(['powercfg', '/requests'], capture_output=True, text=True, check=True).stdout
    system = listed.split('SYSTEM:', 1)[-1].split('AWAYMODE:', 1)[0]
    return [line.strip() for line in system.splitlines() if REASON in line]


def listing(r, name):
    """Keeps the system's whole list beside the flow's screenshots, for the pull request."""
    command = ['pmset', '-g', 'assertions'] if MACOS else ['powercfg', '/requests'] if WINDOWS else ['systemd-inhibit', '--list', '--no-pager']
    (r.work / f'{name}.txt').write_text(subprocess.run(command, capture_output=True, text=True).stdout)


class Models:
    """Answers the speech model's download only once the flow says so, and then with an error."""
    def __init__(self):
        self.asked, self.answer = threading.Event(), threading.Event()
        models = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                models.asked.set()
                models.answer.wait(60)
                self.send_error(503)

            def log_message(self, *args):
                pass

        self.http = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        threading.Thread(target=self.http.serve_forever, daemon=True).start()


def before(r):
    setup_jobs(r)
    r.models = Models()
    r.env['NUZKY_MODEL_URL'] = f'http://127.0.0.1:{r.models.http.server_port}'


def job(r, id):
    return next((j for j in r.s.run(JOBS) if j['id'] == id), None)


def status(r, id):
    return (job(r, id) or {}).get('status')


@flow('awake', 'The computer stays awake while Nuzky exports, transcribes or its AI agent edits, one hold for all of them, '
      'and may sleep again once the last one is done, stopped or fails; an idle or playing editor keeps nothing awake', before=before, needs=needs)
def awake(r):
    epoch = r.state()['epoch']
    r.check('the project opens with its sound prepared', wait(lambda: all(j['status'] != 'running' for j in r.s.run(JOBS)), 60), r.s.run(JOBS))
    r.check('an open project keeps nothing awake', not holds(r), holds(r))
    r.s.run('document.body.focus()')
    r.key(' ')
    playing = wait(lambda: r.s.run('return window.__nuzky.store.getState().playing'), 5)
    time.sleep(1)
    r.check('nor does playback', playing and not holds(r), {'playing': playing, 'holds': holds(r)})
    r.key(' ')
    wait(lambda: not r.s.run('return window.__nuzky.store.getState().playing'), 5)

    started = r.s.call(START_EXPORT, str(r.work / 'done.mp4'), {'resolution': 1080, 'fps': 30, 'quality': 'small'}, epoch, False)
    export = started.get('value')
    held = wait(lambda: holds(r), 10, 0.1)
    r.check('an export keeps the computer awake', started['ok'] and held, {'export': started, 'holds': held})
    listing(r, 'exporting')
    r.shot('exporting')
    r.check('the export finishes', wait(lambda: status(r, export) == 'done', 300), job(r, export))
    r.check('once it is done the computer may sleep again', wait(lambda: not holds(r), 5), holds(r))
    listing(r, 'exported')

    started = r.s.call(START_EXPORT, str(r.work / 'cancelled.mp4'), {'resolution': 2160, 'fps': 60, 'quality': 'high'}, epoch, False)
    export = started.get('value')
    r.check('a long export keeps it awake', started['ok'] and wait(lambda: holds(r), 10, 0.1), started)
    r.s.call('window.__nuzky.api.cancelJob(arguments[0])', export)
    r.check('stopping the export lets it sleep within seconds', wait(lambda: status(r, export) == 'cancelled', 10)
            and wait(lambda: not holds(r), 5), {'export': job(r, export), 'holds': holds(r)})

    # A transcription that waits for its speech model, and an export beside it.
    started = r.s.call(START_TRANSCRIPT, 'small', 'en', False, epoch)
    transcript = started.get('value')
    r.check('a transcription downloading its model keeps it awake', started['ok'] and r.models.asked.wait(30)
            and wait(lambda: holds(r), 10, 0.1), {'transcript': started, 'holds': holds(r)})
    started = r.s.call(START_EXPORT, str(r.work / 'beside.mp4'), {'resolution': 2160, 'fps': 60, 'quality': 'high'}, epoch, False)
    export = started.get('value')
    time.sleep(1)
    both = holds(r)
    r.check('an export beside it shares the one hold', started['ok'] and status(r, export) == 'running'
            and status(r, transcript) == 'running' and len(both) == 1, {'jobs': r.s.run(JOBS), 'holds': both})
    r.s.call('window.__nuzky.api.cancelJob(arguments[0])', export)
    wait(lambda: status(r, export) == 'cancelled', 10)
    time.sleep(1)
    r.check('stopping the export keeps it awake for the transcription', status(r, transcript) == 'running' and holds(r),
            {'jobs': r.s.run(JOBS), 'holds': holds(r)})
    r.models.answer.set()
    r.check('the model download fails, and so the transcription', wait(lambda: status(r, transcript) == 'failed', 30), job(r, transcript))
    r.check('after that failure the computer may sleep again', wait(lambda: not holds(r), 5), holds(r))

    r.key('j', ctrlKey=True)
    wait(lambda: panel(r), 5)
    wait(lambda: r.s.run('return window.__nuzky.agent.getState().agents'), 10)
    send(r, 'slow edit please')
    r.check('the AI agent keeps it awake while it edits', wait(lambda: r.state()['aiRun'] and holds(r), 15),
            {'aiRun': r.state()['aiRun'], 'holds': holds(r)})
    r.shot('agent-editing')
    click(r, 'Stop')
    r.check('stopping the agent lets it sleep within seconds', wait(lambda: not r.state()['aiRun'], 5) and wait(lambda: not holds(r), 5)
            and idle(r), holds(r))

    started = r.s.call(START_EXPORT, str(r.work / 'crashed.mp4'), {'resolution': 2160, 'fps': 60, 'quality': 'high'}, epoch, False)
    pid = app_pid(r)
    r.check('one more export keeps it awake', started['ok'] and wait(lambda: holds(r, pid), 10, 0.1), started)
    kill_hard(pid)
    r.check('a crash in the middle lets it sleep at once', wait(lambda: not holds(r, pid), 5), holds(r, pid))
