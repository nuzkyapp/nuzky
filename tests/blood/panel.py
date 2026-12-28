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


@journey("a picture and a video pasted from the clipboard go with the message")
def panel_paste():
    board = f"nuzky-test-{os.getpid()}"
    script = """ObjC.import('AppKit'); function run(a) { const b = $.NSPasteboard.pasteboardWithName(a[0]); b.clearContents;
      if (a[1] === 'picture') return b.setDataForType($.NSData.dataWithContentsOfFile(a[2]), 'public.png');
      return b.writeObjects($([$.NSURL.fileURLWithPath(a[2])])); }"""

    def put(kind, what):
        subprocess.run(["osascript", "-l", "JavaScript", "-e", script, board, kind, str(what)], check=True, capture_output=True)

    with Panel({"NUZKY_TEST_CLIPBOARD": board}) as app:
        app.begin()
        put("picture", MEDIA / "face-open.png")
        app.click("ai-field")
        app.key("Ctrl+V")
        app.sees("Pasted ", key="ai")
        put("file", MEDIA / "talk.mp4")
        app.key("Ctrl+V")
        app.sees("Pasted ", "talk.mp4", key="ai")
        app.send("What is in what I attached?")
        app.quiet()
        sent = app.sees("What is in what I attached?", key="ai")
        assert "picture" in sent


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
