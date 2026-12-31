"""The accounts, what Nuzky sends and says about itself, and the settings that reach outside its window: signing in to the real account
server of account/ and to the ChatGPT server of tests/e2e, two computers in sync, reports, agents outside Nuzky and the terminal."""
import contextlib
import json
import os
import re
import shutil
import subprocess
import time
import types
import urllib.parse

from app import Failed
from rig import E2E, EXAMPLES, MEDIA, SECOND, Agent, Person, journey, place, probe, samples, stand_in

EMAIL, GOOGLE = "creator@example.test", "friend@example.test"


def soon(what, ready, seconds=20):
    """Waits for something outside the window and answers it."""
    end = time.monotonic() + seconds
    while not (got := ready()):
        if time.monotonic() > end:
            raise Failed(f"{what} did not happen")
        time.sleep(0.1)
    return got


def read(path):
    return json.loads(path.read_text()) if path.exists() else {}


@contextlib.contextmanager
def account_server(token_seconds=60):
    """The account server with a mock Google and its mail in files; its access tokens are renewed at every check unless they last longer."""
    from e2e.account import needs, setup
    if missing := needs():
        raise Failed(missing)
    r = types.SimpleNamespace(work=place() / "server", env={})
    r.work.mkdir()
    setup(r, token_seconds)
    try:
        yield r
    finally:
        r.server.terminate()
        r.server.wait(10)


class Computer(Person):
    """A computer with Nuzky and a browser of its own, for the account of `server`."""

    def __init__(self, server, name="app"):
        self.browser = types.SimpleNamespace(work=place() / f"{name}-browser", endpoints=server.endpoints)
        self.browser.work.mkdir()
        env = {k: v.replace(str(server.work), str(self.browser.work)) for k, v in server.env.items()}
        self.vault = self.browser.work / "account-keychain.json"
        super().__init__(env=stand_in(name, **env, NUZKY_TEST_ACCOUNT_KEYCHAIN=str(self.vault)), name=name)

    def tokens(self):
        return read(self.vault)

    def account(self):
        """Settings › Account, shown anew, which checks the sign-in."""
        self.key("Esc")
        self.key("Ctrl+,")
        self.click("settings-tab-account")
        self.gone("Checking your sign-in", key="settings-window")

    def signs_in(self, how="email", mode="email", email=EMAIL):
        """Presses the button `how`; the browser then does what `mode` says. Answers the addresses it opened."""
        from e2e.account import browse, visits
        browse(self.browser, mode, email)
        self.click(how)
        if mode != "ignore":
            self.sees(email, "Sign out", key="settings-window")
        return visits(self.browser)


def asked(visits):
    return dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(visits[0]["url"]).query))


def nowhere(app, *secrets):
    """Fails when the window, the log or any file of the app holds one of these."""
    said = {"the window": app.outline()}
    said.update({str(f): f.read_bytes().decode(errors="replace") for f in app.folder.rglob("*") if f.is_file() and f.stat().st_size < 5 << 20})
    leaks = [where for where, text in said.items() if any(s in text for s in secrets)]
    assert not leaks and all(secrets), f"told in {leaks}"


@journey("the Nuzky account signs up with the mailed code and in with Google, renews its tokens and shows them nowhere, outlives a restart, signs out on "
         "the server too, ends with a deleted account and stays signed in while the server is away", limit=240)
def account():
    from e2e.account import browse, delete_in_browser, refresh_refused, settled, visits as opened
    with account_server() as server, Computer(server) as app:
        app.begin(MEDIA / "talk.mp4")
        app.key("Ctrl+K")
        app.type("sign in")
        app.named("Nuzky account", "option")
        app.sees("Sign in to Nuzky", "Both open your browser.")
        app.signs_in(mode="ignore")
        app.sees("Continue in your browser…")
        app.click("cancel-sign-in")
        app.shows("email")
        assert not app.find("account-problem") and not app.tokens()

        visits = app.signs_in()
        query = asked(visits)
        assert (query["client_id"], query["code_challenge_method"], query["scope"]) == ("nuzky-desktop", "S256", "openid email profile offline_access nuzky")
        assert re.fullmatch(r"http://127\.0\.0\.1:\d+/auth/callback", query["redirect_uri"]) and "provider" not in query and "prompt" not in query
        assert "You're signed in" in (app.browser.work / "browser.html").read_text() and visits[-1]["url"].endswith("/done")
        first = app.tokens()
        assert set(first) == {"access_token", "refresh_token", "expires_at"} and read(app.data / "account.json")["email"] == EMAIL
        nowhere(app, first["access_token"], first["refresh_token"])
        browse(app.browser, "email")
        app.click("account-main")
        assert soon("the account's page", lambda: opened(app.browser))[0] == {"method": "GET", "url": server.endpoints["url"] + "/account", "status": 200}

        app.account()
        soon("renewing", lambda: app.tokens().get("refresh_token") not in (None, first["refresh_token"]))
        assert app.tokens()["access_token"] != first["access_token"] and EMAIL in app.text("settings-window")
        nowhere(app, app.tokens()["access_token"], app.tokens()["refresh_token"])
        app.key("Esc")
        app.leave()
        app.again()
        app.account()
        app.sees(EMAIL, "Sign out", key="settings-window")
        app.click("settings-tab-privacy")
        app.sees("Your style and caption styles sync with your Nuzky account.", "Nuzky account: Signed in", key="settings-window")
        app.account()

        view = types.SimpleNamespace(work=app.browser.work, endpoints=server.endpoints, s=types.SimpleNamespace(run=lambda *_: {"text": app.text("settings-window")}))
        spent = settled(view)
        app.click("sign-out")
        app.sees("Last signed in as", EMAIL, "Continue with Google", key="settings-window")
        assert not app.tokens() and refresh_refused(server, spent)

        visits = app.signs_in("google", "google", GOOGLE)
        query = asked(visits)
        assert query["provider"] == "google" and query["prompt"] == "login"
        assert not any(v["status"] == 200 and urllib.parse.urlsplit(v["url"]).path == "/sign-in" for v in visits), visits
        assert "friend" in app.text("signed-in").split(GOOGLE)[0]
        assert delete_in_browser(app.browser) == 200
        app.account()
        app.sees("Your sign-in ended. Sign in again to keep using your account.", "Last signed in as", GOOGLE, key="settings-window")
        assert not app.tokens()

        query = asked(app.signs_in("last-time-other", "email"))
        assert query["prompt"] == "login" and "provider" not in query
        kept = settled(view)
        server.server.terminate()
        server.server.wait(10)
        app.account()
        app.sees(EMAIL, "Sign out", key="settings-window")
        assert not app.find("account-problem") and app.tokens()["refresh_token"] == kept
        app.click("sign-out")
        app.sees("Signed out on this computer, but Nuzky couldn't reach the account server", "Continue with email", key="settings-window")
        assert not app.tokens()


@journey("ChatGPT signs in with keys of its own kept out of sight, renews after a restart without the browser, signs out there too, and says when it was "
         "refused or may not use the plan", limit=180)
def chatgpt():
    from e2e.chatgpt import CLIENT, EMAIL as EDITOR, SCOPES, Server
    work = place() / "server"
    work.mkdir()
    server = Server(work)
    page = work / "browser.html"
    app = Person(env=stand_in("browser", NUZKY_CHATGPT_ISSUER=server.url, NUZKY_TEST_BROWSER=str(E2E / "fake_browser"), NUZKY_FAKE_BROWSER_PAGE=str(page),
                              NUZKY_AGENT_CLAUDE=str(E2E / "fake_agent"), NUZKY_FAKE_AGENT_LOG=str(place() / "fake")))
    vault = app.folder / "keychain.json"

    def opens():
        """ChatGPT account… in the menu of the AI panel's agents."""
        if not app.find("ai"):
            app.key("Ctrl+J")
        app.shows("ai-agent")
        app.click("ai-agent")
        app.named("ChatGPT account…")
        app.shows("settings-window")
        app.gone("Checking your ChatGPT sign-in", key="settings-window")

    def kept():
        """What the keychain has is what the server gave last, and nobody else has it."""
        tokens, given = read(vault), server.issued[-1]
        assert all(tokens[k] == given[k] for k in ("access_token", "refresh_token", "id_token")) and tokens["scopes"] == given["scope"].split()
        vault.rename(work / "aside")
        nowhere(app, *(one[k] for one in server.issued for k in ("access_token", "refresh_token", "id_token")))
        (work / "aside").rename(vault)
        return tokens

    with app:
        app.begin(MEDIA / "talk.mp4")
        opens()
        assert not vault.exists()
        app.click("continue-chatgpt")
        app.sees(EDITOR, "Using ChatGPT plan", key="settings-window")
        [auth] = server.authorize
        assert (auth["client_id"], auth["agent_name_hint"], auth["scope"], auth["code_challenge_method"]) == ("dynamic_agent_client", "Nuzky", SCOPES, "S256")
        assert "You're signed in to ChatGPT" in page.read_text() and server.jwks_requests == 1
        first, known = kept(), read(app.data / "chatgpt.json")
        assert known["host_id"] == auth["ext_agent_host_id"] and known["client_id"] == CLIENT

        app.key("Esc")
        app.leave()
        app.again()
        app.reopen()
        opens()
        soon("renewing", lambda: len(server.issued) == 2 and read(vault).get("refresh_token") == server.issued[1]["refresh_token"])
        app.sees(EDITOR, "Using ChatGPT plan", key="settings-window")
        assert len(server.authorize) == 1 and server.tokens[1]["refresh_token"] == first["refresh_token"]
        now = kept()

        app.click("chatgpt-sign-out")
        app.sees("Last signed in as", EDITOR, "Continue with ChatGPT", key="settings-window")
        assert server.revokes == [{"token": now["refresh_token"], "token_type_hint": "refresh_token", "client_id": CLIENT}] and not vault.exists()
        server.denied = True
        app.click("continue-chatgpt")
        app.sees("Signing in was cancelled in the browser. Continue with ChatGPT to try again.", key="settings-window")
        assert not vault.exists() and len(server.tokens) == 2
        server.denied, server.plan = False, False
        app.click("continue-chatgpt")
        app.sees(EDITOR, "Nuzky can't use your ChatGPT plan yet", key="settings-window")
        assert "Using ChatGPT plan" not in app.text("settings-window")
        kept()
        assert not server.errors, server.errors


MINE = "# How I edit\n\n## Your rules\n- Keep every laugh.\n"
CAPTIONS = {"type": "addCaptions", "style": {"fontSize": 72.0, "color": "#ffd400"}, "segments": [{"startUs": 0, "endUs": SECOND, "text": "Ahoj Jano"}]}


@journey("two computers signed in to one account end with the same style and caption styles: what each had, saved or deleted, the newer of two changes of the "
         "style, one an older Nuzky wrote, and what changed while one was off; a computer signed out keeps to itself", limit=300)
def two_computers():
    from e2e.account_sync import NEWER_HERE, THEIRS, OtherComputer
    from e2e.style import OLD

    class Desk(Computer):
        def style(self):
            return (self.data / "EDIT.md").read_text() if (self.data / "EDIT.md").exists() else None

        def writes(self, text):
            (self.data / "EDIT.md").write_text(text)

        def looks(self):
            return sorted(s["name"] for s in read(self.data / "caption-styles.json") or [])

        def saves(self, name):
            """The look of the caption becomes one of My styles."""
            self.key("Esc")
            self.pick(self.clips("text")[0]["id"])
            self.click("save-look")
            self.key("Ctrl+A")
            self.type(name)
            self.key("Enter")
            self.shows(f"own-style-{name}")

        def syncs(self):
            self.account()
            self.until("the sync before", lambda _: not self.find("sync-now")["off"])
            self.click("sync-now")
            self.sees("Synced just now", key="sync")

    with account_server(3600) as server, Desk(server, "laptop") as laptop, Desk(server, "studio") as studio:
        both = (laptop, studio)
        alike = lambda what, fits: soon(what, lambda: all(fits(app) for app in both), 30)
        for app, name in ((laptop, "Mine"), (studio, "Team yellow")):
            app.begin(MEDIA / "talk.mp4")
            app.edit(CAPTIONS)
            app.saves(name)
        laptop.writes(MINE)
        laptop.event("StyleChanged")
        laptop.account()
        laptop.signs_in()
        laptop.sees("Synced just now", key="sync")
        studio.account()
        studio.signs_in(mode="email")
        studio.sees("Synced just now", key="sync")
        laptop.syncs()
        alike("sharing what each had", lambda app: app.style() == MINE and app.looks() == ["Mine", "Team yellow"])
        laptop.key("Esc")
        laptop.pick(laptop.clips("text")[0]["id"])
        laptop.shows("own-style-Team yellow")

        laptop.saves("Mine 2")
        studio.key("Esc")
        studio.pick(studio.clips("text")[0]["id"])
        studio.click("own-style-Mine")
        studio.ask("right_click", key="own-style-Mine")
        studio.named("Delete")
        studio.saves("Theirs 2")
        for app in (*both, laptop):
            app.syncs()
        alike("what both changed", lambda app: app.looks() == ["Mine 2", "Team yellow", "Theirs 2"])

        laptop.writes(THEIRS)
        laptop.event("StyleChanged", seconds=10)
        studio.writes(NEWER_HERE)
        for app in (*both, laptop):
            app.syncs()
        alike("the newer change", lambda app: app.style() == NEWER_HERE)
        assert any(v["label"] == "From another device" for v in laptop.req("StyleView")["versions"])

        old = OtherComputer(server.endpoints["url"], server.endpoints["mail"])
        old.write("style", {"text": OLD.read_text(), "accepted": {"Pauses": {"summary": "Shorten pauses longer than 200 ms", "choices": []}}, "frozen": {}, "atMs": int(time.time() * 1000)})
        for app in both:
            app.syncs()
        alike("rewriting the old style", lambda app: "### Evidence: Pauses" in app.style() and app.style() == old.style())
        revision = old.read()["style"]["revision"]
        time.sleep(6)
        assert old.read()["style"]["revision"] == revision, "the two go on rewriting the style"

        studio.key("Esc")
        studio.leave()
        laptop.writes(MINE)
        soon("sending the change", lambda: old.style() == MINE)
        studio.again()
        soon("the change made while it was off", lambda: studio.style() == MINE)

        studio.account()
        studio.click("sign-out")
        studio.sees("Continue with email", key="settings-window")
        studio.writes(THEIRS)
        laptop.writes(NEWER_HERE)
        soon("sending the change", lambda: old.style() == NEWER_HERE)
        time.sleep(4)
        assert studio.style() == THEIRS and laptop.style() == NEWER_HERE == old.style()


NAME = "Svatba Jany"
CAPTION = "Ahoj Jano"


def wedding(app):
    """A project whose name, file and caption are nobody's business."""
    media = app.folder / f"Jana Nováková/{NAME}.mp4"
    media.parent.mkdir()
    shutil.copyfile(MEDIA / "talk.mp4", media)
    app.begin(media)
    if app.first_launch:
        app.sees("Which editor's keys")
        app.key("Esc")
    app.fill("project-name", NAME)
    app.edit(CAPTIONS)
    return media


def told(text, app):
    """What `text` tells of the person."""
    return [secret for secret in (NAME, CAPTION, "Nováková", str(app.folder), str(app.home), os.path.expanduser("~")) if secret in text]


@journey("Help improve Nuzky asks at the second start and sends nothing before; then only what was ticked goes, a failed job, the crash and the AI's words, without "
         "names, folders or captions, and it is shown, turned off and deleted in Settings", limit=240)
def improve():
    from e2e.telemetry import recorded
    with account_server() as server:
        url, received = recorded(server.endpoints["url"])
        app = Person(env=stand_in("agent", NUZKY_TELEMETRY_URL=url, NUZKY_TELEMETRY_ROUND_MS="1500", NUZKY_AGENT_CLAUDE=str(E2E / "fake_agent"), NUZKY_FAKE_AGENT_LOG=str(place() / "fake")))
        app.first_launch = True
        events = lambda kind: [e["data"] for r in received if r["path"] == "/api/telemetry" for e in r["body"]["events"] if e["kind"] == kind]
        settings = lambda: read(app.data / "telemetry/settings.json")
        with app:
            wedding(app)
            app.saved()
            assert not app.find("improve-share")
            app.kill()
            app.again()
            app.shows("improve-share")
            time.sleep(3)
            assert not received and app.find("improve-share")["off"] and not app.find("improve-problems")["on"] and not app.find("improve-conversations")["on"]
            app.click("improve-problems")
            app.click("improve-share")
            app.sees("Thank you!")
            assert settings()["problems"] and settings()["asked"] and not settings()["conversations"]
            soon("the report of the crash", lambda: events("report"))
            app.sees("Crash report sent")
            assert "closed unexpectedly" not in app.outline() and "\nThe Nuzky before this one closed unexpectedly.\nNo crash was noted: " in events("report")[0]["text"]
            soon("the start", lambda: events("start"))
            assert events("start")[0]["crashedBefore"] is True

            app.reopen()
            app.click("tab-transcript")
            app.click("transcribe")
            app.sees("Transcript failed")
            job = soon("the failed job", lambda: [j for j in events("job") if j["kind"] == "transcript" and j["status"] == "failed"])[0]
            assert job["error"] and "job transcript started" in job["actions"] and any(line.startswith("File 1 (video") for line in job["files"])
            app.key("Space")
            app.key("Space")
            soon("what was used", lambda: any("pause" in u["actions"] for u in events("usage")))

            words = f"Please cut the slow start of {NAME}.mp4"
            said = lambda: (app.click("ai-field"), app.type(words), app.key("Enter"), app.sees("slow start", key="ai"))
            app.key("Ctrl+J")
            said()
            app.until("the answer", lambda s: not app.find("ai-stop"), 60)
            time.sleep(4)
            assert not events("aiChat"), "the conversation went without being asked for"
            app.key("Ctrl+,")
            app.click("settings-tab-privacy")
            app.click("share-conversations")
            app.key("Esc")
            app.click("new-chat")
            said()
            chat = soon("the conversation", lambda: events("aiChat"), 60)[0]
            assert chat["prompt"] == "Please cut the slow start of …" and chat["answer"] and chat["agent"] == "Claude Code"

            sent = [r for r in received if r["path"] == "/api/telemetry"]
            leaks = [(told(r["raw"], app), r["raw"][:400]) for r in sent if told(r["raw"], app)]
            assert not leaks, leaks
            assert all(r["answer"] == {"stored": len(r["body"]["events"]), "skipped": 0} for r in sent), [r["answer"] for r in sent]

            app.key("Ctrl+,")
            app.click("settings-tab-privacy")
            app.click("show-sent")
            assert (app.folder / "opened.txt").read_text().splitlines()[-1] == str(app.data / "telemetry/sent")
            install = settings()["install"]
            app.click("delete-sent")
            app.click("delete-all")
            app.sees("Deleted everything this computer sent.", key="settings-window")
            [gone] = [r for r in received if r["path"] == "/api/telemetry/delete"]
            assert gone["body"] == {"install": install} and gone["answer"]["deleted"] == sum(len(r["body"]["events"]) for r in received if r["path"] == "/api/telemetry")
            assert settings()["install"] != install and not settings()["problems"] and not settings()["conversations"]
            count = len(received)
            app.key("Esc")
            said()
            app.until("the answer", lambda s: not app.find("ai-stop"), 60)
            time.sleep(4)
            assert len(received) == count, received[count:]


@journey("after a crash with no server in reach the person reports it themselves: the saved report and GitHub's form hold what they did, the failed job and the files' "
         "formats, and no name, caption or folder", limit=180)
def report():
    with Person() as app:
        media = wedding(app)
        opened = lambda: (app.folder / "opened.txt").read_text().splitlines()
        app.key("Esc")
        app.go(SECOND)
        app.key("S")
        app.until("the cut", lambda _: len(app.clips("main")) == 2)
        app.click("tab-transcript")
        app.click("transcribe")
        app.sees("Transcript failed: The speech model could not be downloaded.", "Try again")
        app.named("Open logs folder")
        assert opened() == [str(app.data / "logs")]
        app.click("feedback")
        app.named("Copy diagnostics")
        app.sees("Diagnostics copied.")
        app.click("feedback")
        app.named("Report a bug…")
        app.click("bug-report-text")
        app.key("Ctrl+V")
        copied = app.find("bug-report-text")["value"]
        assert re.match(r"Nuzky \S+ \(\w+\)\nSystem: .+\nGraphics: .+ \(metal\)\n", copied), copied[:300]
        assert re.search(r"^File 1 \(video, 2 clips\): mov · h264 .*1080×1920", copied, re.M) and re.search(r"^  \S+Z user splitClip", copied, re.M)
        assert "ERROR job: transcript failed" in copied and not told(copied, app), told(copied, app)
        app.click("report-cancel")
        app.saved()
        app.kill()

        app.again()
        app.named("Send crash report")
        app.sees("couldn't reach its server")
        app.named("Report a bug…")
        app.click("bug-report-text")
        app.type("It froze when I cut.")
        app.click("report-holds")
        app.sees("The Nuzky before this one closed unexpectedly.", key="bug-report")
        app.click("report-send")
        app.sees("Almost done", key="bug-report")
        [saved] = (app.data / "logs").glob("nuzky-report-*.txt")
        text = saved.read_text()
        assert text.startswith("What happened:\nIt froze when I cut.\n\nNuzky ") and "\nNo crash was noted: " in text and re.search(r"^  \S+Z user splitClip", text, re.M)
        assert not told(text, app), told(text, app)
        page = urllib.parse.urlsplit(opened()[-1])
        form = dict(urllib.parse.parse_qsl(page.query))
        assert page.netloc + page.path == "github.com/nuzkyapp/nuzky/issues/new" and form["template"] == "bug_report.yml" and "It froze when I cut." in form.values()
        assert "the newest errors from job" in form["diagnostics"] and ".mp4" not in page.query and not told(urllib.parse.unquote_plus(page.query), app)
        app.click("report-folder")
        assert opened()[-1] == f"reveal {saved}" and media.exists()


@journey("Settings › AI, opened from the panel, gives an agent outside Nuzky the program to start, writes only Nuzky into Claude Code's, Codex's and Gemini's own settings, and "
         "Agent access lets the agent in or not without starting it again, also after a restart", limit=180)
def outside_agents():
    from e2e.connect import CLAUDE, CODEX, MCP, SETTINGS
    with Person() as app:
        files = {".claude.json": CLAUDE, ".codex/config.toml": CODEX, ".gemini/config/mcp_config.json": MCP, ".gemini/antigravity-cli/settings.json": SETTINGS}
        for name, text in files.items():
            (app.home / name).parent.mkdir(parents=True, exist_ok=True)
            (app.home / name).write_text(text)
        app.begin(MEDIA / "talk.mp4")

        def opens():
            app.click("ai-agent")
            app.named("Connect an agent outside Nuzky…")
            app.shows("agent-codex")

        def copies(label):
            """What the button puts on the clipboard, pasted into the message to the AI."""
            app.click(f"copy-{label}")
            app.key("Esc")
            app.click("ai-field")
            app.key("Ctrl+V")
            text = app.find("ai-field")["value"]
            app.key("Ctrl+A")
            app.key("Backspace")
            opens()
            return text, json.loads(text[text.index("{"):text.rindex("}") + 1])

        app.key("Ctrl+J")
        opens()
        text, config = copies("other-agent")
        server = config["mcpServers"]["nuzky"]
        assert server["args"] == ["mcp", "--current", "--allow-write"] and os.path.samefile(server["command"], app.program) and "get_guide" in text
        assert copies("claude-desktop")[1] == copies("cursor")[1] == config
        assert copies("opencode")[1] == {"mcp": {"nuzky": {"type": "local", "command": [server["command"], *server["args"]]}}}
        assert all((app.home / name).read_text() == text for name, text in files.items()) and not list(app.home.rglob("*.nuzky-backup-*"))

        with Agent(app, "--current") as agent:
            state = lambda: agent.ask("tools/call", {"name": "get_state", "arguments": {}})
            shut = lambda: "AGENT_ACCESS_OFF" in json.dumps(state())
            assert shut()
            app.click("agent-access-switch")
            assert app.find("agent-access-switch")["on"] and not app.find("agent-access-launch")["on"]
            assert "talk.mp4" in json.dumps(state())
            run = agent.call("begin_run", label="Connected agent")["run_id"]
            app.until("the lock", lambda _: app.find("agent-access-switch")["off"])
            assert "AI is editing" in app.find("agent-access-switch")["off"]
            agent.call("end_run", run_id=run, action="discard")
            app.until("the end of the lock", lambda _: not app.find("agent-access-switch")["off"])
            app.key("Space")
            soon("shutting the agent out", shut, 5)

            app.key("Tab")
            app.key("Tab")
            for name in ("Claude Code", "Codex", "Gemini"):
                app.key("Enter")
                app.sees(f"{name} is connected. Restart {name}, then ask it to edit your video.")
            assert app.find("agent-access-switch")["on"] and app.find("agent-access-launch")["on"] and not shut()
        for name, text in files.items():
            now = (app.home / name).read_text()
            [kept] = (app.home / name).parent.glob(f"{(app.home / name).name}.nuzky-backup-*")
            assert "nuzky" in now and kept.read_text() == text, name
        entry = json.loads((app.home / ".claude.json").read_text())["mcpServers"]
        assert entry["nuzky"]["command"] == server["command"] and entry["nuzky"]["args"] == server["args"] and entry["other"]

        app.key("Esc")
        app.leave()
        app.again()
        with Agent(app, "--current") as agent:
            assert "talk.mp4" in json.dumps(agent.call("get_state"))


@journey("Settings › General adds the nuzky command, which works in the folder a terminal is in, takes it away again and leaves another program of that name alone")
def terminal():
    folder = place() / "commands"
    folder.mkdir()
    command = folder / "nuzky"
    with Person(env={"NUZKY_COMMAND_DIRS": str(folder)}) as app:
        app.begin(MEDIA / "talk.mp4")

        def opens():
            app.key("Esc")
            app.key("Ctrl+,")
            app.click("settings-tab-general")
            app.gone("Looking for it", key="terminal")

        opens()
        app.click("terminal-command")
        app.sees("Runs this Nuzky, from", "Remove", key="terminal")
        env = {"PATH": f"{folder}:/usr/bin:/bin", "HOME": str(app.home), "NUZKY_DATA_DIR": str(app.data), "TMPDIR": str(app.folder)}
        made = subprocess.run(["nuzky", "new", "made.nuzky", MEDIA / "wide.mp4"], cwd=place(), env=env, capture_output=True, text=True, timeout=60)
        assert made.returncode == 0 and "wide.mp4" in (place() / "made.nuzky").read_text(), made.stderr
        app.key("Enter")
        app.sees("Edit and export from a terminal or a script", "Add", key="terminal")
        assert not os.path.lexists(command)

        command.write_text("#!/bin/sh\necho mine\n")
        command.chmod(0o755)
        opens()
        app.sees("Another program has this name", key="terminal")
        assert not app.find("terminal-command") and command.read_text() == "#!/bin/sh\necho mine\n"


@journey("Storage clears the sound the open project no longer uses, what it uses plays and exports, and a video brought back by Undo sounds again; learning and a plugin's access "
         "are taken back for real, and Settings opens where it was left, also after a restart", limit=180)
def storage():
    with Person() as app:
        shutil.copytree(EXAMPLES / "export-xml", app.data / "plugins/export-xml")
        app.opens(MEDIA / "talk.mp4", MEDIA / "wide.mp4", count=2)
        plugin = lambda: next(p for p in app.req("ListPlugins") if p["id"] == "export-xml")
        kept = lambda: {f for f in (app.home / "Library/Caches/nuzky/pcm").rglob("*") if f.is_file()}
        both = kept()
        assert len(both) >= 2
        wide = next(a["id"] for a in app.project["assets"] if a["name"] == "wide.mp4")
        app.edit({"type": "removeAsset", "assetId": wide})
        app.click("settings")
        app.click("settings-tab-storage")
        app.click("clear-sound")
        app.sees("Cleared", "kept for the open project", key="storage-sound")
        assert kept() and kept() < both
        assert app.find("clear-sound")["off"] == "Nothing to clear"
        loud = lambda file, at: float(abs(samples(file)[round(at * 48000):][:48000]).max())
        assert loud(app.export("one.mp4"), 1) > 0.01

        app.click("settings-tab-ai")
        app.click("learn-switch")
        soon("the choice", lambda: read(app.data / "style/settings.json").get("learnFromEdits") is False, 5)
        app.req("AllowPluginAccess", id="export-xml", key=plugin()["accessKey"])
        app.click("settings-tab-plugins")
        app.click("revoke-export-xml")
        app.sees("Asks you before its next run", key="settings-window")
        assert not plugin()["allowed"]
        app.refuses("", "RunPlugin", id="export-xml", values={}, action="save", selection=[], playhead_us=0, file=str(place() / "timeline.xml"), expected_epoch=app.epoch)

        app.key("Esc")
        app.key("Ctrl+Z")
        app.until("the undo", lambda _: len(app.clips("main")) == 2)
        soon("the sound of the video that is back", lambda: len(kept()) >= len(both), 40)
        file = app.export("both.mp4")
        assert loud(file, probe(file)[0] - 2) > 0.01
        app.leave()
        app.again()
        app.key("Ctrl+,")
        app.sees("Plugins", key="settings-head")


@journey("in every size of the window Settings, Export and the launcher stand inside it, and what is typed among the projects goes to the AI in the editor", limit=180)
def every_size():
    from panel import Panel
    with Panel() as app:
        app.begin()
        app.key("Ctrl+J")

        def inside(what):
            app.shows(what)
            at = app.find(what)
            assert at["x"] >= 0 and at["y"] >= 0 and at["x"] + at["width"] <= width and at["y"] + at["height"] <= height, (what, width, height, at)

        for width, height in ((1440, 900), (1512, 945), (1024, 640)):
            app.ask("resize", width=width, height=height)
            app.click("settings")
            for pane in ("account", "general", "ai", "models", "sounds", "plugins", "keyboard", "storage", "privacy"):
                app.click(f"settings-tab-{pane}")
                inside("settings-window")
            app.key("Esc")
            app.click("export")
            inside("export-dialog")
            app.key("Esc")
            app.key("Ctrl+K")
            app.type("zoom")
            inside("palette")
            app.key("Esc")
            app.key("Esc")
        app.saved()
        app.close()
        app.until("the projects", lambda s: s["page"] == "home")
        app.type("T")
        app.shows("palette")
        app.type("ighten the opener")
        app.sees("Ask Claude")
        app.key("Ctrl+Enter")
        app.until("the editor", lambda s: s["page"] == "editor")
        app.sees("Tighten the opener", key="ai")
        assert not app.find("library-close"), "the library covers the preview"
        app.quiet()
        assert len(app.runs()) == 1
