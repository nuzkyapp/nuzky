"""Drives the Blood app without a window, sound or the user's data, over the socket of blood/shell/drive.blood.

    with App(program) as app:
        app.open("~/Movies/talk.mp4")
        app.key("Space")
        app.screenshot("/tmp/talk.png")

The program is the Nuzky.app of `scripts/blood-app.sh nz.nuzky_dev <folder>/Nuzky.app`, or a folder that script wrote."""
import json
import os
import pathlib
import secrets
import shutil
import signal
import socket
import subprocess
import tempfile
import time


NOBODY = "http://127.0.0.1:9"
OUTSIDE = ("NUZKY_MODEL_URL", "NUZKY_CHATGPT_ISSUER", "NUZKY_ACCOUNT_ISSUER", "NUZKY_TELEMETRY_URL", "NUZKY_GALLERY_URL", "NUZKY_OPENVERSE_URL")
AGENTS = ("NUZKY_AGENT_CLAUDE", "NUZKY_AGENT_CODEX", "NUZKY_AGENT_AGY", "NUZKY_AGENT_OPENCODE")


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
            "NUZKY_NO_UPDATE_CHECK": "1", **{name: NOBODY for name in OUTSIDE}, **{name: "/nowhere/agent" for name in AGENTS},
            "NUZKY_TEST_KEYCHAIN": str(self.folder / "keychain.json"), "NUZKY_TEST_ACCOUNT_KEYCHAIN": str(self.folder / "account-keychain.json"),
            **self.extra,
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
            raise Failed(f"{do} {more.get('name') or more.get('key') or ''}: {said['error']}")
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
