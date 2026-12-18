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
where nobody works; input goes to the webview, not the screen. Media and models come from scripts/fixtures.sh.

Needs Pillow and numpy, on Linux gamescope, WebKitWebDriver and python-xlib, and on Windows the Edge WebDriver
and FFmpeg that scripts/setup-windows-deps.ps1 sets up in the same PowerShell. Vite takes port 1420 (the app's
dev URL), the WebDriver 4444 and on Windows the webview's debugging port 4445. On Linux the flows run in
NUZKY_REPRO_JOBS headless sessions side by side (2 by default), whose WebDrivers take 4444 and the ports after it.
Runs on one machine take turns: a second one waits for the first. A port that something else holds, such as a dev
server, stops the run instead of touching it.
"""
import importlib, json, os, shutil, signal, subprocess, sys, time
from pathlib import Path

if sys.platform == 'win32' and not sys.flags.utf8_mode:
    # Windows' code page, such as cp1250 on a Czech system, can neither print the flows' text nor read the app's
    # UTF-8 files.
    sys.exit(subprocess.run([sys.executable, '-X', 'utf8', *sys.argv]).returncode)
sys.dont_write_bytecode = True
TESTS = Path(__file__).resolve().parent.parent / 'tests'
sys.path.insert(0, str(TESTS))
from e2e.harness import DEBUG_PORT, DRIVER, DRIVER_PORT, FIXTURES, FLOWS, LINUX, MACOS, MODELS, OUT, RELEASE, ROOT, WINDOWS, port_busy, run_flow, start, started, stop  # noqa: E402

for module in sorted(p.stem for p in (TESTS / 'e2e').glob('*.py') if p.stem != 'harness'):
    importlib.import_module(f'e2e.{module}')


# --- Entry point ------------------------------------------------------------------------------------------

def take_turn(lock, wait):
    """The machine's one UI run at a time: an exclusive lock on `lock` for as long as this process lives."""
    while True:
        try:
            if WINDOWS:
                import msvcrt
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return True
        except OSError:
            if not wait:
                return False
            time.sleep(1)


def preflight(names, jobs):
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
    if (not (FIXTURES / 'talk.mp4').exists() or ('captions' in names and not (MODELS / 'ggml-small.bin').exists())
            or ('waveform' in names and not (FIXTURES / 'hour.m4a').exists())
            or ('reel' in names and not all((FIXTURES / f).exists() for f in (
                'reel-1.mp4', 'reel-2.mp4', 'reel-3.mp4', 'xdg/data/nuzky/models/ggml-large-v3-turbo-q5_0.bin')))
            or ('first-reel' in names and not all((FIXTURES / f).exists() for f in (
                'first-reel.mov', 'xdg/data/nuzky/models/ggml-large-v3-turbo-q5_0.bin')))):
        problems.append('test media or models are missing: run scripts/fixtures.sh')
    for name in names:
        needs = FLOWS[name][2].needs
        if needs and (missing := needs()):
            problems.append(f'{name}: {missing}')
    ports = (1420,) if MACOS else (1420, DRIVER_PORT, DEBUG_PORT) if WINDOWS else (1420, *range(DRIVER_PORT, DRIVER_PORT + jobs))
    problems += [f'port {port} is in use by another session' for port in ports if port_busy(port)]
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
    # Another session's run holds the ports until it ends; failing on them would waste a whole gate.
    # Kept with the build dependencies, since a terminal running the app may have its own XDG_RUNTIME_DIR.
    locks = Path.home() / '.cache/nuzky/deps'
    locks.mkdir(parents=True, exist_ok=True)
    turn = open(locks / 'repro.lock', 'w')
    if not take_turn(turn, wait=False):
        print('Another UI run uses the app on this machine; this one starts when it ends.', flush=True)
        take_turn(turn, wait=True)
    # Linux runs the flows in several headless gamescope sessions side by side, which share one Vite; each flow
    # waits mostly on the app and real time.
    jobs = max(1, min(int(os.environ.get('NUZKY_REPRO_JOBS', '2')), len(names))) if LINUX else 1
    problems = preflight(names, jobs)
    if problems:
        print('repro cannot run:\n  ' + '\n  '.join(problems), file=sys.stderr)
        return 1
    if MACOS:
        # The same build scripts/check.sh makes, against Homebrew's FFmpeg as docs/BUILDING.md describes.
        brew = lambda formula: subprocess.run(['brew', '--prefix', formula], capture_output=True, text=True).stdout.strip()
        os.environ.setdefault('PKG_CONFIG_PATH', brew('ffmpeg@8') + '/lib/pkgconfig')
        os.environ.setdefault('SDKROOT', subprocess.run(['xcrun', '--sdk', 'macosx', '--show-sdk-path'], capture_output=True,
                                                        text=True).stdout.strip())
        subprocess.run(['bash', 'scripts/seed-target.sh'], cwd=ROOT, check=True)
    # nuzky-analyze recognises an exported file again; with the CLI in the same build it gets the GPU too. Every target
    # of the workspace resolves the features `cargo test` does, so this adds only the app's binary to its build.
    # NUZKY_REPRO_RELEASE=1 builds and runs the optimised app instead, for the flows that measure speed. Its app crate
    # keeps a debug build's test hooks, which drive it, and the pages still come from Vite.
    build = (['cargo', 'build', '--locked', '--release', '-p', 'nuzky-app', '--config',
              'profile.release.package.nuzky-app.debug-assertions=true'] if RELEASE
             else ['cargo', 'build', '--locked', '--workspace', '--all-targets'])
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
    # Checked again here: the port may have been taken while the app was building.
    if port_busy(1420):
        print('port 1420 is in use by another session', file=sys.stderr)
        return 1
    vite = start([shutil.which('npx'), 'vite', '--port', '1420', '--strictPort'], OUT / 'vite.log')
    if not started(vite, 1420, 30):
        stop(vite)
        print('Vite did not start, see tmp-test/repro/vite.log', file=sys.stderr)
        return 1
    where, log_name = ('in headless gamescope', 'gamescope') if LINUX else ('off screen' if MACOS else 'on the desktop', 'flows')
    logs = ', '.join(f'tmp-test/repro/{log_name}-{job}.log' for job in range(jobs)) if jobs > 1 else f'tmp-test/repro/{log_name}.log'
    print(f'Running {", ".join(names)} {where}{f" in {jobs} sessions" if jobs > 1 else ""}; the output goes to {logs}', flush=True)
    inner = [sys.executable, '-X', 'utf8', __file__, *sorted(names, key=lambda name: -last[name])]
    group = {'creationflags': subprocess.CREATE_NEW_PROCESS_GROUP} if WINDOWS else {'start_new_session': True}
    runners = []
    try:
        for job in range(jobs):
            log = open(OUT / (f'{log_name}-{job}.log' if jobs > 1 else f'{log_name}.log'), 'w')
            env = dict(os.environ, NUZKY_REPRO_INNER='1', NUZKY_REPRO_DRIVER_PORT=str(DRIVER_PORT + job))
            runners.append(subprocess.Popen(['gamescope', '--backend', 'headless', '-W', '1440', '-H', '900', '--', *inner] if LINUX else inner,
                                            cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, **group))
        for runner in runners:
            runner.wait()
    finally:
        for runner in runners:
            if runner.poll() is None:
                stop(runner, timeout=20)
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
