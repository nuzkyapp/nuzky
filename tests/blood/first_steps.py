"""Get set up, the questions before a model is downloaded, downloads that stop and go on, the editor's keys, and the tour."""
import contextlib
import json
import re
import time

from app import Failed, clips
from rig import MEDIA, MODELS, SECOND, Agent, Person, ffmpeg, journey, place
from seeing import ENHANCER, detail
from talking import CZECH, generate


class Breaks:
    """A model whose first download loses its connection after so many bytes, as `Models` of tests/e2e reads its files."""

    def __init__(self, file, after):
        self.file, self.after = file, after

    def stat(self):
        return self.file.stat()

    @contextlib.contextmanager
    def open(self, mode):
        with self.file.open(mode) as file:
            after, self.after = self.after, None

            class Reader:
                seek = file.seek

                def read(self, count):
                    if after and file.tell() >= after:
                        raise ConnectionResetError
                    return file.read(count)
            yield Reader()


@contextlib.contextmanager
def downloads(paths, breaks=None):
    """The server the models come from, with `rate`, `fail` and `requests` of tests/e2e; gives it and its address."""
    from e2e.speech_model import Models
    server = Models({**paths, **{path: Breaks(paths[path], after) for path, after in (breaks or {}).items()}})
    try:
        yield server, f"http://127.0.0.1:{server.http.server_port}"
    finally:
        server.http.shutdown()
        server.http.server_close()


def kept(app):
    """The models in the app's own folder with the size of each."""
    return {p.name: p.stat().st_size for p in (app.data / "models").iterdir() if not p.name.endswith(".lock")}


def part(app):
    """How much of a model is there while it downloads."""
    return next((size for name, size in kept(app).items() if name.endswith(".part")), 0)


def length(app):
    return sum(c["durationUs"] for c in app.clips("main"))


def choose(app, chooser, name):
    app.click(chooser)
    app.named(name, "menu_item")


@journey("Get set up downloads what Czech captions need: it says when there is no room, when the server fails and goes on by itself after a dropped connection, by hand after Stop and after a restart", limit=300, needs=CZECH)
def get_set_up():
    from e2e.setup_captions import CS_TIMING, PATHS, SMALL, SMALL_PATH, VAD, mb
    full = mb(SMALL, VAD, CS_TIMING)
    whole = {name: (MODELS / name).stat().st_size for name in (SMALL, VAD, CS_TIMING)}
    ranges = lambda: [int(q["range"][6:-1]) for q in server.requests if q["path"] == SMALL_PATH and q["range"]]
    with downloads(PATHS, {SMALL_PATH: 60 << 20}) as (server, url), Person(env={"NUZKY_MODEL_URL": url, "NUZKY_TEST_FREE_MB": "100"}) as app:
        app.sees("Start your first video")
        app.click("get-set-up")
        app.sees("0 of 4 done", "Fast", "Balanced", "Most accurate", key="setup")
        choose(app, "setup-language", "Czech")
        app.click("model-small")
        app.sees(f"Download {full} MB", f"the Balanced model ({mb(SMALL)} MB), the Czech word timing model ({mb(CS_TIMING)} MB), and the voice detector (1 MB).", key="setup-panel")
        app.key("Tab")
        app.key("Tab")
        app.key("Enter")
        app.sees(f"{full - 100} MB more", key="step-foot")
        assert not server.requests and not kept(app) and not app.state()["jobs"]
        app.leave()
        del app.extra["NUZKY_TEST_FREE_MB"]
        app.again()
        app.click("row-setup")
        app.sees("Czech", f"Download {full} MB", key="setup")
        server.fail.add(SMALL_PATH)
        for _ in range(4):
            app.key("Tab")
        app.key("Enter")
        app.sees("speech model could not be downloaded", "Try again", key="setup-panel")
        assert "toast" not in app.outline()
        server.rate = 40 << 20
        app.key("Enter")
        app.until("the download that goes on after the connection was lost", lambda s: part(app) > 80 << 20)
        assert ranges() == [60 << 20], server.requests
        app.sees("Downloading speech model", "%", "Stop", key="step-foot")
        app.key("Enter")
        app.sees("Stopped. Resume download goes on where it stopped.", key="step-foot", seconds=3)
        stopped = part(app)
        app.key("Enter")
        app.until("the resumed download", lambda s: len(ranges()) == 2 and part(app) > stopped)
        assert ranges()[-1] == stopped
        app.close()
        app.sees("Quit Nuzky?", key="quitting")
        with contextlib.suppress(Failed):
            app.click("quitting/quit")
        assert app.ended() == 0
        left = part(app)
        app.again()
        app.click("row-setup")
        app.sees("the rest of the Balanced model", "MB downloaded", key="setup-panel")
        server.rate = 100 << 20
        app.click("step-way")
        app.until("the download after the restart", lambda s: len(ranges()) == 3)
        assert ranges()[-1] == left, (left, ranges())
        app.click("setup-skip")
        app.sees("Skipped", "Face and person models", key="setup")
        app.sees("1 of 4 done", key="setup", seconds=100)
        assert kept(app) == whole and "Skipped" not in app.text("setup-rail"), kept(app)
        app.click("setup-tab-captions")
        app.sees("Downloaded", "Next", key="setup-panel")
        app.key("Esc")
        requests, files = len(server.requests), kept(app)
        app.begin(MEDIA / "czech-talk.mp4")
        assert generate(app, "Simple")
        assert len(server.requests) == requests and kept(app) == files, server.requests[requests:]


@journey("on a computer without a graphics card the recommended model follows the language and the one picked stays, also after a restart; Settings removes it, the captions made with it stay and Nuzky chooses again", limit=240, needs=(*CZECH, "ggml-large-v3-turbo-q5_0.bin"))
def picked_model():
    from e2e.setup_captions import CS_TIMING, SMALL, TURBO, VAD
    with Person(models=(SMALL, TURBO, VAD, CS_TIMING), env={"NUZKY_TEST_SPEECH_CPU": "1"}) as app:
        models = ("base", "small", "large-v3-turbo-q5_0")

        def cards(recommended, chosen):
            app.until(f"{recommended} recommended and {chosen} chosen", lambda s: [(m, bool(app.find(f"model-{m}")["on"])) for m in models if "Recommended" in app.text(f"card-{m}")] == [(recommended, recommended == chosen)] and app.find(f"model-{chosen}")["on"])

        app.click("get-set-up")
        choose(app, "setup-language", "Czech")
        app.sees("recognises speech on its processor", key="setup-panel")
        cards("small", "large-v3-turbo-q5_0")
        app.click("model-base")
        choose(app, "setup-language", "English")
        cards("base", "base")
        choose(app, "setup-language", "Czech")
        cards("small", "base")
        app.leave()
        app.again()
        app.click("row-setup")
        cards("small", "base")
        app.click("model-small")
        app.key("Esc")
        app.begin(MEDIA / "czech-talk.mp4")
        made = generate(app, "Simple")
        app.key("Ctrl+,")
        app.click("settings-tab-models")
        app.sees("46% of words wrong in Czech · 3× quicker than Most accurate", "You picked this model; pick Most accurate to let Nuzky choose again.", key="settings-window")
        app.click("remove-small")
        app.sees("Balanced is removed. Captions now use Most accurate.", key="settings-window")
        assert SMALL not in kept(app) and app.find("model-large-v3-turbo-q5_0")["on"]
        listed = json.loads(app.cli("speech-models", "cs"))
        assert listed["picked_by_user"] is None and listed["used_without_model"] == "large-v3-turbo-q5_0", listed
        app.key("Esc")
        assert [c for c in app.clips() if c["content"].get("words")] == made
        app.click("speech-model")
        app.sees("Balanced (465 MB) · download")


@journey("the AI panel asks before it downloads the speech model: Not now leaves the agent without it for that turn, Stop ends the download within seconds, and Download lets it cut by the words", limit=240, needs=CZECH)
def panel_asks_for_model():
    from e2e.setup_captions import CS_TIMING, PATHS, SMALL, VAD, mb
    from e2e.speech_model import DECLINED, PROMPT
    from panel import Panel
    with downloads(PATHS) as (server, url), Panel({"NUZKY_MODEL_URL": url, "NUZKY_TEST_SPEECH_CPU": "1"}) as app:
        app.begin(MEDIA / "czech-talk.mp4")
        app.click("tab-captions")
        choose(app, "speech-language", "Czech")

        def tried():
            """How the agent's tries to transcribe ended since this was asked last."""
            log = app.folder / "fake/transcribe.jsonl"
            lines = log.read_text().splitlines() if log.exists() else []
            tried.seen, new = len(lines), lines[getattr(tried, "seen", 0):]
            return [json.loads(line) for line in new]

        def without():
            app.quiet()
            app.sees(DECLINED, key="ai")
            tries = tried()
            assert len(tries) == 4 and all("MODEL_DECLINED" in t["error"] for t in tries) and all(t["seconds"] < 1 for t in tries[1:]), tries

        app.send(PROMPT)
        app.shows("agent-model")
        assert f"a one-time download of {mb(SMALL, VAD, CS_TIMING)} MB for Czech speech" in app.find("agent-model-itself")["value"]
        app.key("Space")
        assert app.find("agent-model") and not app.state()["playing"]
        app.key("Esc")
        without()
        assert not app.find("agent-model") and not server.requests and not kept(app)
        server.rate = 20 << 20
        app.click("new-chat")
        app.send(PROMPT)
        app.shows("agent-model")
        app.key("Enter")
        app.sees("Downloading speech model", "%", key="work")
        app.ask("resize", width=1024, height=640)
        at = app.find("stop-work")
        assert at["x"] + at["width"] <= 1024, at
        app.shows("work")
        app.ask("resize", width=1440, height=900)
        began = time.monotonic()
        app.click("stop-work")
        app.until("the end of the download", lambda s: not any(j["status"] == "running" for j in s["jobs"]), 3)
        assert time.monotonic() - began < 3
        without()
        server.rate, before = 0, length(app)
        app.click("new-chat")
        app.send(PROMPT)
        app.shows("agent-model")
        app.click("agent-model/download")
        app.quiet(150)
        app.sees("Hotovo", "Cut retakes", key="ai")
        assert app.find("speech-model")["value"] == "Balanced (465 MB)", app.find("speech-model")
        assert [t["ok"] for t in tried()] == [True] and length(app) < before
        assert kept(app) == {name: (MODELS / name).stat().st_size for name in (SMALL, VAD, CS_TIMING)}, kept(app)


@journey("an agent that needs the person models has its edit at once and every other tool while Nuzky asks; Not now tells it at once, and the question goes with the job or the agent that asked", limit=300)
def models_for_a_person():
    from e2e.graphics import STAGE
    with downloads({}) as (server, url), Person(env={"NUZKY_MODEL_URL": url}) as app:
        app.begin(MEDIA / "talk.mp4")
        app.saved()

        def staged(agent):
            """The speaker put on a stage, which needs the models; its run and its clip."""
            run = agent.call("begin_run", label="Put them on a stage")["run_id"]
            began = time.monotonic()
            made = agent.call("apply_edits", run_id=run, request_id="one", edits=[{"type": "addGraphic", "startUs": SECOND, "durationUs": SECOND, "scene": STAGE}])["created"][0][0]
            assert time.monotonic() - began < 5
            app.shows("agent-model")
            return run, made

        def looks(agent):
            """Why the agent sees no picture, and how long it waited."""
            began = time.monotonic()
            try:
                agent.call("inspect_frames", times_us=[1_500_000])
            except Failed as why:
                return str(why), time.monotonic() - began
            raise Failed("the stage was drawn without its models")

        with Agent(app) as agent:
            run, made = staged(agent)
            why, _ = looks(agent)
            assert "the app is asking the user" in why, why
            began = time.monotonic()
            agent.call("get_state")
            assert time.monotonic() - began < 5 and app.find("agent-model")
            app.key("Esc")
            app.until("the question gone", lambda s: not app.find("agent-model"))
            why, waited = looks(agent)
            assert "MODEL_DECLINED" in why and "3D scene" in why and waited < 3, (why, waited)
            alone = {**STAGE, "three": {**STAGE["three"], "objects": STAGE["three"]["objects"][:1]}}
            agent.call("apply_edits", run_id=run, request_id="two", edits=[{"type": "updateGraphic", "clipId": made, "scene": alone}])
            agent.call("inspect_frames", times_us=[1_500_000])
            assert not app.find("agent-model")
            agent.call("end_run", run_id=run, action="discard")
        with Agent(app) as agent:
            staged(agent)
            why, _ = looks(agent)
            agent.call("job", job_id=re.search(r"as job (\w+)", why)[1], action="cancel")
            app.until("the question gone with its job", lambda s: not app.find("agent-model"))
            agent.count += 1
            agent.send({"jsonrpc": "2.0", "id": agent.count, "method": "tools/call", "params": {"name": "inspect_frames", "arguments": {"times_us": [1_500_000]}}})
            app.shows("agent-model")
            agent.process.kill()
            app.until("the question gone with its agent", lambda s: not app.find("agent-model"))
        assert not server.requests and "= error" not in app.outline()


@journey("Enhance asks before it downloads its model, Not now changes nothing, and Compare one frame downloads it, shows the frame before and after under a line, and enhances the clip from there", limit=300, needs=ENHANCER)
def compare_enhanced():
    from e2e.enhance import MODEL, YUNET
    small = place() / "small.mp4"
    ffmpeg("-i", MEDIA / "wide-head.mp4", "-t", "3", "-vf", "scale=640:360:flags=area", "-c:v", "libx264", "-crf", "24", "-pix_fmt", "yuv420p", small)
    with downloads({**{path: MODELS / name for path, name in MODEL.items()}, YUNET: MODELS / "yunet-2026may.onnx"}) as (server, url), Person(env={"NUZKY_MODEL_URL": url}) as app:
        clip = clips(app.begin(small))[0]["id"]
        on = lambda: bool(app.clips()[0]["content"].get("enhance"))
        app.go(1_500_000)
        app.click(f"clip-{clip}")
        app.click("more")
        app.click("enhance/fold")
        app.sees("640 × 360 to 1280 × 720, takes about", key="enhance")
        app.click("enhance-on")
        app.shows("enhance-clip")
        assert "a one-time download of 4 MB" in app.find("enhance-clip-itself")["value"]
        app.key("Esc")
        app.until("the question gone", lambda s: not app.find("enhance-clip"))
        app.click("compare-enhanced")
        app.sees("a one-time download of 4 MB", key="enhance-dialog")
        assert not on() and not server.requests
        server.rate = 2 << 20
        app.click("enhance-download")
        app.sees("Downloading the enhancing model", "%", key="enhance-dialog")
        app.sees("sharper", "The whole clip takes about", key="enhance-dialog", seconds=90)
        app.ask("drag", key="divider", dx=-600, dy=0)
        assert app.find("divider")["value"] == "0 % before"
        after = app.look("wipe")
        app.ask("drag", key="divider", dx=1100, dy=0)
        assert app.find("divider")["value"] == "100 % before"
        middle = (0.1, 0.1, 0.9, 0.9)
        assert detail(after, middle) > 1.15 * detail(app.look("wipe"), middle), "the frame after is no sharper than the one before"
        app.key("←")
        assert app.find("divider")["value"] == "95 % before"
        app.click("enhance-zoom/fit")
        app.key("Esc")
        app.until("the comparison gone", lambda s: not app.find("enhance-dialog"))
        assert not on()
        requests = len(server.requests)
        app.click("compare-enhanced")
        app.sees("sharper", key="enhance-dialog", seconds=90)
        app.click("enhance-start")
        app.until("enhancing", lambda s: on() and any(j["id"].startswith("enhance:") and j["status"] == "running" for j in s["jobs"]))
        app.key("S")
        app.until("a cut meanwhile", lambda s: len(clips(s)) == 2)
        app.key("Ctrl+Z")
        app.pick(clip)
        app.sees("1280 × 720, edges", "sharper", key="enhance", seconds=120)
        assert on() and len(server.requests) == requests


@journey("a new profile is asked once which editor's keys to use, Settings moves a key from another action and takes a Premiere Pro file, and the keys work, show in the tooltips and stay after a restart")
def own_keys():
    from e2e.keys import kys
    picked = place() / "picked.txt"
    app = Person(env={"NUZKY_TEST_PICK": str(picked)})
    app.first_launch = True
    with app:
        app.begin(MEDIA / "talk.mp4")

        def splits(chord):
            """Whether the keys cut the one clip in two; takes the cut back."""
            app.click("go-start")
            app.key("Shift+→")
            app.key(chord)
            cut = len(app.clips()) == 2
            if cut:
                app.key("Ctrl+Z")
                app.until("the undo", lambda s: len(clips(s)) == 1)
            return cut

        def settings():
            app.key("Ctrl+,")
            app.click("settings-tab-keyboard")
            app.sees("Split", key="keyboard")

        app.shows("keys-question")
        app.click("keys-capcut")
        assert splits("Ctrl+B") and not splits("S")
        settings()
        app.click("keys-split")
        app.sees("Press the new keys", key="row-split")
        app.key("Ctrl+K")
        app.sees("is the key of Search projects, actions and settings", "settings will have no key", key="clash")
        app.key("Enter")
        app.sees("No key", key="row-projects")
        app.key("Esc")
        assert not app.find("settings-window") and "K" in app.find("split")["name"], app.find("split")
        assert splits("Ctrl+K") and not splits("Ctrl+B") and not app.find("palette")
        settings()
        mine, notes = place() / "mine.kys", place() / "notes.txt"
        mine.write_text(kys([("cmd.sequence.razorateditline", False, "X"), ("cmd.edit.duplicate", False, "W"), ("cmd.file.export.movie", True, "M")]))
        notes.write_text("just some notes\n")
        picked.write_text(str(mine))
        app.click("import-keys")
        app.sees("Imported 3 keys from “mine.kys” over Premiere Pro's keys. Trim right of the playhead has no key now.", key="keys-status")
        picked.write_text(str(notes))
        app.click("import-keys")
        app.sees("Couldn't import “notes.txt”. This file has no keyboard shortcuts", key="keys-status")
        app.key("Esc")
        assert splits("X") and not splits("Ctrl+K")
        app.leave()
        app.again()
        app.shows("improve")
        app.key("Esc")
        app.reopen()
        assert not app.find("keys-question") and splits("X") and not splits("Ctrl+K")
        app.key("Ctrl+M")
        app.shows("export-dialog")


def at_step(app, title, seconds=30):
    """The tour's card with this title, off the video unless the step is about nothing else."""
    text = app.sees(title, key="tour", seconds=seconds)
    card, video = app.find("tour"), app.find("video-shown") or app.find("preview-frame")
    covers = card["x"] < video["x"] + video["width"] and video["x"] < card["x"] + card["width"] and card["y"] < video["y"] + video["height"] and video["y"] < card["y"] + card["height"]
    assert not covers, f"the card of {title} covers the video: {card} {video}"
    return text


def run_undo(app):
    return next(f"run-undo-{i}" for i in range(30) if app.find(f"run-undo-{i}"))


@journey("the tour from the first start: its card leads through one real edit with Undo and Redo, playing, cutting a word, a song, its ducking and Export, clicks beside the light do nothing, and it ends in Get set up", limit=180)
def tour():
    from e2e.tour import DEMO, REQUEST, SONG
    app = Person()
    app.first_launch = True
    with app:
        app.sees("Start your first video")
        assert not app.find("setup")
        app.click("try-sample")
        assert "1 of 8" in at_step(app, "Ask the AI to edit", 40)
        whole = length(app)
        app.type("my own words")
        assert app.find("ai-field")["value"] == REQUEST, app.find("ai-field")
        app.click("tab-text")
        assert not app.find("tab-text")["on"] and app.find("tour")
        app.click("ai-field")
        app.key("Enter")
        at_step(app, "Watch it edit")
        app.sees(DEMO, key="ai")
        app.event("RunChanged", lambda v: v)
        at_step(app, "One Undo takes it all back")
        cut, captions = length(app), len(app.clips("text"))
        assert cut < whole and captions
        app.sees(f"{(whole - cut) / SECOND:.1f}", f"added {captions} captions", key="ai")
        app.click(run_undo(app))
        app.sees("Undone. The video is back as it was.", key="tour")
        assert length(app) == whole and not app.clips("text")
        app.click("tour-redo")
        app.sees("Undo here takes back the whole edit", key="tour")
        assert length(app) == cut and len(app.clips("text")) == captions
        app.click("tour-next")
        at_step(app, "Play the result")
        first = min(app.clips("text"), key=lambda c: c["startUs"])
        assert first["startUs"] <= app.state()["timeUs"] < first["startUs"] + first["durationUs"]
        app.key("Space")
        app.until("playing", lambda s: s["playing"])
        app.key("F")
        app.sees("Play the result", key="tour")
        app.click("tour-next")
        at_step(app, "Fix anything by hand")
        app.sees("The video starts on “But”. Press Delete to cut it.", key="tour")
        assert not app.state()["playing"] and app.find("tab-transcript")["on"]
        app.key("Delete")
        at_step(app, "Add a song")
        assert length(app) < cut
        app.key("Enter")
        at_step(app, "Fine-tune what's selected")
        [song] = [c for t in app.state()["snapshot"]["project"]["tracks"] if t["kind"] == "audio" for c in t["clips"] if c["id"] in app.state()["selection"]]
        app.ask("resize", width=1024, height=640)
        at_step(app, "Fine-tune what's selected")
        app.click("duck")
        at_step(app, "Export when it's ready")
        app.shows("ai-field")
        app.ask("resize", width=1440, height=900)
        assert next(c for c in app.clips() if c["id"] == song["id"])["content"]["duckDb"] > 0
        app.key("Ctrl+K")
        app.shows("palette")
        assert not app.find("tour")
        app.key("Esc")
        assert "The AI in this tour was a demo." in at_step(app, "Export when it's ready")
        app.click("tour-connect")
        app.sees("Connect your AI", key="setup-panel")
        assert not app.find("tour")
        app.key("Esc")
        assert "AI demo" not in app.text("ai-head") and not app.find("ai-field")["value"] and DEMO in app.text("ai")


@journey("the tour again in the smallest window: Stop on the timeline keeps the cut, which one Undo and Redo take back and bring back, its samples join no projects, going home or Esc ends it, and the panel stays a demo until its turn ends", limit=180)
def tour_stopped():
    from e2e.tour import DEMO, SONG
    app = Person()
    app.first_launch = True

    def home():
        app.close()
        app.until("the projects", lambda s: s["page"] == "home")

    def again():
        app.click("row-tour")
        at_step(app, "Ask the AI to edit", 40)
        return length(app)

    with app:
        app.ask("resize", width=1024, height=640)
        app.click("row-setup")
        app.click("setup-sample")
        at_step(app, "Ask the AI to edit", 40)
        whole = length(app)
        app.key("Enter")
        app.until("the cut before the captions", lambda s: length(app) < whole and not app.clips("text"))
        app.click("run-stop")
        app.sees("You stopped it. What it changed so far stays", "Next", key="tour")
        cut = length(app)
        assert cut < whole and not app.clips("text") and "Done. I cut" not in app.text("ai")
        app.click("tour-next")
        at_step(app, "One Undo takes it all back")
        app.click(run_undo(app))
        app.sees("Undone.", key="tour")
        assert length(app) == whole
        app.click("tour-redo")
        app.sees("Undo here takes back the whole edit", key="tour")
        assert length(app) == cut
        home()
        assert not app.find("tour") and "Sample video" not in app.text("home-list")
        app.click("row-style")
        app.click("style-ai")
        app.sees(DEMO, key="ai")
        app.begin(MEDIA / "talk.mp4")
        app.shows("keys-question")
        app.key("Esc")
        home()
        whole = again()
        app.key("Enter")
        app.key("Esc")
        app.until("the tour gone", lambda s: not app.find("tour"))
        assert "AI demo" in app.text("ai-head")
        app.click("ai-stop")
        app.until("the end of the turn", lambda s: not app.find("ai-stop") and "AI demo" not in app.text("ai-head"))
        app.sees("Stopped", key="ai")
        home()
        whole = again()
        app.key("Enter")
        at_step(app, "One Undo takes it all back")
        for title in ("Play the result", "Fix anything by hand", "Add a song"):
            app.click("tour-next")
            at_step(app, title)
        row, lists = app.find(f"sound-{SONG}"), app.find("music-list")
        assert row["y"] + row["height"] <= lists["y"] + lists["height"], f"the song is cut off: {row} {lists}"
        app.key("Enter")
        at_step(app, "Fine-tune what's selected")
        app.key("Space")
        at_step(app, "Export when it's ready")
        assert any(c["content"].get("duckDb") for c in app.clips("audio"))
        app.key("Esc")
        assert not app.find("tour")
