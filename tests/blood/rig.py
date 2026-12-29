"""What the journeys of tests/blood share: `Person`, who uses the app by what the window shows; media; what a file holds; servers
in the place of the network; and `Agent`, attached to the open project through the app's own `nuzky mcp`.

A journey is a function with `@journey(what it proves)` in one of the files run.py lists. It fails by raising."""
import bisect
import contextlib
import functools
import hashlib
import http.server
import io
import json
import os
import pathlib
import socket
import subprocess
import sys
import threading
import time
import urllib.parse

from app import App, Failed, clips

ROOT = pathlib.Path(__file__).resolve().parents[2]
MEDIA = ROOT / "tmp-test"
MODELS = MEDIA / "xdg/data/nuzky/models"
E2E = ROOT / "tests/e2e"
SAMPLE = ROOT / "assets/sample/spotlight-effect.mp4"
SPEECH = ("ggml-small.bin", "ggml-silero-v5.1.2.bin", "wav2vec2-base-960h.gguf")
FACES = ("yunet-2026may.onnx",)
SECOND = 1_000_000
JOURNEYS = {}
# Naming this computer takes half a minute in some networks, and http.server asks for the name as it starts.
socket.getfqdn = lambda name="": name


def journey(proves, limit=120, needs=(), alone=False):
    """`limit`: the seconds it may take. `needs`: names of models. `alone`: it measures time, so nothing runs beside it."""
    def register(fn):
        JOURNEYS[fn.__name__] = {"run": fn, "proves": proves, "limit": limit, "needs": needs, "alone": alone}
        return fn
    return register


def place():
    """The folder of the journey that runs, for files of its own."""
    return pathlib.Path(os.environ["NUZKY_JOURNEY"])


class Person(App):
    """The app with a home of its own, and what a person does in it. `models` are there from the start; `name` tells computers apart."""

    def __init__(self, models=(), env=None, name="app"):
        self.place = place()
        super().__init__(os.environ["NUZKY_APP"], self.place / name, env)
        self.extra.setdefault("NUZKY_OPENED_URLS", str(self.folder / "opened.txt"))
        self.seen = []
        there = self.data / "models"
        there.mkdir(parents=True)
        for model in models:
            subprocess.run(["cp", "-c", (MODELS / model).resolve(), there / model], check=True)

    def __exit__(self, kind, *_):
        if kind:
            failed = "failed" if self.folder.name == "app" else f"failed-{self.folder.name}"
            with contextlib.suppress(Exception):
                self.screenshot(self.place / f"{failed}.png")
            with contextlib.suppress(Exception):
                (self.place / f"{failed}.txt").write_text(self.outline() + "\n\n" + self.log())
        self.kill()

    def begin(self, *media):
        """A new project of `media`, as dropping them on the app's icon makes one."""
        self.until("the start", lambda s: s["snapshot"])
        return self.opens(*media)

    def opens(self, *paths, count=1):
        before = self.state()["snapshot"]["sessionEpoch"]
        self.open(*paths)
        s = self.until("the project", lambda s: s["page"] == "editor" and s["snapshot"]["sessionEpoch"] != before and len(clips(s)) >= count, 60)
        self.at_work(s)
        for asset in self.project["assets"]:
            if asset.get("hasAudio"):
                self.event("AudioReady", lambda v: v == asset["id"], 60)
        return s

    def at_work(self, s):
        """Goes on in the project that `s` shows."""
        self.epoch, self.path = s["snapshot"]["sessionEpoch"], pathlib.Path(s["snapshot"]["path"])
        self.project = s["snapshot"]["project"]

    def reopen(self):
        """Opens the project once more, as after a restart."""
        self.open(self.path)
        self.at_work(self.until("the project", lambda s: s["page"] == "editor" and s["snapshot"]["path"] == str(self.path) and s.get("frame")))

    def again(self, *args):
        """Starts the app again with the same data, and opens the project from before."""
        self.start(*args)
        self.seen = []
        self.until("the next start", lambda s: s["snapshot"])

    def leave(self):
        """Closes the window until the app has quit."""
        if self.until("saving", lambda s: s["saved"])["page"] == "editor":
            self.close()
            self.until("the projects", lambda s: s["page"] == "home")
        self.close()
        code = self.ended()
        assert code == 0, f"the app quit with {code}"

    # What the window shows

    def outline(self, window="main"):
        return self.ask("outline", window=window)

    def text(self, key):
        return self.ask("text", key=key)

    def find(self, key="", **more):
        return self.ask("find", key=key, **more)

    def sees(self, *words, key=None, seconds=20):
        """Waits until all `words` show, in `key` or anywhere, and answers the text."""
        end = time.monotonic() + seconds
        while True:
            text = self.text(key) if key else self.outline()
            if all(w in text for w in words):
                return text
            if time.monotonic() > end:
                raise Failed(f"{[w for w in words if w not in text]} does not show in {text[:2500]}")
            time.sleep(0.05)

    def gone(self, *words, key=None, seconds=20):
        end = time.monotonic() + seconds
        while any(w in (self.text(key) if key else self.outline()) for w in words):
            if time.monotonic() > end:
                raise Failed(f"one of {words} still shows")
            time.sleep(0.05)

    def shows(self, key, seconds=20):
        self.ask("wait", ms=seconds * 1000, key=key)

    def named(self, name, role="", act="click", seconds=10):
        """Clicks what is called `name`."""
        end = time.monotonic() + seconds
        while not (at := self.ask("find", name=name, role=role)):
            if time.monotonic() > end:
                raise Failed(f"no {role} is called {name}:\n{self.outline()[:3000]}")
            time.sleep(0.05)
        self.ask(act, x=at["x"] + at["width"] / 2, y=at["y"] + at["height"] / 2)
        return at

    def type(self, text):
        self.ask("type", text=text)

    def fill(self, key, text, enter=True):
        self.click(key)
        self.key("Ctrl+A")
        self.type(text)
        if enter:
            self.key("Enter")

    def drop(self, *paths, on="media-list"):
        """Drops files from the desktop on a part of the window."""
        at = self.find(on)
        self.ask("drop", paths=[str(p) for p in paths], x=at["x"] + at["width"] / 2, y=at["y"] + at["height"] / 2)

    def go(self, us):
        """Moves the playhead by its keys, a second and a frame at a time."""
        self.click("go-start")
        fps = self.state()["snapshot"]["project"]["canvas"]["fps"]
        for _ in range(us // SECOND):
            self.key("Shift+→")
        for _ in range(round(us % SECOND * fps / SECOND)):
            self.key("→")
        return self.until("the playhead", lambda s: s.get("frame", {}).get("timeUs") == s["timeUs"] and abs(s["timeUs"] - us) < SECOND / fps)["timeUs"]

    def picture(self, window="main"):
        """The frame the preview shows, cut out of the window as the person sees it, with nothing selected over it."""
        if self.state()["selection"]:
            self.key("Esc")
        self.until("the frame of the playhead", lambda s: s["playing"] or s.get("frame", {}).get("timeUs") == s["timeUs"])
        return self.look("preview-frame" if window == "main" else "frame", window)

    def pace(self, seconds=3):
        """How fast the playhead goes against the clock, by the quickest answers at the start and the end: a busy computer answers late."""
        samples, began = [], time.monotonic()
        while (asked := time.monotonic()) < began + seconds + 1:
            state = self.state()
            assert state["playing"], "it does not play"
            samples.append((time.monotonic() - asked, asked, state["timeUs"] / SECOND))
        first = min(s for s in samples if s[1] < began + 1)
        last = min(s for s in samples if s[1] >= samples[-1][1] - 1)
        return (last[2] - first[2]) / (last[1] - first[1])

    def becomes(self, fits, what, seconds=40):
        """Waits for the preview to show what `fits`, as after an agent's edit whose shaders are new to this computer; answers the picture."""
        end, before = time.monotonic() + seconds, self.picture()
        while not fits(shown := self.picture()) or changed(before, shown) > 0:
            if time.monotonic() > end:
                raise Failed(f"{what} does not show in the preview")
            before = shown
            time.sleep(0.3)
        return shown

    def pick(self, clip):
        """Clicks a clip on the timeline once it is there: the agent's pointer holds back what it acts out."""
        self.shows(f"clip-{clip}")
        self.click(f"clip-{clip}")

    def look(self, key, window="main"):
        """What shows where the control `key` is."""
        from PIL import Image
        path = self.place / f"window-{window}.png"
        self.screenshot(path, window)
        whole, at = self.find("window", window=window), self.find(key, window=window)
        image = Image.open(path).convert("RGB")
        k = image.width / whole["width"]
        return image.crop([round(v * k) for v in (at["x"], at["y"], at["x"] + at["width"], at["y"] + at["height"])])

    # The project

    def clips(self, kind=None):
        """The clips of the open project, or those of the tracks of `kind`; "main" is the main track."""
        tracks = self.state()["snapshot"]["project"]["tracks"]
        return [c for t in tracks if kind in (None, t["kind"], t["id"]) for c in t["clips"]]

    def edit(self, *cmds, **more):
        """Edits as the window's own controls send them, for what a journey needs but does not prove."""
        given = dict(coalesce=None, expected_revision=None, expected_speech_layout_key=None, timeline_id=None, expected_epoch=self.epoch)
        before = self.state()["snapshot"]["revision"]
        snap = self.req("ApplyEdits", cmds=list(cmds), **{**given, **more})
        self.until("the edit in the window", lambda s: s["snapshot"]["revision"] > before)
        return snap["project"]

    def saved(self):
        """The project as its file has it."""
        self.until("saving", lambda s: s["saved"])
        return json.loads(self.path.read_text())

    def cli(self, *args):
        """The command line of the same program, over the same data; answers what it printed."""
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.home), "NUZKY_DATA_DIR": str(self.data), "TMPDIR": str(self.folder)}
        done = subprocess.run([self.program, "cli", *map(str, args)], env=env, capture_output=True, text=True, timeout=120)
        assert done.returncode == 0, done.stderr
        return done.stdout

    def drawn(self, us, width=None, project=None):
        """The frame the engine draws of the saved project at `us`."""
        self.saved()
        out = self.place / "drawn.png"
        self.cli("frame", project or self.path, us / SECOND, out, *([width] if width else []))
        return frame(out, 0)

    # Requests, events and jobs

    def req(self, name, /, **args):
        return self.ask("ask", name=name, args=args)

    def refuses(self, code, name, /, **args):
        try:
            got = self.req(name, **args)
        except Failed as why:
            assert code in str(why), f"{name} failed with {why}, not {code}"
            return str(why)
        raise Failed(f"{name} was not refused: {json.dumps(got)[:300]}")

    def event(self, name, fits=lambda v: True, seconds=30):
        end = time.monotonic() + seconds
        while True:
            self.seen += self.ask("events")
            for e in self.seen:
                if e["event"] == name and fits(e["value"]):
                    return e["value"]
            if time.monotonic() > end:
                raise Failed(f"no {name} among {[e['event'] for e in self.seen][-20:]}")
            time.sleep(0.05)

    def job(self, id, seconds=240, ends="done"):
        """Waits for the end of the job; answers it, with what it wrote read as JSON when it is that."""
        got = self.event("Job", lambda j: j["id"] == id and j["status"] != "running", seconds)
        assert got["status"] == ends, f"{id} ended {got['status']}: {got['message']}"
        with contextlib.suppress(TypeError, ValueError):
            got["output"] = json.loads(got["output"])
        return got

    def export(self, name, **options):
        """Exports the open timeline, small unless `options` say otherwise, and answers the file."""
        out = self.place / name
        self.job(self.req("StartExports", files=[{"path": str(out), "options": {**EXPORT, **options}}], expected_epoch=self.epoch, **ASK_FIRST))
        return out

    def hear(self, language="en", model="ggml-small.bin"):
        """Transcribes the timeline and answers its view."""
        self.job(self.req("StartTranscript", model=model[5:-4], language=language, refresh=False, any_model=True, expected_epoch=self.epoch))
        return self.req("TranscriptView", level=3, speed=None)


EXPORT = {"resolution": 720, "fps": 30, "quality": "small", "preset": None, "srt": False, "chapters": False, "hdr": False, "codec": "h264", "encoder": "auto",
          "bitrate": None, "audioOnly": False, "audioLoudness": "project", "range": None}
ASK_FIRST = dict(replace_existing=False, replace_credits=False, replace_captions=False, replace_chapters=False)


class Agent:
    """An agent of the person's own, attached to the open project through the `mcp` command of the same program."""

    def __init__(self, app, *how):
        env = {"HOME": str(app.home), "NUZKY_DATA_DIR": str(app.data), "XDG_RUNTIME_DIR": str(app.folder / "run"), "TMPDIR": str(app.folder), "PATH": "/usr/bin:/bin"}
        self.errors = open(app.place / "agent.txt", "a")
        self.process = subprocess.Popen([app.program, "mcp", *(how or ("--project", app.path)), "--allow-write"], env=env, text=True,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.errors)
        self.count = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "journey", "version": "1"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.stdin.close()
        self.process.wait(20)
        self.errors.close()

    def send(self, message):
        self.process.stdin.write(json.dumps(message) + "\n")
        self.process.stdin.flush()

    def ask(self, method, params):
        self.count += 1
        self.send({"jsonrpc": "2.0", "id": self.count, "method": method, "params": params})
        while line := self.process.stdout.readline():
            said = json.loads(line)
            if said.get("id") == self.count:
                return said.get("result", said.get("error"))
        raise Failed("the agent's server ended")

    def call(self, tool, **args):
        said = self.ask("tools/call", {"name": tool, "arguments": args})
        if said.get("isError"):
            raise Failed(f"{tool}: {said['content'][0]['text']}")
        return said.get("structuredContent", said)

    def wait(self, job):
        while job.get("status") == "running":
            job = self.call("job", job_id=job["job_id"], action="wait", timeout_s=25)
        assert job["status"] == "done", job
        return job

    @contextlib.contextmanager
    def run(self, label):
        """One run of edits, kept at its end."""
        id = self.call("begin_run", label=label)["run_id"]
        yield id
        self.call("end_run", run_id=id, action="keep")


# Media

def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-v", "error", "-y", *map(str, args)], check=True, timeout=120)


def probe(path):
    """Seconds, and what every stream is."""
    said = subprocess.run(["ffprobe", "-v", "error", "-show_format", "-show_streams", "-of", "json", path], capture_output=True, text=True, check=True).stdout
    said = json.loads(said)
    return float(said["format"]["duration"]), {s["codec_type"]: s for s in said["streams"]}


@functools.lru_cache
def times(path):
    """When each frame of a video shows, in order."""
    said = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0", path], capture_output=True, text=True, check=True).stdout
    return sorted(float(t.strip(",")) for t in said.split() if t.strip(",") not in ("", "N/A"))


def frame(path, seconds=0, beside=0):
    """The picture a video shows at `seconds`, or so many frames `beside` that one, as a player of HD video shows it; or a picture file."""
    from PIL import Image
    if str(path).lower().endswith((".png", ".jpg")):
        return Image.open(path).convert("RGB")
    there = times(path)
    at = there[min(max(bisect.bisect_right(there, seconds + 0.001) - 1 + beside, 0), len(there) - 1)]
    unsaid = "color_space" not in probe(path)[1]["video"]
    png = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{max(at - 0.002, 0):.6f}", "-i", path, *(["-vf", "scale=in_color_matrix=bt709"] if unsaid else []), "-frames:v", "1",
                          "-f", "image2pipe", "-c:v", "png", "-"], capture_output=True, check=True, timeout=60).stdout
    return Image.open(io.BytesIO(png)).convert("RGB")


def apart(a, b):
    """The brightness of two pictures at the same few points, small enough to pass over scaling and encoding."""
    import numpy as np
    size = (180, round(180 * a.height / a.width))
    one, other = (np.asarray(p.convert("L").resize(size, 1), dtype=float) for p in (a, b))
    return abs(one - other)


def alike(a, b, what, most=0.02):
    """Fails when more than `most` of the points clearly differ."""
    off = float((apart(a, b) > 24).mean())
    if off > most:
        a.save(place() / "one.png"), b.save(place() / "other.png")
        raise Failed(f"{what}: {off:.1%} of the picture differs")


def of_the_moment(shown, path, seconds, what):
    """`shown` is what the video shows at `seconds`, and closer to that frame than to the ones beside it."""
    alike(shown, frame(path, seconds), what)
    here, before, after = (float(apart(shown, frame(path, seconds, n)).mean()) for n in (0, -1, 1))
    assert here <= min(before, after), f"{what} is another frame: {here:.2f} off, the frame before {before:.2f}, the one after {after:.2f}"


def load():
    """How busy the computer is, for journeys that measure time."""
    return f"at a load of {os.getloadavg()[0]:.0f} on {os.cpu_count()} cores"


def agree(app, file, *times, most=0.02):
    """Fails unless the preview, the engine and the exported `file` show the same at these times; answers what the preview shows."""
    shown = []
    for us in times:
        shown.append(app.go(us) is not None and app.picture())
        alike(shown[-1], app.drawn(us), f"the preview at {us / SECOND} s against the engine", most)
        alike(shown[-1], frame(file, us / SECOND), f"the export at {us / SECOND} s", most)
    return shown


def changed(a, b, box=(0, 0, 1, 1)):
    """The share of the points in a part of the picture, given in fractions, that clearly differ between two."""
    a, b = (p.crop([round(v * k) for v, k in zip(box, p.size * 2)]) for p in (a, b))
    return float((apart(a, b) > 24).mean())


def samples(path, rate=48000, filters="anull"):
    """The sound of a file in one channel."""
    import numpy as np
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-vn", "-af", filters, "-ac", "1", "-ar", str(rate), "-f", "f32le", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw, dtype=np.float32)


# Servers on this computer in the place of others

@contextlib.contextmanager
def served(answers, pace=None):
    """A server that answers the bytes of `answers(path)` or 404, whole or from where the client asks to go on; gives its address and
    the list of what was asked. `pace`: the bytes it sends in a second."""
    asked = []

    class Answers(http.server.BaseHTTPRequestHandler):
        def any(self):
            body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
            asked.append({"method": self.command, "path": self.path, "headers": dict(self.headers), "body": body})
            got = answers(urllib.parse.urlparse(self.path).path)
            whole, start = got or b"", int((self.headers.get("Range") or "bytes=0-")[6:].split("-")[0])
            self.send_response(404 if got is None else 206 if start else 200)
            self.send_header("Content-Length", str(len(whole) - start))
            if start:
                self.send_header("Content-Range", f"bytes {start}-{len(whole) - 1}/{len(whole)}")
            self.end_headers()
            step = pace // 20 if pace else len(whole) or 1
            with contextlib.suppress(OSError):
                for at in range(start, len(whole), step):
                    self.wfile.write(whole[at:at + step])
                    time.sleep(0.05 if pace else 0)
        do_GET = do_POST = do_PUT = do_DELETE = any

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Answers)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        yield f"http://127.0.0.1:{server.server_port}", asked
    finally:
        server.shutdown()
        server.server_close()


EXAMPLES = ROOT / "skills/nuzky-plugin/examples"


def gallery(*names):
    """The gallery with these example plugins in it, by a person called ann."""
    commit = "c0ffee" * 6 + "c0ff"
    offered, entries = {}, []
    for name in names:
        files = {f.relative_to(EXAMPLES / name).as_posix(): f.read_bytes() for f in (EXAMPLES / name).rglob("*") if f.is_file()}
        entries.append({"author": "ann", "manifest": json.loads(files["plugin.json"]), "files": [{"path": p, "size": len(b), "sha256": hashlib.sha256(b).hexdigest()} for p, b in files.items()]})
        offered.update({f"/{commit}/plugins/{name}/{p}": b for p, b in files.items()})
    offered["/main/index.json"] = json.dumps({"nuzkyGallery": 1, "commit": commit, "plugins": entries}).encode()
    return served(offered.get)


KEPT_AS = {"face_detection_yunet_2026may.onnx": "yunet-2026may.onnx", "vision_encoder.onnx": "edgetam-vision-encoder.onnx", "mask_decoder_tokens.onnx": "edgetam-mask-decoder.onnx",
           "memory_attention.onnx": "edgetam-memory-attention.onnx", "memory_encoder.onnx": "edgetam-memory-encoder.onnx", "model_uint8f16.onnx": "kokoro-82m-v1.0-uint8f16.onnx",
           "af_heart.bin": "voice-en-heart.bin", "rvm_mobilenetv3_fp32.onnx": "rvm-mobilenetv3.onnx", "2xNomosUni_compact_multijpg.safetensors": "2x-nomosuni-compact-multijpg.safetensors",
           "2xNomosUni_compact_otf_medium.safetensors": "2x-nomosuni-compact-otf-medium.safetensors"}


def models_served(pace=None):
    """The models scripts/fixtures.sh keeps, in the place of the servers they are downloaded from."""
    def answers(path):
        file = MODELS / KEPT_AS.get(name := path.rsplit("/", 1)[-1], name)
        return file.read_bytes() if file.is_file() else None
    return served(answers, pace)


def stand_in(name, **env):
    """The variables that put tests/e2e/`name`, a Python program, in the place of an agent: it finds python3 on its PATH."""
    programs = place() / "bin"
    programs.mkdir(exist_ok=True)
    if not (programs / "python3").exists():
        (programs / "python3").symlink_to(sys.executable)
    return {"PATH": f"{programs}:/usr/bin:/bin", "PYTHONDONTWRITEBYTECODE": "1", **env}
