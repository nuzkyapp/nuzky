"""Drives the Blood app without a window, sound or the user's data, over the socket of blood/shell/drive.blood.

    with App(program) as app:
        app.open("~/Movies/talk.mp4")
        app.key("Space")
        app.screenshot("/tmp/talk.png")

`python3 tests/blood/app.py <Nuzky.app or folder of blood-app.sh nz.nuzky_dev>` runs the first run: it makes a project of a
video, cuts, undoes, plays, saves, closes and opens it again, and ends with a picture of the window."""
import json
import os
import pathlib
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time


class Failed(Exception):
    pass


class App:
    def __init__(self, program, folder=None, env=None, first_launch=False):
        """`first_launch`: a new profile's first project asks which editor's keys to use; other runs start without it."""
        program = pathlib.Path(program).resolve()
        self.program = program / "Contents/MacOS/nuzky-app" if program.suffix == ".app" else program / "nuzky-app"
        self.own = folder is None
        self.folder = pathlib.Path(folder or tempfile.mkdtemp(prefix="nz-", dir="/private/tmp"))
        self.data = self.folder / "data"
        self.home = self.folder / "home"
        self.extra = env or {}
        self.first_launch = first_launch

    def __enter__(self):
        self.start()
        return self

    def __exit__(self, *_):
        self.kill()
        if self.own:
            shutil.rmtree(self.folder, ignore_errors=True)

    def start(self, *args):
        runtime = self.folder / "run"
        for made in (self.data, self.home, runtime):
            made.mkdir(parents=True, exist_ok=True)
        runtime.chmod(0o700)
        self.token = secrets.token_hex(32)
        env = {
            "PATH": "/usr/bin:/bin", "HOME": str(self.home), "CFFIXED_USER_HOME": str(self.home), "TMPDIR": str(self.folder), "LANG": "en_US.UTF-8",
            "NUZKY_DATA_DIR": str(self.data), "XDG_RUNTIME_DIR": str(runtime), "NUZKY_TEST_BRIDGE": self.token,
            "NUZKY_MODEL_URL": "http://127.0.0.1:9", "NUZKY_NO_UPDATE_CHECK": "1", **self.extra,
        }
        self.output = open(self.folder / "output.txt", "ab")
        self.process = subprocess.Popen([self.program, *args], env=env, stdout=self.output, stderr=self.output, stdin=subprocess.DEVNULL)
        self.socket = None
        until = time.monotonic() + 60
        while time.monotonic() < until:
            if self.process.poll() is not None:
                raise Failed(f"the app ended with {self.process.returncode}:\n{self.log()}")
            try:
                self.socket = socket.socket(socket.AF_UNIX)
                self.socket.connect(str(runtime / "nuzky/webdriver.sock"))
                self.lines = self.socket.makefile("r", encoding="utf-8")
                break
            except OSError:
                time.sleep(0.02)
        else:
            raise Failed(f"the app did not listen:\n{self.log()}")
        try:
            self.apart()
            if not self.first_launch:
                self.ask("unasked")
        except Failed:
            self.kill()
            raise

    def log(self):
        return (self.folder / "output.txt").read_text(errors="replace")[-6000:]

    def kill(self):
        if self.process.poll() is None:
            self.process.send_signal(signal.SIGKILL)
            self.process.wait()
        self.output.close()

    def ask(self, do, **more):
        self.socket.sendall(json.dumps({"token": self.token, "do": do, **more}).encode() + b"\n")
        line = self.lines.readline()
        if not line:
            raise Failed(f"{do}: the app went away:\n{self.log()}")
        said = json.loads(line)
        if "error" in said:
            raise Failed(f"{do} {more}: {said['error']}")
        return said["value"]

    def apart(self):
        """Fails unless the app keeps to its own home, before a test does anything in it."""
        paths = self.ask("paths")
        for name, path in paths.items():
            if not path.startswith(str(self.folder)):
                raise Failed(f"the app's {name} is {path}, outside of {self.folder}")

    def state(self):
        return self.ask("state")

    def key(self, chord):
        self.ask("key", chord=chord)

    def open(self, *paths):
        self.ask("open", paths=[str(pathlib.Path(p).expanduser().resolve()) for p in paths])

    def click(self, key, **more):
        self.ask("click", key=key, **more)

    def screenshot(self, path, window="main"):
        self.ask("screenshot", path=str(path), window=window)

    def until(self, what, ready, seconds=20):
        end = time.monotonic() + seconds
        while True:
            state = self.state()
            if ready(state):
                return state
            if time.monotonic() > end:
                state["snapshot"] = None
                raise Failed(f"{what} did not happen: {json.dumps(state)[:1500]}\n{self.log()}")
            time.sleep(0.05)

    def close(self):
        """The window's button: it goes to the projects first, then quits."""
        try:
            self.ask("close")
        except Failed as failed:
            if "ended" not in str(failed) and "went away" not in str(failed):
                raise

    def ended(self, seconds=20):
        return self.process.wait(seconds)


def clips(state):
    return [clip for track in state["snapshot"]["project"]["tracks"] for clip in track["clips"]]


def first_run(program, video, picture):
    with App(program) as app:
        began = time.monotonic()
        started = app.until("starting", lambda s: s["snapshot"])
        print(f"started in {time.monotonic() - began:.2f} s at {started['page']} with {started['snapshot']['project']['name']}")
        app.open(video)
        made = app.until("the new project", lambda s: s["page"] == "editor" and len(clips(s)) == 1)
        path = made["snapshot"]["path"]
        print(f"made {pathlib.Path(path).name} with {pathlib.Path(video).name}, {clips(made)[0]['durationUs']} us")
        app.until("the first frame", lambda s: s.get("frame"))
        app.until("the sound", lambda s: any(j["id"].startswith("audio:") and j["status"] == "done" for j in s["jobs"]), 60)

        for _ in range(3):
            app.key("Shift+→")
        at = app.until("the playhead", lambda s: s["timeUs"] > 0 and s["frame"]["timeUs"] == s["timeUs"])["timeUs"]
        app.key("S")
        cut = app.until("the cut", lambda s: len(clips(s)) == 2)
        print(f"cut at {at} us: {[(c['startUs'], c['durationUs']) for c in clips(cut)]}")
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: len(clips(s)) == 1)
        app.key("Ctrl+Shift+Z")
        app.until("the redo", lambda s: len(clips(s)) == 2)
        print("undone and done again")

        app.key("Space")
        app.until("playing", lambda s: s["playing"])
        samples = []
        end = time.monotonic() + 2
        while time.monotonic() < end:
            samples.append((time.monotonic(), app.state()["timeUs"]))
        app.key("Space")
        app.until("the pause", lambda s: not s["playing"])
        moving = [s for s in samples if s[1] > at]
        speed = (moving[-1][1] - moving[0][1]) / 1e6 / (moving[-1][0] - moving[0][0])
        print(f"played {len({s[1] for s in moving})} positions at {speed:.3f} of real time")
        if not 0.93 < speed < 1.07:
            raise Failed("the preview does not play in real time")
        app.screenshot(picture)

        app.until("saving", lambda s: s["saved"])
        app.close()
        home = app.until("the projects", lambda s: s["page"] == "home")
        print(f"closed to {home['page']}, the window says {home['title']}")
        app.close()
        print(f"quit with {app.ended()}")
        saved = json.loads(pathlib.Path(path).read_text())
        kept = [c for t in saved["tracks"] for c in t["clips"]]
        if len(kept) != 2:
            raise Failed(f"the file has {len(kept)} clips")
        print("the file on the disk has both clips")

        app.start()
        app.until("starting again", lambda s: s["snapshot"])
        app.open(path)
        again = app.until("the project", lambda s: s["page"] == "editor" and s["snapshot"]["path"] == path and s.get("frame"))
        if len(clips(again)) != 2:
            raise Failed("the cut is gone")
        app.key("Ctrl+Z")
        print("opened again with both clips")
        app.close()
        app.close()
        print(f"quit with {app.ended()}")


if __name__ == "__main__":
    root = pathlib.Path(__file__).resolve().parents[2]
    video = sys.argv[2] if len(sys.argv) > 2 else root / "assets/sample/spotlight-effect.mp4"
    first_run(sys.argv[1], video, sys.argv[3] if len(sys.argv) > 3 else "/private/tmp/nuzky-first-run.png")
