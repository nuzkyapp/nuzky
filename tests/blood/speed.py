"""How fast the built app is for the person who edits: prints numbers and judges none, as a busy computer is slower.

    scripts/blood-app.sh nz.nuzky_dev <folder>/Nuzky.app --release
    python3 tests/blood/speed.py <folder>/Nuzky.app                  all of it, in little over a minute
    python3 tests/blood/speed.py <folder>/Nuzky.app typing playing   some of it
    python3 tests/blood/speed.py --list

A turn is one round of the window's loop: what changed is drawn, and what was asked is handled. Its time is the processor time of
the window's thread, so other programs hardly change it; `waited` is how long the app's part of the turn stood still for another
thread, `drawn` how often the window was drawn in one, and `by the clock` how long drawing it took with the wait for the GPU, which
grows with what else runs. A display shows a new picture every 16.7 ms.

The project is ten minutes of phone video in 300 pieces with captions, music and pictures, made once into tmp-test/speed, which
takes some minutes. Compare two builds in turns, one after the other, and look at the load printed with each line."""
import ctypes
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path[:0] = [str(pathlib.Path(__file__).resolve().parent)]
os.environ.setdefault("NUZKY_JOURNEY", "")
os.environ.setdefault("NUZKY_APP", "")
import rig  # noqa: E402
from rig import MEDIA, ROOT, SECOND, Person, clips, ffmpeg, probe  # noqa: E402

KEPT = MEDIA / "speed"
MINUTES, PIECES = 10, 300
MEASURES = {}


def measure(fn):
    MEASURES[fn.__name__] = fn
    return fn


# What the system says of a process

class Usage(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in (
        "user", "system", "idle_wakeups", "wakeups", "pageins", "wired", "resident", "footprint", "started", "exited")]


class Timebase(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


SYSTEM = ctypes.CDLL(None)
TICK = Timebase()
SYSTEM.mach_timebase_info(ctypes.byref(TICK))


def usage(app):
    """The memory of the app as Activity Monitor counts it, in MB, and the processor time it has used, in seconds."""
    said = Usage()
    if SYSTEM.proc_pid_rusage(app.process.pid, 0, ctypes.byref(said)):
        raise OSError("the system does not say what the app uses")
    return said.footprint / 1e6, (said.user + said.system) * TICK.numer / TICK.denom / 1e9


# What is printed

def said(name, what):
    print(f"{name:<34} {what}   (load {os.getloadavg()[0]:.0f})", flush=True)


def share(values, part):
    return sorted(values)[min(int(len(values) * part), len(values) - 1)]


def turns(app, name, extra=""):
    """Prints the turns since they were last asked for that did something."""
    all = app.ask("turns")
    busy = [t[0] for t in all if t[0] >= 300] or [0]
    waits = max((t[1] for t in all), default=0)
    draws = sum(t[2] for t in all) / len(busy)
    shown = [t[3] for t in all if len(t) > 3 and t[3]] or [0]
    said(name, f"turn {share(busy, .5) / 1000:5.1f} ms, 95 % {share(busy, .95) / 1000:5.1f}, worst {max(busy) / 1000:5.1f}, {len(busy)} turns, drawn {draws:.1f} times, by the clock 95 % {share(shown, .95) / 1000:.1f}"
         f"{f', waited {waits / 1000:.0f} ms' if waits > 4000 else ''}{extra}")


class Timed:
    """Prints the turns of what is done inside, and how long that took."""

    def __init__(self, app, name, times=0):
        self.app, self.name, self.times = app, name, times

    def __enter__(self):
        self.app.ask("turns")
        self.began = time.monotonic()

    def __exit__(self, kind, *_):
        if not kind:
            took = time.monotonic() - self.began
            turns(self.app, self.name, f"; {took / self.times * 1000:.1f} ms for each" if self.times else "")


# The project

def make():
    """The long project with everything the app keeps of it, for all runs."""
    if (KEPT / "ready").exists():
        return
    print("making the project of ten minutes, once", flush=True)
    shutil.rmtree(KEPT, ignore_errors=True)
    KEPT.mkdir(parents=True)
    stored, talk, photo = KEPT / "stored.mov", KEPT / "talk.mov", KEPT / "photo.png"
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=30", "-vf", "noise=alls=10:allf=t", "-c:v", "libx265", "-preset", "ultrafast", "-b:v", "8M", "-x265-params", "log-level=error:keyint=60",
           "-tag:v", "hvc1", "-pix_fmt", "yuv420p", stored)
    ffmpeg("-stream_loop", MINUTES * 2 - 1, "-display_rotation", "-90", "-i", stored, "-stream_loop", MINUTES * 60 // 12, "-i", MEDIA / "speech.wav", "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac",
           "-ar", "48000", "-t", MINUTES * 60, talk)
    stored.unlink()
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=1080x1350,hue=h=40", "-frames:v", "1", photo)
    folder = pathlib.Path(tempfile.mkdtemp(prefix="nuzky-speed-", dir="/private/tmp"))
    os.environ["NUZKY_JOURNEY"] = str(folder)
    with Person() as app:
        app.begin(talk, photo, ROOT / "assets/sounds/dancing.ogg")
        asset = {a["name"]: a["id"] for a in app.project["assets"]}
        extra = [c["id"] for c in app.clips() if c["content"].get("assetId") != asset["talk.mov"]]
        if extra:
            app.edit({"type": "deleteClips", "clipIds": extra})
        app.edit({"type": "rippleDeleteRanges", "keepTrackIds": None, "ranges": [{"startUs": 1_600_000 + k * 2 * SECOND, "endUs": 2 * SECOND + k * 2 * SECOND} for k in range(PIECES - 1)]})
        length = max(c["startUs"] + c["durationUs"] for c in app.clips("main"))
        app.edit({"type": "addCaptions", "style": {"fontSize": 72.0, "color": "#ffffff"}, "segments": [{"startUs": k * SECOND, "endUs": (k + 1) * SECOND, "text": f"Caption {k}"} for k in range(length // SECOND)]},
                 {"type": "addClip", "assetId": asset["dancing.ogg"], "startUs": 0, "trackId": None},
                 *[{"type": "addOverlay", "assetId": asset["photo.png"], "startUs": length * k // 12, "durationUs": 4 * SECOND} for k in range(12)])
        app.until("what runs", lambda s: not any(j["status"] == "running" for j in s["jobs"]), 600)
        app.saved()
        (KEPT / "path").write_text(str(app.path.relative_to(app.folder)))
        app.leave()
    shutil.rmtree(app.folder / "run", ignore_errors=True)
    shutil.move(app.folder, KEPT / "app")
    folder.rmdir()
    (KEPT / "ready").touch()


def person(app_with=True):
    """The app over a copy of the kept home and data, or over empty ones."""
    folder = pathlib.Path(tempfile.mkdtemp(prefix="nuzky-speed-", dir="/private/tmp"))
    os.environ["NUZKY_JOURNEY"] = str(folder)
    app = Person()
    if app_with:
        shutil.rmtree(app.folder)
        subprocess.run(["cp", "-c", "-R", KEPT / "app", app.folder], check=True)
        app.path = app.folder / (KEPT / "path").read_text()
    return app


def brief(app):
    return app.ask("state", brief=True)


def shows(app, before=0, seconds=60):
    """Waits until the editor shows a frame that was not there `before`."""
    end = time.monotonic() + seconds
    while not ((s := brief(app))["page"] == "editor" and s["framesShown"] > before):
        assert time.monotonic() < end, f"the project does not show: {s}"
        time.sleep(0.005)


def opens(app, path=None):
    """Opens a project; the seconds until its frame shows."""
    before, began = brief(app)["framesShown"], time.monotonic()
    app.open(path or app.path)
    shows(app, before)
    return time.monotonic() - began


def copies(app, count):
    """The long project under other names, as a project that is open already opens at once."""
    made = [app.path.with_name(f"copy-{n}.nuzky") for n in range(count)]
    for path in made:
        shutil.copy(app.path, path)
    return made


class Long:
    """The app with the long project open and at rest."""

    def __enter__(self):
        self.app = person()
        self.app.start()
        opens(self.app)
        self.app.at_work(self.app.state())
        self.app.ask("turns")
        return self.app

    def __exit__(self, *_):
        self.app.kill()
        shutil.rmtree(self.app.place, ignore_errors=True)


def middle(at):
    return {"x": at["x"] + at["width"] / 2, "y": at["y"] + at["height"] / 2}


# What a person does

@measure
def starting(_):
    """The program until the window can be used, with nothing in it and with the long project."""
    for name, kept in (("start, a new profile", False), ("start with the long project", True)):
        took = []
        for _ in range(3):
            app = person(kept)
            began = time.monotonic()
            app.start(*([app.path] if kept else []))
            shows(app) if kept else app.until("the window", lambda s: s["page"] == "home", 60)
            took.append(time.monotonic() - began)
            app.kill()
            shutil.rmtree(app.place, ignore_errors=True)
        said(name, f"{sorted(took)[1]:.2f} s, of 3 from {min(took):.2f} to {max(took):.2f}")


@measure
def opening(_):
    """The long project from the projects, until its frame shows."""
    app = person()
    try:
        app.start()
        for path in copies(app, 3):
            app.ask("turns")
            took = opens(app, path)
            time.sleep(1)
            turns(app, "opening the long project", f"; {took:.2f} s until its frame shows")
            app.close()
            app.until("the projects", lambda s: s["page"] == "home")
    finally:
        app.kill()
        shutil.rmtree(app.place, ignore_errors=True)


@measure
def seeking(app):
    ruler = app.find("ruler")
    took = []
    for share_ in (0.2, 0.8, 0.5, 0.31, 0.67):
        before = brief(app)["timeUs"]
        began = time.monotonic()
        app.ask("click", x=ruler["x"] + ruler["width"] * share_, y=ruler["y"] + ruler["height"] / 2, now=True)
        while not ((s := brief(app))["timeUs"] != before and s.get("frame", {}).get("timeUs") == s["timeUs"]):
            time.sleep(0.002)
        took.append(time.monotonic() - began)
    said("seek until its frame shows", f"{share(took, .5) * 1000:.0f} ms, worst {max(took) * 1000:.0f}, of {len(took)}")
    app.ask("turns")
    shown = brief(app)["framesShown"]
    with Timed(app, "scrubbing the ruler", 240):
        for way in (1, -1):
            app.ask("drag", x=ruler["x"] + ruler["width"] * (0.3 if way > 0 else 0.6), y=ruler["y"] + ruler["height"] / 2, dx=way * ruler["width"] * 0.3, dy=0, steps=120)
    said("frames shown while scrubbing", f"{brief(app)['framesShown'] - shown} for 240 moves")


@measure
def playing(app):
    app.key("Home")
    app.key("Space")
    while not brief(app)["playing"]:
        time.sleep(0.01)
    time.sleep(1)
    app.ask("turns")
    first, used, began = brief(app), usage(app)[1], time.monotonic()
    time.sleep(6)
    last, took = brief(app), time.monotonic() - began
    turns(app, "playing", f"; {(last['framesShown'] - first['framesShown']) / took:.1f} frames a second, {(usage(app)[1] - used) / took * 100:.0f} % of a core")
    app.key("Space")


@measure
def dragging(app):
    clip = next(c for c in app.clips("main") if (at := app.find(f"clip-{c['id']}")) and at["x"] > 300)
    at = app.find(f"clip-{clip['id']}")
    app.ask("click", **middle(at))
    app.ask("turns")
    with Timed(app, "dragging a clip", 122):
        app.ask("drag", **middle(at), dx=300, dy=0, steps=120)
    with Timed(app, "taking the drag back"):
        app.key("Ctrl+Z")
    with Timed(app, "a cut"):
        app.key("S")
    with Timed(app, "its undo"):
        app.key("Ctrl+Z")
    lanes = app.find("timeline")
    app.ask("hover", x=lanes["x"] + lanes["width"] / 2, y=lanes["y"] + 90)
    with Timed(app, "scrolling the timeline", 120):
        for dy in (40, -40):
            app.ask("wheel", dy=dy, times=60)


@measure
def typing(app):
    app.key("Home")
    clip = app.clips("text")[2]
    app.pick(clip["id"])
    app.click("parts/text")
    app.key("End")
    app.ask("turns")
    words = "The words of a title as somebody types them in "
    with Timed(app, "typing in a title", len(words)):
        app.type(words)
    app.until("the words in the project", lambda s: any(words.strip() in c["content"].get("text", "") for c in clips(s)))
    app.key("Esc")
    app.key("Esc")


@measure
def style(app):
    """A text of 49 KB with the words of a real one, as the file of a style can be."""
    lines = [l.strip("-#> ") for l in (ROOT / "docs/INTERACTION.md").read_text().splitlines()]
    rules, size = [], 0
    for line in lines:
        if len(line) > 20 and size < 49_000:
            rules.append(f"- {line[:300]}\n")
            size += len(rules[-1].encode())
    (app.data / "EDIT.md").write_text("# Editing style\n\n## Your rules\n\n" + "".join(rules))
    app.close()
    app.until("the projects", lambda s: s["page"] == "home")
    app.click("row-style")
    app.shows("style-text")
    app.ask("turns")
    app.ask("hover", x=800, y=500)
    with Timed(app, f"scrolling {len(rules)} rules", 120):
        for dy in (60, -60):
            app.ask("wheel", dy=dy, times=60)
    app.click("style-text")
    app.shows("edit-md")
    app.click("edit-md")
    app.ask("turns")
    with Timed(app, "typing in a text of 49 KB", 40):
        app.type("Forty letters that somebody types here. ")
    app.key("Ctrl+Z")
    app.click("cancel-text")
    app.click("back")
    app.until("the editor", lambda s: s["page"] == "editor")


@measure
def lists(app):
    for tab, name in (("tab-captions", "captions"), ("tab-text", "text styles"), ("tab-effects", "effects"), ("tab-transitions", "transitions")):
        app.click(tab)
        at = app.find("library-shown") or app.find("library")
        app.ask("hover", **middle(at))
        app.ask("turns")
        with Timed(app, f"scrolling {name}", 80):
            for dy in (60, -60):
                app.ask("wheel", dy=dy, times=40)


@measure
def whats_new(app):
    app.key("Ctrl+K")
    app.type("What's new")
    app.key("Enter")
    app.shows("notes-list")
    app.ask("turns")
    with Timed(app, "What's new, version by version", 30):
        app.ask("key", chord="↓", times=15)
        app.ask("key", chord="↑", times=15)
    app.key("Esc")


@measure
def tour(_):
    app = person(False)
    app.first_launch = True
    try:
        app.start()
        app.shows("try-sample")
        app.click("try-sample")
        app.sees("1 of 8", key="tour", seconds=60)
        app.click("ai-field")
        app.key("Enter")
        with Timed(app, "the tour while the AI edits"):
            app.sees("One Undo takes it all back", key="tour", seconds=60)
        app.click("tour-next")
        app.sees("Play the result", key="tour")
        app.key("Space")
        time.sleep(1)
        app.ask("turns")
        time.sleep(5)
        turns(app, "the tour while the video plays")
    finally:
        app.kill()
        shutil.rmtree(app.place, ignore_errors=True)


@measure
def exporting(_):
    """A minute of 1080p with captions."""
    app = person()
    try:
        app.start()
        opens(app)
        app.at_work(app.state())
        began, used = time.monotonic(), usage(app)[1]
        file = app.export("minute.mp4", resolution=1080, quality="recommended", range=[0, 60 * SECOND])
        took = time.monotonic() - began
        said("export of a minute of 1080p", f"{took:.1f} s, {probe(file)[0] / took:.1f} times as fast as it plays, {(usage(app)[1] - used) / took:.1f} cores")
    finally:
        app.kill()
        shutil.rmtree(app.place, ignore_errors=True)


@measure
def resting(app):
    """What the app uses while nothing happens."""
    time.sleep(2)
    app.ask("turns")
    used, began = usage(app)[1], time.monotonic()
    time.sleep(5)
    took = time.monotonic() - began
    memory, now = usage(app)
    said("doing nothing", f"{(now - used) / took * 100:.1f} % of a core, {len(app.ask('turns'))} turns in {took:.0f} s, {memory:.0f} MB")


@measure
def memory(_):
    """After opening the long project, and after opening ten projects one after another."""
    app = person()
    try:
        app.start()
        app.until("the window", lambda s: s["page"] == "home", 30)
        said("memory, the projects", f"{usage(app)[0]:.0f} MB")
        opens(app)
        time.sleep(3)
        said("memory, the long project", f"{usage(app)[0]:.0f} MB")
        after = []
        for path in copies(app, 10):
            opens(app, path)
            time.sleep(0.5)
            after.append(round(usage(app)[0]))
        time.sleep(2)
        said("memory, ten projects in turn", f"{usage(app)[0]:.0f} MB; after each {after}")
    finally:
        app.kill()
        shutil.rmtree(app.place, ignore_errors=True)


OWN = {"starting", "opening", "tour", "exporting", "memory"}


def main(words):
    if words[:1] == ["--list"]:
        return print("\n".join(MEASURES))
    if not words:
        sys.exit(__doc__)
    os.environ["NUZKY_APP"] = str(pathlib.Path(words[0]).resolve())
    names = words[1:] or list(MEASURES)
    if unknown := [n for n in names if n not in MEASURES]:
        sys.exit(f"nothing is called {', '.join(unknown)}; --list names what there is")
    make()
    began = time.monotonic()
    shared = [n for n in names if n not in OWN]
    for n in names:
        if n in OWN:
            MEASURES[n](None)
    if shared:
        with Long() as app:
            for n in shared:
                MEASURES[n](app)
    print(f"measured in {time.monotonic() - began:.0f} s on {os.cpu_count()} cores")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except rig.Failed as why:
        sys.exit(f"stopped: {str(why)[:600]}")
