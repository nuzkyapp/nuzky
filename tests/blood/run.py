"""Journeys through the whole Blood app: its window, its engine and real media, each with a home and a data folder of its own.

    scripts/blood-app.sh nz.nuzky_dev <folder>/Nuzky.app
    python3 tests/blood/run.py <folder>/Nuzky.app              all of them, three side by side
    python3 tests/blood/run.py <folder>/Nuzky.app killed cut   some of them
    python3 tests/blood/run.py --list

It builds nothing, opens no window, plays no sound and reaches no network. One line a journey; a journey that fails leaves its
folder with what it said, the window and its words. Media and models come from scripts/fixtures.sh. Needs Pillow, numpy and FFmpeg."""
import concurrent.futures
import importlib
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import traceback

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
FILES = ("editing", "watching", "exporting", "export_dialog", "drawing", "home", "talking", "seeing", "sounds", "extras", "agents", "panel", "program", "bugs", "accounts", "first_steps", "versions")
SIDE_BY_SIDE = 3
GOING = set()
SAID = "It took: "


def end(process):
    """Ends a journey with everything it started."""
    for how in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(process.pid, how)
            process.wait(5)
        except (ProcessLookupError, PermissionError, subprocess.TimeoutExpired):
            pass


def run(name, journey, app, out):
    """Runs one journey in a process of its own; answers whether it went well and the line to print."""
    place = out / name
    place.mkdir()
    missing = [m for m in journey["needs"] if not (rig.MODELS / m).exists()]
    if missing:
        return False, f"FAIL {name}: scripts/fixtures.sh has not made {', '.join(missing)}"
    began = time.monotonic()
    env = {**os.environ, "NUZKY_APP": str(app), "NUZKY_JOURNEY": str(place)}
    with open(place / "journey.txt", "wb") as said:
        process = subprocess.Popen([sys.executable, __file__, "--one", name], env=env, stdout=said, stderr=said, stdin=subprocess.DEVNULL, start_new_session=True)
        GOING.add(process)
        try:
            process.wait(journey["limit"])
        except subprocess.TimeoutExpired:
            pass
        end(process)
        GOING.discard(process)
    took = time.monotonic() - began
    lines = (place / "journey.txt").read_text(errors="replace").strip().splitlines() or [""]
    if process.returncode == 0:
        shutil.rmtree(place)
        return True, f"ok   {name} {took:.0f} s: {journey['proves']}{f' ({lines[-1][len(SAID):]})' if lines[-1].startswith(SAID) else ''}"
    why = f"longer than {journey['limit']} s" if took >= journey["limit"] else lines[-1]
    shutil.rmtree(place / "app/data/models", ignore_errors=True)
    return False, f"FAIL {name} {took:.0f} s: {why[:500]} ({place})"


def main(words):
    for name in FILES:
        importlib.import_module(name)
    if words[:1] == ["--one"]:
        signal.signal(signal.SIGTERM, lambda *_: sys.exit("told to stop"))
        try:
            if said := rig.JOURNEYS[words[1]]["run"]():
                print(f"{SAID}{said}")
        except Exception as why:
            traceback.print_exc()
            at = traceback.extract_tb(why.__traceback__)
            at = next((f for f in reversed(at) if f.filename.endswith(tuple(f"/{n}.py" for n in FILES))), at[-1])
            print(f"\n{pathlib.Path(at.filename).name}:{at.lineno}: {' '.join(str(why).split()) or at.line}")
            return 1
        return 0
    if words[:1] == ["--list"]:
        for name, journey in rig.JOURNEYS.items():
            print(f"{name}: {journey['proves']}")
        return 0
    if not words:
        sys.exit(__doc__)
    app, names = pathlib.Path(words[0]).resolve(), words[1:] or list(rig.JOURNEYS)
    if unknown := [n for n in names if n not in rig.JOURNEYS]:
        sys.exit(f"no journey is called {', '.join(unknown)}; --list names them")
    out = pathlib.Path(tempfile.mkdtemp(prefix="nuzky-journeys-", dir="/private/tmp"))
    began, good = time.monotonic(), 0
    together = sorted((n for n in names if not rig.JOURNEYS[n]["alone"]), key=lambda n: -rig.JOURNEYS[n]["limit"])
    alone = [n for n in names if rig.JOURNEYS[n]["alone"]]
    for some, places in ((together, SIDE_BY_SIDE), (alone, 1)):
        with concurrent.futures.ThreadPoolExecutor(places) as pool:
            going = [pool.submit(run, n, rig.JOURNEYS[n], app, out) for n in some]
            try:
                for done in concurrent.futures.as_completed(going):
                    ok, line = done.result()
                    good += ok
                    print(line, flush=True)
            except BaseException:
                pool.shutdown(wait=False, cancel_futures=True)
                for process in list(GOING):
                    end(process)
                raise
    print(f"{good} of {len(names)} in {time.monotonic() - began:.0f} s")
    if good == len(names):
        shutil.rmtree(out)
    return int(good != len(names))


if __name__ == "__main__":
    import rig
    sys.exit(main(sys.argv[1:]))
