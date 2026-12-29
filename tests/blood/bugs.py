"""Bugs the app meets in its own code: what the person or the agent hears of them, and that the rest goes on."""
import json
import pathlib
import subprocess

from app import Failed
from rig import ROOT, SAMPLE, Agent, Person, journey, place


class Trips(Person):
    """The app with a file in which a bug is asked for, met once at the place it names."""

    def __init__(self):
        self.asked = place() / "bug"
        super().__init__(env={"NUZKY_TEST_BUGS": str(self.asked)})

    def trip(self, where):
        self.asked.write_text(where)

    def told(self, thread):
        assert not self.asked.exists(), "the bug was not met"
        log = (self.data / "logs/nuzky.log").read_text()
        assert f"Thread {thread} panicked at " in log and "bounds_check" in log, log
        assert self.process.poll() is None


@journey("a bug while a frame is drawn is told in the preview, stops playback, and the next seek draws again")
def bug_in_the_preview():
    with Trips() as app:
        app.begin(SAMPLE)
        app.until("the frame", lambda s: s.get("frame"))
        app.key("Space")
        app.until("playing", lambda s: s["playing"] and s["timeUs"] > 300_000)
        app.trip("preview")
        state = app.until("the message", lambda s: s["engineError"])
        why = state["engineError"]
        assert why.startswith("Rendering failed (bounds_check") and why.endswith("). Change the project or move the playhead to try again."), why
        app.until("playback to stop", lambda s: not s["playing"])
        app.sees("Rendering failed")
        app.told("preview-engine")
        app.go(2_000_000)
        app.until("the frame there", lambda s: not s["engineError"] and s["frame"]["timeUs"] == 2_000_000)
        assert "Rendering failed" not in app.outline()
        app.key("Space")
        app.until("playing again", lambda s: s["playing"] and s["timeUs"] > 2_300_000)


@journey("a bug in an agent's tool answers TOOL_FAILED and one in its job JOB_FAILED, the agent goes on, and the project closes and opens again")
def bug_in_a_tool():
    with Trips() as app:
        app.begin(SAMPLE)
        app.saved()
        with Agent(app) as agent:
            app.trip("tool")
            try:
                agent.call("get_state")
                raise AssertionError("the tool answered")
            except Failed as said:
                assert "TOOL_FAILED: worker panicked" in str(said), said
            app.told("nuzky-tool")
            assert "spotlight-effect.mp4" in json.dumps(agent.call("get_state"))
            with agent.run("Export"):
                app.trip("job")
                job = agent.call("export_video", path=str(app.place / "first.mp4"), resolution=360, fps=30)
                while job["status"] == "running":
                    job = agent.call("job", job_id=job["job_id"], action="wait", timeout_s=25)
                assert job["status"] == "failed" and job["error"] == "JOB_FAILED: worker panicked", job
                app.told("nuzky-export")
                agent.wait(agent.call("export_video", path=str(app.place / "second.mp4"), resolution=360, fps=30))
        assert (app.place / "second.mp4").stat().st_size > 10_000 and not (app.place / "first.mp4").exists()
        first = app.path
        app.opens(SAMPLE)
        app.open(first)
        app.until("the first project", lambda s: s["page"] == "editor" and s["snapshot"] and s["snapshot"]["path"] == str(first))
        assert not app.state()["snapshot"].get("readOnly")


@journey("a bug in a request of the window's own is told, and the project closes and opens again")
def bug_in_a_request():
    with Trips() as app:
        app.begin(SAMPLE)
        app.saved()
        clip = app.clips()[0]["id"]
        app.trip("request")
        app.refuses("CRASHED", "BeatPlans", clip_id=clip, expected_epoch=app.epoch)
        app.told("request")
        first = app.path
        app.opens(SAMPLE)
        app.open(first)
        app.until("the first project", lambda s: s["page"] == "editor" and s["snapshot"] and s["snapshot"]["path"] == str(first))
        assert not app.state()["snapshot"].get("readOnly")


@journey("the empty top bar moves the window and its buttons do not, a clip's menu, the list of fonts and a tooltip go when the person leaves the window; the window's own native code, in windows nobody sees")
def window():
    with Person() as app:
        app.begin(SAMPLE)
        presses = lambda: app.state()["barPresses"]
        bar = app.find("top-bar")
        for y in (4, 30, 56):
            before = presses()
            app.ask("click", x=bar["x"] + 420, y=y)
            assert presses() == before + 1, y
        for key in ("settings", "ask-ai", "ask-ai"):
            before = presses()
            button = app.find(key)
            app.ask("click", x=button["x"] + button["width"] / 2, y=button["y"] + 3)
            assert presses() == before, key
            app.key("Escape")
        app.ask("front", on=True)
        clip = next(c["id"] for t in app.state()["snapshot"]["project"]["tracks"] for c in t["clips"])
        app.ask("right_click", key=f"clip-{clip}")
        app.shows("menu")
        app.ask("front", on=False)
        app.gone(key="menu")
        title = app.edit({"type": "addText", "startUs": 0, "text": "Hook", "style": {"fontSize": 100, "color": "#ffffff"}})["tracks"][-1]["clips"][0]["id"]
        app.pick(title)
        app.ask("front", on=True)
        app.click("font")
        app.shows("font-search")
        app.ask("front", on=False)
        app.gone(key="font-search")
        app.ask("front", on=True)
        app.ask("hover", key="settings")
        app.shows("tip")
        app.ask("front", on=False)
        app.gone(key="tip")
    native, blood = ROOT / "blood/shell/native", [p.parents[1] for p in (pathlib.Path.home() / ".cache/blood/v1/pkgs").glob("*/mac/shell_mac.m")]
    assert blood, "blood pkg fetch has not brought Blood's ui"
    ui, program = blood[0], place() / "window"
    parts = [w for f in ("AppKit", "Metal", "QuartzCore", "CoreText", "CoreGraphics", "ImageIO", "UniformTypeIdentifiers", "Carbon", "CoreVideo", "IOSurface") for w in ("-framework", f)]
    subprocess.run(["clang", "-std=gnu23", "-fobjc-arc", "-w", f"-I{ui}", f"-I{ui}/mac", f"-I{native}", ROOT / "tests/blood/window.m", native / "window.m", native / "queue.m",
                    ui / "mac/shell_mac.m", ui / "mac/metal_mac.m", ui / "mac/a11y_mac.m", *parts, "-o", program], check=True)
    env = {"HOME": str(place()), "CFFIXED_USER_HOME": str(place()), "TMPDIR": str(place()), "PATH": "/usr/bin:/bin"}
    done = subprocess.run([program], env=env, capture_output=True, text=True, timeout=60)
    assert done.returncode == 0, done.stderr
