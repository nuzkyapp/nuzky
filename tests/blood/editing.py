"""The timeline and the inspector over real media."""
import json
import shutil
import time

from app import Failed, clips
from rig import MEDIA, ROOT, SAMPLE, SECOND, Person, journey


def cut(app, us=SECOND):
    """One clip becomes two at `us`."""
    count = len(app.clips("main"))
    app.go(us)
    app.key("S")
    return app.until("the cut", lambda s: len(clips(s)) == count + 1)


@journey("a video becomes a project that is cut, undone, played in real time, saved, closed and opened again as it was left")
def first_run():
    with Person() as app:
        app.begin(SAMPLE)
        at = cut(app, 3 * SECOND)["timeUs"]
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: len(clips(s)) == 1)
        app.key("Ctrl+Shift+Z")
        app.until("the redo", lambda s: len(clips(s)) == 2)
        app.key("Space")
        app.until("playing", lambda s: s["playing"] and s["timeUs"] > at + SECOND)
        samples, end = [], time.monotonic() + 3
        while time.monotonic() < end:
            samples.append((time.monotonic(), app.state()["timeUs"]))
        app.key("Space")
        app.until("the pause", lambda s: not s["playing"])
        speed = (samples[-1][1] - samples[0][1]) / SECOND / (samples[-1][0] - samples[0][0])
        assert 0.93 < speed < 1.07, f"it plays at {speed:.3f} of real time"
        app.leave()
        assert len([c for t in json.loads(app.path.read_text())["tracks"] for c in t["clips"]]) == 2
        app.again()
        assert len(app.clips()) == 2
        app.open(app.path)
        app.until("the project", lambda s: s["page"] == "editor" and s["snapshot"]["path"] == str(app.path) and s.get("frame"))
        app.leave()


@journey("a picture dropped on the window joins the project, and a file that is not there is named without leaving the editor")
def files_dropped():
    with Person() as app:
        app.begin(SAMPLE)
        app.drop(ROOT / "assets/icon.png")
        app.until("the picture", lambda s: len(s["snapshot"]["project"]["assets"]) == 2)
        app.open(MEDIA / "none.mp4")
        app.sees("None of those files could be opened", "none.mp4 is not a file")
        assert app.state()["page"] == "editor"


@journey("the inspector steadies a clip, moves it in, rounds it, puts an effect on it, and four undos leave it as recorded")
def clip_looks():
    with Person() as app:
        clip = clips(app.begin(SAMPLE))[0]["id"]
        now = lambda: app.clips()[0]
        app.click(f"clip-{clip}")
        app.sees("spotlight-effect.mp4", "FHD · 30 fps", key="header")
        app.click("more")
        app.click("stabilize/fold")
        app.click("stabilize-on")
        app.sees("Zoomed in", key="stabilize", seconds=100)
        app.click("stabilize/fold")
        app.click("animation/fold")
        app.click("animation-Fade")
        app.click("animation/fold")
        app.sees("In: Fade", key="animation")
        app.click("crop-shape/fold")
        app.click("corners/circle")
        app.click("crop-shape/fold")
        app.click("tabs/color")
        app.click("add-effect")
        app.key("↓")
        app.key("Enter")
        app.until("the effect", lambda s: clips(s)[0].get("effects"))
        c = now()
        assert c["content"]["stabilize"]["type"] == "smooth" and c["animIn"]["kind"] == "fade" and c["content"]["shape"]["radius"] == 1, c
        for _ in range(4):
            app.key("Ctrl+Z")
        app.until("the clip as recorded", lambda s: not s["snapshot"]["canUndo"])
        c = now()
        assert not (c.get("effects") or c.get("animIn") or c["content"].get("shape") or c["content"].get("stabilize")), c


@journey("work in the background stops from the top bar and takes its edit back, and the launcher opens a plugin")
def stop_and_launch():
    with Person() as app:
        app.until("the start", lambda s: s["snapshot"])
        shutil.copytree(ROOT / "skills/nuzky-plugin/examples/export-xml", app.data / "plugins/export-xml")
        clip = clips(app.begin(SAMPLE))[0]["id"]
        app.click(f"clip-{clip}")
        app.click("more")
        app.click("stabilize/fold")
        app.click("stabilize-on")
        app.shows("stop-work", 10)
        app.click("stop-work")
        app.until("the clip without it", lambda s: not clips(s)[0]["content"].get("stabilize"))
        assert not app.find("stop-work")
        app.key("Ctrl+K")
        app.type("export x")
        app.sees("Export XML")
        app.key("Enter")
        app.sees("Export XML", key="inspector")
