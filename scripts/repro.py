#!/usr/bin/env python3
"""Runs the end-to-end flows in tests/e2e/ in the real desktop app and keeps the proof: screenshots, logs
and result.json under tmp-test/repro/<flow>/.

    python3 scripts/repro.py --list         flows and what they prove
    python3 scripts/repro.py edit export    run flows; exit code 1 when a check fails
    python3 scripts/repro.py --all          every flow but those that only measure speed

A new flow is a file in tests/e2e/ with a function decorated with @flow; this script finds it.
Each flow gets fresh data, cache and runtime directories, so the app never opens the user's projects or
joins their running Nuzky. On Linux it runs inside headless gamescope with D-Bus switched off, so no window,
dialog or notification reaches the desktop. On macOS the app keeps its window off every screen and never
becomes the active app (src-tauri/src/test_bridge.rs). On Windows its window opens on the desktop, so run it
where nobody works; input goes to the webview, not the screen. The window is as large as in full screen on a
person's display (WINDOW in tests/e2e/harness.py). Media and models come from scripts/fixtures.sh.

Needs Pillow and numpy, on Linux gamescope, WebKitWebDriver and python-xlib, and on Windows the Edge WebDriver
and FFmpeg that scripts/setup-windows-deps.ps1 sets up in the same PowerShell. On Linux the flows run in
NUZKY_REPRO_JOBS headless sessions side by side (2 by default).
Runs of several checkouts go side by side too, one for every six processors of the machine, and a further one waits
for a place. Each place has its own ports for Vite and the WebDriver, and a port that something else holds, such as
a dev server, is passed over. Flows that measure speed or how evenly frames come, or that use the person's own
clipboard on macOS and Windows, wait for every place, so nothing runs beside them, as does a run with
NUZKY_REPRO_ALONE=1. On Windows, whose webview takes the debugging port 4445, there is one place.
"""
import importlib, itertools, json, os, shutil, signal, subprocess, sys, time
from pathlib import Path

if sys.platform == 'win32' and not sys.flags.utf8_mode:
    # Windows' code page, such as cp1250 on a Czech system, can neither print the flows' text nor read the app's
    # UTF-8 files.
    sys.exit(subprocess.run([sys.executable, '-X', 'utf8', *sys.argv]).returncode)
sys.dont_write_bytecode = True
TESTS = Path(__file__).resolve().parent.parent / 'tests'
sys.path.insert(0, str(TESTS))
from e2e.harness import ALIGN_MODELS, DEBUG_PORT, DRIVER, DRIVER_PORT, FIXTURES, FLOWS, LINUX, MACOS, MODELS, OUT, RELEASE, ROOT, WINDOW, WINDOWS, port_busy, run_flow, start, started, stop  # noqa: E402

for module in sorted(p.stem for p in (TESTS / 'e2e').glob('*.py') if p.stem != 'harness'):
    importlib.import_module(f'e2e.{module}')


# --- Entry point ------------------------------------------------------------------------------------------

def locked(path):
    """The open file that holds an exclusive lock on `path` until it is closed, or None while another process has it."""
    lock = open(path, 'w')
    try:
        if WINDOWS:
            import msvcrt
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return lock
    except OSError:
        lock.close()
        return None


def wait_for(take, message):
    if not (taken := take()):
        print(message, flush=True)
        while not (taken := take()):
            time.sleep(1)
    return taken


class Places:
    """The machine's places for UI runs. A run holds one, or every place when nothing may run beside it."""
    def __init__(self):
        # Kept with the build dependencies, since a terminal running the app may have its own XDG_RUNTIME_DIR.
        folder = Path.home() / '.cache/nuzky/deps'
        folder.mkdir(parents=True, exist_ok=True)
        count = 1 if WINDOWS else max(1, (os.cpu_count() or 1) // 6)
        self.paths = [folder / ('repro.lock' if n == 0 else f'repro-{n}.lock') for n in range(count)]
        self.held = {}

    def _take(self, n):
        if n not in self.held and (lock := locked(self.paths[n])):
            self.held[n] = lock
        return n in self.held

    def take(self, alone):
        self.leave()
        message = 'Other UI runs use the app on this machine; this one starts when there is a place for it.'
        if alone:
            for n in range(len(self.paths)):
                wait_for(lambda: self._take(n), message)
        else:
            wait_for(lambda: any(self._take(n) for n in range(len(self.paths))), message)
        return min(self.held)

    def leave(self):
        for lock in self.held.values():
            lock.close()
        self.held.clear()


def free_ports(first, place, count=1):
    """`count` ports nothing listens on, out of the twenty that belong to `place`."""
    ports = list(itertools.islice((port for port in range(first + 20 * place, first + 20 * place + 20) if not port_busy(port)), count))
    if len(ports) < count:
        sys.exit(f'no free port from {first + 20 * place} to {first + 20 * place + 19}')
    return ports


def preflight(names):
    tools = ('gamescope', 'ffmpeg', 'npx') if LINUX else ('ffmpeg', 'npx')
    problems = [f'{tool} is missing' for tool in tools if not shutil.which(tool)]
    problems += [] if MACOS else [f'{path} is missing' for path in (DRIVER,) if not Path(path).exists()]
    problems += ['FFMPEG_DIR is not set: run scripts/setup-windows-deps.ps1 in this PowerShell'] if WINDOWS and not os.environ.get('FFMPEG_DIR') else []
    packages = (('PIL', 'Pillow'), ('numpy', 'numpy')) + ((('Xlib', 'python-xlib'),) if LINUX else ())
    for module, package in packages:
        try:
            __import__(module)
        except ImportError:
            problems.append(f'Python package {package} is missing')
    if (not (FIXTURES / 'talk.mp4').exists() or not all((MODELS / f).exists() for f in ALIGN_MODELS) or ('captions' in names and not (MODELS / 'ggml-small.bin').exists())
            or ('first-reel' in names and not all((FIXTURES / f).exists() for f in (
                'first-reel.mov', 'xdg/data/nuzky/models/ggml-large-v3-turbo-q5_0.bin')))):
        problems.append('test media or models are missing: run scripts/fixtures.sh')
    for name in names:
        needs = FLOWS[name][2].needs
        if needs and (missing := needs()):
            problems.append(f'{name}: {missing}')
    return problems


def main(args):
    if not args or args == ['--list']:
        print('Flows (python3 scripts/repro.py <flow>... | --all):\n')
        for name, (description, _, _) in FLOWS.items():
            print(f'  {name:<12} {description}')
        return 0
    names = [n for n, (_, _, fn) in FLOWS.items() if not fn.manual] if args == ['--all'] else args
    unknown = [n for n in names if n not in FLOWS]
    if unknown:
        print(f'Unknown flow: {", ".join(unknown)}. Run python3 scripts/repro.py --list.', file=sys.stderr)
        return 2
    # The optimised build has only the app, not the CLI the other flows run.
    if RELEASE and any(not FLOWS[n][2].manual for n in names):
        speed = ', '.join(n for n, (_, _, fn) in FLOWS.items() if fn.manual)
        print(f'NUZKY_REPRO_RELEASE=1 runs only the flows that measure speed, named: {speed}.', file=sys.stderr)
        return 2
    # A stop request (Ctrl+C in a terminal, SIGTERM from a timeout) unwinds through the cleanup below, so Vite,
    # WebKitWebDriver and the app do not keep running and holding their ports.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    if os.environ.get('NUZKY_REPRO_INNER') == '1':
        # The sessions side by side take the flows in this order, each flow once: the first to create its claim runs it.
        for name in names:
            try:
                os.close(os.open(OUT / '.claims' / name, os.O_CREAT | os.O_EXCL))
            except FileExistsError:
                continue
            run_flow(name)
        return 0
    OUT.mkdir(parents=True, exist_ok=True)
    _checkout = wait_for(lambda: locked(OUT / '.lock'), 'Another UI run writes to tmp-test/repro of this checkout; this one starts when it ends.')
    # Linux runs the flows in several headless gamescope sessions side by side, which share one Vite; each flow
    # waits mostly on the app and real time.
    alone = [name for name in names if FLOWS[name][2].alone or FLOWS[name][2].manual or os.environ.get('NUZKY_REPRO_ALONE') == '1']
    beside = [name for name in names if name not in alone]
    jobs = max(1, min(int(os.environ.get('NUZKY_REPRO_JOBS', '2')), len(beside))) if LINUX else 1
    problems = preflight(names)
    if problems:
        print('repro cannot run:\n  ' + '\n  '.join(problems), file=sys.stderr)
        return 1
    if MACOS:
        # The same build scripts/check.sh makes, against Homebrew's FFmpeg as docs/BUILDING.md describes.
        brew = lambda formula: subprocess.run(['brew', '--prefix', formula], capture_output=True, text=True).stdout.strip()
        os.environ.setdefault('PKG_CONFIG_PATH', brew('ffmpeg@8') + '/lib/pkgconfig')
    if not WINDOWS:
        subprocess.run(['bash', 'scripts/seed-target.sh'], cwd=ROOT, check=True)
    # The programs the flows run, without the workspace's test programs. Naming one small test makes cargo
    # resolve the features `cargo test` does; without it, cargo would build Tauri and others a second time.
    # NUZKY_REPRO_RELEASE=1 builds and runs the optimised app instead, for the flows that measure speed. Its app crate
    # keeps a debug build's test hooks, which drive it, and the pages still come from Vite.
    build = (['cargo', 'build', '--locked', '--release', '-p', 'nuzky-app', '--config',
              'profile.release.package.nuzky-app.debug-assertions=true'] if RELEASE
             else ['cargo', 'build', '--locked', '--workspace', '--bins', '--test', 'analysis'])
    subprocess.run(build, cwd=ROOT, check=True)
    # The debug app opens ONNX Runtime from the build dependencies when covers run.
    subprocess.run(['node', 'scripts/fetch-onnxruntime.mjs'], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    # The longest flows of the last run start first, so none of them is left running alone at the end.
    last = {}
    for name in names:
        result_file = OUT / name / 'result.json'
        last[name] = json.loads(result_file.read_text()).get('seconds', 0) if result_file.exists() else 0
        result_file.unlink(missing_ok=True)
    shutil.rmtree(OUT / '.claims', ignore_errors=True)
    (OUT / '.claims').mkdir(parents=True)
    where, log_name = ('in headless gamescope', 'gamescope') if LINUX else ('off screen' if MACOS else 'on the desktop', 'flows')
    logs = ', '.join(f'tmp-test/repro/{log_name}-{job}.log' for job in range(jobs)) if jobs > 1 else f'tmp-test/repro/{log_name}.log'
    print(f'Running {", ".join(names)} {where}{f" in {jobs} sessions" if jobs > 1 else ""}; the output goes to {logs}', flush=True)
    group = {'creationflags': subprocess.CREATE_NEW_PROCESS_GROUP} if WINDOWS else {'start_new_session': True}
    places, runners, vite = Places(), [], None
    try:
        for batch, sessions in ((beside, min(jobs, len(beside))), (alone, 1)):
            if not batch:
                continue
            place = places.take(alone=batch is alone)
            if WINDOWS and port_busy(DEBUG_PORT):
                print(f'port {DEBUG_PORT} is in use by another session', file=sys.stderr)
                return 1
            if not vite:
                vite_port, = free_ports(1420, place)
                vite = start([shutil.which('npx'), 'vite', '--port', str(vite_port), '--strictPort'], OUT / 'vite.log')
                if not started(vite, vite_port, 30):
                    print('Vite did not start, see tmp-test/repro/vite.log', file=sys.stderr)
                    return 1
            driver_ports = free_ports(DRIVER_PORT, place, sessions)
            inner = [sys.executable, '-X', 'utf8', __file__, *sorted(batch, key=lambda name: -last[name])]
            for job in range(sessions):
                log = open(OUT / (f'{log_name}-{job}.log' if jobs > 1 else f'{log_name}.log'), 'a' if runners and batch is alone else 'w')
                env = dict(os.environ, NUZKY_REPRO_INNER='1', NUZKY_REPRO_DRIVER_PORT=str(driver_ports[job]), NUZKY_DEV_PORT=str(vite_port))
                runners.append(subprocess.Popen(['gamescope', '--backend', 'headless', '-W', str(WINDOW[0]), '-H', str(WINDOW[1]), '--', *inner] if LINUX else inner,
                                                cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, **group))
            for runner in runners:
                runner.wait()
    finally:
        for runner in runners:
            if runner.poll() is None:
                stop(runner, timeout=20)
        if vite:
            stop(vite)
    failed = []
    for name in names:
        result_file = OUT / name / 'result.json'
        result = json.loads(result_file.read_text()) if result_file.exists() else None
        print(f"\n{'passed' if result and result['passed'] else 'FAILED'}  {name}  tmp-test/repro/{name}/")
        for check in result['checks'] if result else []:
            detail = '' if check['ok'] or check['detail'] is None else f": {check['detail']}"
            print(f"  {'ok  ' if check['ok'] else 'FAIL'} {check['check']}{detail}")
        if not result or result['error']:
            print('  ' + (result['error'] if result else f'no result; see {logs}').strip().replace('\n', '\n  '))
        failed += [] if result and result['passed'] else [name]
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
