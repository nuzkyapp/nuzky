"""The AI panel with tests/e2e/fake_agent and fake_codex in the place of the person's agents."""
import json
import os
import pathlib
import subprocess
import time

from app import clips
from rig import E2E, MEDIA, Person, journey, stand_in


class Panel(Person):
    def __init__(self, env=None, models=(), codex=False):
        agent = {"NUZKY_AGENT_CODEX": str(E2E / "fake_codex")} if codex else {"NUZKY_AGENT_CLAUDE": str(E2E / "fake_agent")}
        self.name = "Codex" if codex else "Claude Code"
        super().__init__(models, stand_in(self.name, **agent, **(env or {})))
        self.extra["NUZKY_FAKE_AGENT_LOG"] = str(self.folder / "fake")

    def begin(self, *media):
        s = super().begin(*(media or [MEDIA / "talk.mp4"]))
        self.key("Ctrl+J")
        self.sees(self.name, key="ai")
        return s

    def send(self, text):
        self.click("ai-field")
        self.type(text)
        self.key("Enter")

    def at_edit(self):
        return self.until("the agent's run", lambda s: s["snapshot"]["openRunLabel"], 60)

    def quiet(self, seconds=90):
        """Waits until the agent has finished."""
        end = time.monotonic() + seconds
        while self.find("ai-stop") or self.state()["snapshot"]["openRunLabel"]:
            assert time.monotonic() < end, f"still at work: {self.text('ai')[:800]}"
            time.sleep(0.05)

    def runs(self):
        log = self.folder / "fake/runs.jsonl"
        return [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []

    def numbered(self, key):
        return next(f"{key}-{i}" for i in range(30) if self.find(f"{key}-{i}"))

    def split_up(self, wish):
        """Three agents, each with its own look."""
        self.click("ai-team")
        self.click("team-count/3")
        self.click("team-looks")
        self.key("Esc")
        self.send(wish)
        self.sees("Shared by all agents", key="ai", seconds=90)


def cuts(app):
    before = len(clips(app.begin()))
    app.send("cut the pause at the start and add captions")
    app.at_edit()
    app.quiet()
    app.sees("Cut out 1 passage, 2.0", "Added 2 captions", key="ai")
    assert len(app.clips()) == before + 3
    app.click(app.numbered("run-undo"))
    app.until("the undo", lambda s: len(clips(s)) == before)
    app.sees("Undone:", key="ai")


@journey("Claude Code cuts and captions the open project under the lock, its card says what changed and takes it back")
def panel_cut():
    with Panel() as app:
        cuts(app)


@journey("Codex does the same")
def panel_codex():
    with Panel(codex=True) as app:
        cuts(app)


@journey("a choice the agent offers is the next message, and a message sent while it works joins the same turn")
def panel_steer():
    with Panel() as app:
        app.begin()
        app.send("options please")
        app.quiet()
        assert app.find("option-1") and not app.find("option-2")
        app.click("option-1")
        app.quiet()
        app.send("steer me please")
        app.at_edit()
        app.send("Also split it at 4 s")
        app.quiet()
        assert "split it at 4" in (app.folder / "fake/steered.jsonl").read_text()


@journey("Stop ends the agent within seconds, and a missing sign-in or a used-up plan says so")
def panel_stop():
    with Panel() as app:
        app.begin()
        app.send("slow edit please")
        app.at_edit()
        began = time.monotonic()
        app.click("ai-stop")
        app.quiet(10)
        assert time.monotonic() - began < 5
        app.sees("Stopped: ", key="ai")
        app.send("signin please")
        app.sees("Claude Code isn't signed in.", key="ai")
        app.key("Ctrl+A")
        app.key("Backspace")
        app.send("limit please")
        app.sees("Claude Code usage limit reached.", key="ai")


@journey("a screenshot, a photo and a video pasted from the clipboard go with the message, the pictures upright and no larger than a model takes")
def panel_paste():
    board = f"nuzky-test-{os.getpid()}"
    script = """ObjC.import('AppKit'); function run(a) { const b = $.NSPasteboard.pasteboardWithName(a[0]); b.clearContents;
      if (a[1] === 'picture') return b.setDataForType($.NSData.dataWithContentsOfFile(a[2]), 'public.png');
      return b.writeObjects($([$.NSURL.fileURLWithPath(a[2])])); }"""

    def put(kind, what):
        subprocess.run(["osascript", "-l", "JavaScript", "-e", script, board, kind, str(what)], check=True, capture_output=True)

    with Panel({"NUZKY_TEST_CLIPBOARD": board}) as app:
        from PIL import Image
        turned = Image.Exif()
        turned[0x0112] = 6
        Image.new("RGB", (400, 200), (200, 40, 40)).save(app.folder / "portrait-photo.jpg", exif=turned.tobytes())
        Image.new("RGB", (3000, 1500), (40, 40, 200)).save(app.folder / "screenshot.png")
        app.begin()
        put("picture", app.folder / "screenshot.png")
        app.click("ai-field")
        app.key("Ctrl+V")
        app.sees("Pasted ", key="ai")
        put("file", MEDIA / "talk.mp4")
        app.key("Ctrl+V")
        app.sees("Pasted ", "talk.mp4", key="ai")
        put("file", app.folder / "portrait-photo.jpg")
        app.key("Ctrl+V")
        app.sees("portrait-photo.jpg", key="ai")
        app.send("What is in what I attached?")
        app.quiet()
        app.sees("What is in what I attached?", "and 1 videos", key="ai")
        assert sorted(app.runs()[-1]["pictures"]) == [[200, 400], [1568, 784]], app.runs()[-1]["pictures"]


@journey("chats outlast a restart, and one opened again goes on in the agent's own session")
def panel_chats():
    with Panel() as app:
        app.begin()
        app.send("Hello there")
        app.quiet()
        app.click("new-chat")
        app.gone("Hello there", key="ai")
        app.send("Second chat")
        app.quiet()
        app.leave()
        app.again()
        app.open(app.path)
        app.until("the project", lambda s: s["page"] == "editor")
        if not app.find("ai"):
            app.key("Ctrl+J")
        app.sees("Second chat", key="ai")
        app.click("past-chats")
        app.sees("Hello there", "Second chat", "Open now")
        app.key("↓")
        app.key("Enter")
        app.gone("Second chat", key="ai")
        app.sees("Hello there", key="ai")
        app.send("Still there?")
        app.quiet()
        assert "--resume" in app.runs()[-1]["argv"]


@journey("three agents make three versions on copies; one is compared, used and undone", limit=240)
def panel_team():
    with Panel() as app:
        before = len(clips(app.begin()))
        app.split_up("Make it nice")
        app.quiet(180)
        app.sees("versions are ready", key="ai")
        app.click(app.numbered("looks-compare"))
        app.shows("versions")
        shared = len(app.clips())
        app.click("use-version")
        app.until("the version", lambda s: len(clips(s)) == shared + 1, 30)
        app.sees("are still here", key="ai")
        app.click(app.numbered("looks-undo"))
        app.until("the undo", lambda s: len(clips(s)) == before, 30)


@journey("an export the agent leaves running outlasts its turn, and Stop ends it", limit=180)
def panel_job():
    with Panel({"FAKE_AGENT_OLD": "1"}) as app:
        app.begin()
        clip = clips(app.state())[0]
        app.edit(*[{"type": "addClip", "assetId": clip["content"]["assetId"], "startUs": None, "trackId": None}] * 23)
        app.send("Export it, a long job")
        app.quiet(120)
        app.sees("Exporting", key="ai")
        app.click("stop-jobs")
        app.gone("Exporting", key="ai")


def alive(pid):
    return subprocess.run(["ps", "-p", str(pid)], capture_output=True).returncode == 0


@journey("when Nuzky is killed its three agents end, their copies go, and the project opens without a question", limit=240)
def panel_crash():
    with Panel() as app:
        app.begin()
        app.split_up("Make it nice, take long")
        end = time.monotonic() + 60
        while len(app.runs()) < 4 and time.monotonic() < end:
            time.sleep(0.1)
        pids = [r["pid"] for r in app.runs()]
        assert len(pids) == 4
        app.saved()
        app.kill()
        end = time.monotonic() + 30
        while (left := [p for p in pids if alive(p)]) and time.monotonic() < end:
            time.sleep(0.2)
        assert not left, f"agents still run: {left}"
        app.again()
        app.open(app.path)
        s = app.until("the project", lambda s: s["page"] == "editor")
        assert not s["snapshot"]["recovery"]
        end = time.monotonic() + 10
        while (copies := list(pathlib.Path(app.data).rglob("agent-copies/*"))) and time.monotonic() < end:
            time.sleep(0.2)
        assert not copies, copies


@journey("three agents split one video into parts on one track, one undo takes all back, one stopped leaves the others at work, and Stop all keeps what they did", limit=240)
def panel_split():
    with Panel() as app:
        before = app.begin()["snapshot"]["project"]["tracks"]
        titles = lambda: sorted(c["content"]["text"] for c in app.clips("text"))

        def split(wish):
            app.click("ai-team")
            app.click("team-count/3")
            app.click("team-split")
            app.key("Esc")
            app.send(wish)
            app.until("the agents", lambda s: s["snapshot"]["openRunLabel"], 60)

        split("Make it nice")
        app.quiet(150)
        assert titles() == ["Part 1", "Part 2", "Part 3"] and len([t for t in app.state()["snapshot"]["project"]["tracks"] if t["kind"] == "text"]) == 1, titles()
        app.sees("Video má 3 titulky", key="ai")
        app.click(app.numbered("run-undo"))
        app.until("the undo", lambda s: s["snapshot"]["project"]["tracks"] == before)
        done = len(list((app.folder / "fake").glob("titled-*")))
        split("This will take long")
        end = time.monotonic() + 60
        while len(list((app.folder / "fake").glob("titled-*"))) < done + 3:
            assert time.monotonic() < end, "the agents have not put their titles in"
            time.sleep(0.1)
        app.click("stop-member")
        app.ask("wait", ms=1500)
        assert app.state()["snapshot"]["openRunLabel"] and app.find("ai-stop"), "the other agents stopped too"
        app.click("ai-stop")
        app.quiet(20)
        assert titles() == ["Part 1", "Part 2", "Part 3"], titles()
        end = time.monotonic() + 15
        while left := [r["pid"] for r in app.runs() if alive(r["pid"])] + list(pathlib.Path(app.data).rglob("agent-copies/*")):
            assert time.monotonic() < end, f"of the agents stay {left}"
            time.sleep(0.2)


@journey("a run the agent takes back itself offers no undo, and the undo of an older card leaves the person's own edit")
def panel_taken_back():
    with Panel() as app:
        before = app.begin()["snapshot"]["project"]["tracks"]
        app.send("take it back")
        app.quiet()
        app.sees("Vyzkoušeno.", key="ai")
        assert app.state()["snapshot"]["project"]["tracks"] == before
        assert not any(app.find(f"run-undo-{i}") for i in range(10)), "it offers to undo what is gone"
        app.send("fix, then take it back")
        app.quiet()
        app.until("the cut", lambda s: sum(c["durationUs"] for c in clips(s)) == sum(c["durationUs"] for t in before for c in t["clips"]) - 2_000_000)
        assert not app.clips("text")


@journey("ChatGPT on the person's plan edits through the same tools, its card takes it back, and a used-up plan, a refusal and a missing sign-in say so")
def panel_chatgpt():
    from e2e.ai_panel import ChatGptPanelServer
    from e2e.chatgpt import SCOPES
    server = ChatGptPanelServer()
    app = Person(env={"NUZKY_CHATGPT_ISSUER": server.url, "NUZKY_TEST_BROWSER": "/usr/bin/true"})
    app.data.mkdir(parents=True, exist_ok=True)
    (app.data / "chatgpt.json").write_text(json.dumps({"host_id": "urn:uuid:0a0f5a9e-3c0f-4a53-9b0e-6d7f3c1b2a10", "client_id": "oaiapp_e2e", "subject": "e2e-editor", "email": "editor@example.test"}))
    keychain = app.folder / "keychain.json"
    keychain.write_text(json.dumps({"client_id": "oaiapp_e2e", "access_token": "e2e-access", "refresh_token": "e2e-refresh", "id_token": "e2e-id",
                                    "expires_at": int(time.time()) + 3600, "scopes": SCOPES.split()}))
    with app:
        app.begin(MEDIA / "talk.mp4")
        app.key("Ctrl+J")
        app.sees("Using ChatGPT plan", "GPT E2E Sol", key="ai")
        send = lambda text: (app.click("ai-field"), app.key("Ctrl+A"), app.type(text), app.key("Enter"))
        send("Split the clip at 2 s")
        app.until("the split", lambda s: len(clips(s)) == 2 and not s["snapshot"]["openRunLabel"], 40)
        app.sees("The clip is split at 2 s.", "Split talk.mp4", key="ai")
        while app.find("ai-stop"):
            time.sleep(0.1)
        app.click(next(f"run-undo-{i}" for i in range(30) if app.find(f"run-undo-{i}")))
        app.until("the undo", lambda s: len(clips(s)) == 1)
        send("limit please")
        app.sees("ChatGPT can't run on your plan right now.", key="ai")
        send("Please refuse this")
        app.sees("ChatGPT stopped with an error.", "The prompt is not valid.", key="ai")
        assert app.find("ai-field")["value"] == "Please refuse this", "the message is lost"
        keychain.unlink()
        send("Hello after sign-out")
        app.sees("ChatGPT isn't signed in.", key="ai")
        assert not server.errors and all(r["authorization"] == "Bearer e2e-access" for r in server.requests), server.errors
        log = (app.data / "logs/nuzky.log").read_text()
        assert "invalid_prompt" in log and "The prompt is not valid" not in log and "e2e-access" not in log


@journey("a message from the phone's page reaches the AI panel, its run shows on the page, and a choice and Stop work from there", limit=180)
def phone_ai():
    import re
    from e2e.share import Page
    with Panel() as app:
        app.begin()
        length = sum(c["durationUs"] for c in app.clips("main"))
        app.click("share")
        app.sees("No one is connected yet")
        page = Page(re.search(r"http://[^\s\"]+", app.outline()).group(0))
        page.cookie = page.request("GET", "/?k=" + page.key)[1]["set-cookie"].split(";")[0]
        app.key("Esc")

        def shows(what, fits, seconds=60):
            end = time.monotonic() + seconds
            while not ((s := page.state()) and fits(s)):
                assert time.monotonic() < end, f"{what} does not show on the page: {json.dumps(s, ensure_ascii=False)[:1200]}"
                time.sleep(0.2)
            return s

        page.act(action="send", text="cut the pause")
        shows("the agent at work", lambda s: s["working"] or s["lock"], 30)
        done = shows("the run", lambda s: not s["working"] and not s["lock"] and any(i["kind"] == "run" for i in s["items"]))
        run = next(i for i in done["items"] if i["kind"] == "run")
        assert done["items"][0] == {"kind": "user", "text": "cut the pause"} and run["label"] == "Tighten the start" and run["changes"], done["items"]
        assert sum(c["durationUs"] for c in app.clips("main")) == length - 2_000_000
        app.sees("cut the pause", key="ai")
        page.act(action="send", text="options")
        asked = shows("the choice", lambda s: any(i["kind"] == "options" and i["open"] for i in s["items"]))
        choice = next(i for i in asked["items"] if i["kind"] == "options")
        assert choice["options"] == ["The first take", "The last take"], choice
        page.act(action="choose", id=choice["id"], label="The last take")
        shows("what was chosen", lambda s: not s["working"] and any(i["kind"] == "options" and i["chosen"] == "The last take" for i in s["items"]))
        page.act(action="send", text="slow")
        shows("the slow agent", lambda s: s["working"] and s["lock"])
        began = time.monotonic()
        page.act(action="stop")
        shows("the stop", lambda s: not s["working"] and not s["lock"], 15)
        assert time.monotonic() - began < 10
