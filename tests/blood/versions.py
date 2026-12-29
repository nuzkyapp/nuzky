"""Other versions of Nuzky, over the update server of tests/e2e/updates.py; and what the person keeps for the next videos: their style and
their templates. Signing takes the `tauri` program of `npm ci`, the captions burned into a video an FFmpeg with libass."""
import contextlib
import json
import pathlib
import time
import types

from PIL import Image

from app import clips
from panel import Panel
from rig import ASK_FIRST, EXPORT, MEDIA, SAMPLE, SPEECH, Agent, Person, frame, journey, place, probe

NEWER = "Nuzky 99.0.0 is available"
RELEASES = "https://github.com/nuzkyapp/nuzky/releases/"


@contextlib.contextmanager
def releases():
    """The releases on this computer: `updates` answers for them, `installed` stands for the installed copy, `opened` gets the pages."""
    from e2e import updates
    r = types.SimpleNamespace(env={}, work=place() / "releases")
    r.work.mkdir()
    updates.serve_releases(r)
    r.offer = lambda signature=r.signature, **more: r.updates.serve("99.0.0", signature=signature, keys=updates.RELEASE_KEYS, **more)
    r.sign = lambda name, version: updates.sign(r, r.work / "update-key" / name, version)
    r.pages = lambda: r.opened.read_text().splitlines() if r.opened.exists() else []
    r.package = r.installed / "installed"
    r.env.update(NUZKY_NO_UPDATE_CHECK="0", NUZKY_COMMAND_DIRS=str(r.work / "bin"))
    try:
        yield r
    finally:
        r.updates.http.shutdown()
        r.updates.http.server_close()


def until(there, what, seconds=10):
    """Waits for what no part of the window says."""
    end = time.monotonic() + seconds
    while not (got := there()):
        assert time.monotonic() < end, f"{what} did not come"
        time.sleep(0.05)
    return got


def to_projects(app):
    app.close()
    app.until("the projects", lambda s: s["page"] == "home")


def version_of(app):
    app.until("the start", lambda s: s["snapshot"])
    return app.sees("Nuzky", key="version-row").removeprefix("Nuzky ").split()[0]


def choose(app, item):
    """An item of the menu of updates, in the projects or the editor."""
    app.click("version" if app.state()["page"] == "home" else "update-button")
    app.named(item, "menu_item")


def quiet(app):
    while app.find(name="Dismiss"):
        app.named("Dismiss")


def check(app, *answer):
    quiet(app)
    choose(app, "Check for updates")
    return app.sees(*answer)


def kept(app):
    return json.loads(json.loads((app.data / "ui-settings.json").read_text())["nuzky.updates"])


def restart(app, **changed):
    """Quits and starts again, with what the updates kept `changed`, as when a day passed or another version kept it."""
    app.leave()
    file = app.data / "ui-settings.json"
    file.write_text(json.dumps({**json.loads(file.read_text()), "nuzky.updates": json.dumps({**kept(app), **changed})}))
    app.again()


def yesterday():
    return {"checkedAt": (time.time() - 25 * 3600) * 1000}


@journey("a newer version is found 10 s after the start and at most once a day, said once, and not looked for once that is turned off", limit=240)
def daily_check():
    with releases() as r, Person(env=r.env) as app:
        server = r.updates
        version = version_of(app)
        assert server.requests == 0
        app.sees(NEWER, f"You have {version}.", key="version-row", seconds=25)
        assert server.requests == 1 and not app.find(name="Dismiss")
        photo = place() / "photo.png"
        Image.new("RGB", (640, 360), "red").save(photo)
        app.begin(photo)
        app.sees(f"{NEWER}.")
        app.shows("update-button")
        quiet(app)
        to_projects(app)
        app.reopen()
        app.shows("update-button")
        assert not app.find(name="Dismiss"), "it is said twice"

        server.serve(version)
        check(app, f"Nuzky {version} is the latest version.")
        assert not app.find("update-button")
        to_projects(app)
        for unread in (dict(status=404), dict(pad=70_000), dict(pad=20_000_000, packed=True)):
            server.serve("99.0.0", **unread)
            check(app, "Couldn't check for updates.")
            assert app.text("version-row").startswith(f"Nuzky {version}"), unread

        server.serve("99.0.0")
        asked = server.requests
        restart(app)
        time.sleep(13)
        assert server.requests == asked, "it asks twice a day"
        app.click("version")
        app.key("End")
        app.key("Enter")
        app.shows("auto-update-switch")
        app.key("Space")
        app.key("Esc")
        assert not kept(app)["auto"]
        restart(app, **yesterday())
        time.sleep(13)
        assert server.requests == asked, "it asks although it is turned off"
        choose(app, "Update settings…")
        app.key("Space")
        app.key("Esc")
        app.sees(NEWER, key="version-row")
        assert server.requests == asked + 1 and not app.find(name="Dismiss")


def rename(app, name, enter=True):
    app.click("project-name")
    app.type(name)
    if enter:
        app.key("Enter")
        app.until("the name", lambda s: s["snapshot"]["project"]["name"] == name)


@journey("an update from elsewhere, with a wrong signature or half of it is never installed, each failure says what helps, and Stop ends the download", limit=200)
def update_refused():
    with releases() as r, Person(env=r.env) as app:
        server = r.updates
        app.begin(SAMPLE)
        app.shows("update-button", 25)
        r.offer()
        r.installed.rmdir()
        check(app, f"{NEWER}.")
        app.named("Download from GitHub…", "button")
        until(lambda: r.pages() == [RELEASES + "latest"], "the release's page")
        assert server.package_requests == 0
        r.installed.mkdir()

        r.offer(url=f"http://localhost:{server.http.server_port}/package")
        check(app, f"{NEWER}.")
        app.named("Update", "button")
        app.sees("The update isn't on Nuzky's GitHub releases, so it wasn't downloaded.")
        assert server.package_requests == 0
        r.offer(r.other_signature)
        check(app, f"{NEWER}.")
        choose(app, "Update to Nuzky 99.0.0")
        app.sees("The update's signature doesn't match, so Nuzky didn't install it. Your copy is unchanged.")
        assert not app.find(name="Download from GitHub…") and not r.package.exists() and server.sent == len(server.package)
        app.named("Report a bug…", "button")
        app.shows("bug-report")
        app.key("Esc")
        rename(app, "After the update failed")

        r.offer()
        check(app, f"{NEWER}.")
        server.package_status = 404
        choose(app, "Update to Nuzky 99.0.0")
        app.sees("Couldn't download the update. Try again later.")
        r.offer(url="http://127.0.0.1:9/package")
        app.named("Try again", "button")
        app.sees("Couldn't download the update. Check your internet connection and try again.")
        r.offer()
        server.package_status, server.pace = 200, 0.15
        app.named("Try again", "button")
        app.shows("update-stop", 10)
        app.sees("Downloading update", "%", key="update-progress")
        app.click("update-stop")
        app.gone("Downloading update")
        assert 0 < server.sent < len(server.package) and app.find("update-button") and not app.find(name="Dismiss")
        to_projects(app)
        app.click("version-next")
        app.sees("Downloading", "%", key="version-row")
        app.click("version")
        assert app.find(name="Check for updates", role="menu_item")["off"] == "The update is downloading."
        app.named("Stop downloading", "menu_item")
        app.sees(NEWER, key="version-row")
        assert not r.package.exists() and server.sent < len(server.package)


def note(app):
    """What the Nuzky that restarts leaves for the next one."""
    with contextlib.suppress(FileNotFoundError, json.JSONDecodeError):
        return json.loads((app.data / "update-note.json").read_text())


def name_in_file(app, name):
    until(lambda: json.loads(app.path.read_text())["name"] == name, f"{name} in the project's file")


def long_export(app, name):
    return app.req("StartExports", files=[{"path": str(place() / name), "options": {**EXPORT, "resolution": 2160, "fps": 60, "quality": "high"}}], expected_epoch=app.epoch, **ASK_FIRST)


@journey("an update waits for the AI and an export, restarts by itself only when nobody touched Nuzky, never cuts into a dialog or an edit, and goes on where the person was",
         limit=300)
def update_restart():
    with releases() as r, Panel(env=r.env) as app:
        server = r.updates
        ready = lambda: app.find("update-button", name="Restart to update to Nuzky 99.0.0")
        r.offer()
        app.begin(SAMPLE)
        app.sees(f"{NEWER}.", seconds=25)
        with Agent(app) as agent:
            with agent.run("Tighten the intro"):
                app.until("the agent's run", lambda s: s["snapshot"]["openRunLabel"])
                choose(app, "Update to Nuzky 99.0.0")
                app.sees("Restart when an AI edit finishes", key="update-waiting")
                time.sleep(1)
                assert "is ready." not in app.outline() and server.sent == len(server.package)
        app.shows("update-button")
        time.sleep(4)
        assert ready() and not r.package.exists(), "it restarts by itself although the person worked"
        id = long_export(app, "long.mp4")
        app.sees("Restart when the export finishes", key="update-waiting")
        app.click("update-waiting")
        app.req("CancelJob", id=id)
        app.job(id, ends="cancelled")
        app.shows("update-button")
        assert ready() and not r.package.exists()

        (r.installed / "refuse").touch()
        rename(app, "Before the installer", enter=False)
        app.click("update-button")
        app.sees("Couldn't install the update. Try again.")
        name_in_file(app, "Before the installer")
        rename(app, "After the installer")
        name_in_file(app, "After the installer")
        assert note(app) is None
        (r.installed / "refuse").unlink()
        r.installed.rmdir()
        app.named("Try again", "button")
        app.sees("Nuzky can't update this copy by itself.")
        assert server.package_requests == 1, "it downloads again what it has"
        r.installed.mkdir()

        def download(pace):
            check(app, f"{NEWER}.")
            server.pace = pace
            choose(app, "Update to Nuzky 99.0.0")
            app.shows("update-progress", 5)

        (r.installed / "hold").touch()
        (r.installed / "refuse").touch()
        download(0.03)
        app.sees("Installing update…", key="update-progress")
        (r.installed / "hold").unlink()
        app.sees("Couldn't install the update. Try again.")
        (r.installed / "refuse").unlink()
        r.installed.rmdir()
        app.named("Try again", "button")
        app.sees("Nuzky can't update this copy by itself.")
        r.installed.mkdir()

        download(0.1)
        app.click("feedback")
        app.named("Report a bug…", "menu_item")
        app.type("the sound is late")
        assert app.find("update-stop"), "the download was over before the person typed"
        until(ready, "the end of the download", 30)
        app.type(" again")
        time.sleep(5)
        assert app.find("bug-report-text")["value"] == "the sound is late again" and not r.package.exists() and note(app) is None
        app.key("Esc")
        app.sees("Nuzky 99.0.0 is ready.", "Restart now")

        (r.installed / "hold").touch()
        app.click(f"clip-{app.clips('main')[0]['id']}")
        before = app.state()["snapshot"]
        assert app.state()["selection"]
        app.click("update-button")
        app.sees("Installing update…", key="update-progress")
        for key in ("Delete", "S", "Backspace", "Q"):
            app.key(key)
        time.sleep(1)
        after = app.state()["snapshot"]
        assert after["project"]["tracks"] == before["project"]["tracks"] and after["revision"] == before["revision"], "a key changed the project while it installed"
        app.close()
        app.sees("Installing the update. Nuzky restarts in a moment.")
        assert app.state()["page"] == "editor"
        id = long_export(app, "meanwhile.mp4")
        (r.installed / "hold").unlink()
        app.sees("Nuzky 99.0.0 is installed and starts at the next restart.")
        app.sees("Restart when the export finishes", key="update-waiting")
        assert r.package.read_bytes() == server.package and note(app) is None
        app.req("CancelJob", id=id)
        app.job(id, ends="cancelled")
        app.shows("update-button")

        app.click("ai-field")
        app.type("Cut the long pauses")
        rename(app, "Survives the update", enter=False)
        asked = server.package_requests
        app.click("update-button")
        left = until(lambda: note(app), "the restart")
        assert (left["view"], left["draft"]) == ("editor", "Cut the long pauses") and server.package_requests == asked, left
        assert json.loads(app.path.read_text())["name"] == "Survives the update"
        app.kill()
        # The version that starts next is this one again, so what it finds says it came from an older one.
        (app.data / "update-note.json").write_text(json.dumps({**left, "from": "0.0.9"}))
        settings = app.data / "ui-settings.json"
        settings.write_text(json.dumps({**json.loads(settings.read_text()), "nuzky.updates": json.dumps({**kept(app), "by": "0.0.9"})}))
        app.again()
        app.sees("Updated to Nuzky", "What's new")
        state = app.until("the editor", lambda s: s["page"] == "editor")
        assert state["snapshot"]["project"]["name"] == "Survives the update" and app.find("ai-field")["value"] == "Cut the long pauses"
        assert note(app) is None and not app.find("update-button") and "closed unexpectedly" not in app.outline()
        app.leave()
        app.again()
        assert app.state()["page"] == "home" and "Updated to" not in app.outline()


@journey("an update does not wait while Nuzky looks at the videos for an agent, and quitting stops that at once")
def update_over_videos():
    with releases() as r, Person(env=r.env) as app:
        r.offer()
        app.begin(MEDIA / "filmstrip-long.mp4")
        app.sees(f"{NEWER}.", seconds=25)
        r.updates.pace = 0.02
        app.named("Update", "button")
        app.shows("update-progress", 5)
        app.key("Esc")
        app.sees("Nuzky 99.0.0 is ready.")
        with Agent(app) as agent:
            agent.call("get_state")
            looks = lambda j: j["label"] == "Looking at your videos"
            id = app.event("Job", lambda j: looks(j) and j["status"] == "running")["id"]
            app.click("update-button")
            until(lambda: note(app) and r.package.exists(), "the restart")
            assert ["running"] == [j["status"] for j in app.state()["jobs"] if j["id"] == id], "it was done looking before the restart"
            assert r.package.read_bytes() == r.updates.package
            app.leave()
        assert "Quitting before every cancelled job stopped" not in (app.data / "logs/nuzky.log").read_text()


@journey("Go back offers the last three versions, takes only a package signed for the chosen one, saves the project first, and the version left is not offered at once",
         limit=300)
def go_back():
    with releases() as r, Person(env=r.env) as app:
        server = r.updates
        version = version_of(app)
        number = lambda v: [int(n) for n in v.split("-")[0].split(".")]
        three = [v for v in sorted((p.stem for p in (pathlib.Path(__file__).parents[2] / "src/whats-new").glob("*.md")), key=number, reverse=True) if number(v) < number(version)][:3]
        target = three[1]
        server.serve(version)
        app.begin(SAMPLE)
        to_projects(app)
        until(lambda: server.requests, "the check after the start", 25)

        def ask():
            quiet(app)
            choose(app, "Go back to an earlier version…")
            return app.sees(f"You have Nuzky {version}.", key="go-back")

        def go(answer, seconds=30):
            ask()
            app.key("↓")
            app.click("back-go")
            app.sees(answer, seconds=seconds)

        said = ask()
        assert [app.find(f"back-{v}")["on"] for v in three] == [True, False, False] and "Nothing in it is lost" in said and "waits a day" in said and "nuzky command" not in said, said
        app.key("↓")
        assert app.find(f"back-{target}")["on"] and app.find("back-go")["name"] == f"Go back to Nuzky {target}"
        app.key("Esc")
        app.gone("Go back to Nuzky")
        assert not server.earlier_requests and not server.package_requests
        (r.work / "bin").mkdir()

        def terminal_command(button):
            choose(app, "Update settings…")
            app.sees(button, key="terminal-row")
            app.click("terminal-command")
            app.gone(button, key="terminal-row")
            app.key("Esc")

        terminal_command("Add")
        assert f"command in Settings › General first, as it would only open Nuzky {three[0]}'s window." in ask()
        app.key("Esc")
        terminal_command("Remove")

        unchanged = lambda: not r.package.exists() and app.text("version-row").startswith(f"Nuzky {version}")
        for signature in (r.sign("other", target), r.signature):
            server.serve_earlier(target, signature)
            go(f"Nuzky {target}'s signature doesn't match, so Nuzky didn't install it. Your copy is unchanged.")
            assert unchanged()
        signature, asked = r.sign("package", target), server.package_requests
        server.serve_earlier(target, signature, named="99.0.0")
        go(f"Couldn't download Nuzky {target}. Try again later.")
        assert server.package_requests == asked and unchanged()
        app.named("Download from GitHub…", "button")
        r.installed.rmdir()
        assert "This copy can't replace itself" in ask()
        app.click("back-go")
        app.gone("Go back to an earlier version", key="go-back")
        until(lambda: r.pages() == [f"{RELEASES}tag/v{target}", f"{RELEASES}tag/v{three[0]}"], "the pages of both versions")
        r.installed.mkdir()

        server.serve_earlier(target, signature)
        server.pace = 0.05
        go("Downloading")
        app.key("Tab")
        app.sees(f"Nuzky {target} is ready.", "Restart now")
        app.click("version")
        assert app.find("menu-0")["name"] == "Restart to go back"
        app.named(f"Stay on Nuzky {version}", "menu_item")
        app.gone(f"{target} is ready")
        assert unchanged() and kept(app)["by"] == version

        app.reopen()
        rename(app, "Survives going back")
        to_projects(app)
        go("Downloading")
        until(lambda: r.package.exists() and note(app), "going back by itself", 30)
        assert r.package.read_bytes() == server.package and json.loads(app.path.read_text())["name"] == "Survives going back" and note(app)["wentBack"]
        left = kept(app)
        assert (left["by"], left["latest"], left["auto"]) == (target, None, True) and abs(left["checkedAt"] / 1000 - time.time()) < 60, left
        # The version that starts next is this one again, so what was left for the earlier one is given to it.
        app.kill()
        settings = app.data / "ui-settings.json"
        settings.write_text(json.dumps({**json.loads(settings.read_text()), "nuzky.updates": json.dumps({**left, "by": version})}))
        server.serve("99.0.0")
        asked = server.requests
        app.again()
        app.sees("Went back to Nuzky")
        assert "closed unexpectedly" not in app.outline()
        time.sleep(13)
        assert server.requests == asked and app.text("version-row").startswith(f"Nuzky {version}"), "the version it left is offered again at once"
        check(app, f"{NEWER}.")


def picks(app, *paths):
    """The files the next dialog of the system answers."""
    pathlib.Path(app.extra["NUZKY_TEST_PICK"]).write_text("".join(f"{p}\n" for p in paths))


def edit_md(app):
    file = app.data / "EDIT.md"
    return file.read_text() if file.exists() else None


def follows(app, fits, seconds=10):
    """Waits until the style's file is as it should be, and an agent of the person's own reads exactly that."""
    until(lambda: fits(edit_md(app)), f"the style, now {edit_md(app)},", seconds)
    with Agent(app) as agent:
        read = agent.ask("resources/read", {"uri": "nuzky://style"})
    text = edit_md(app)
    assert (read["contents"][0]["text"] if "contents" in read else None) == text, read
    return text


@journey("Learn my style finds rules in a recording and its cut, Accept all writes them, and every change on the page is what an agent reads next", limit=700, needs=SPEECH)
def style_page():
    from e2e.style import OTHER, pair
    recording, cut_of_it = pair(place() / "pair")
    with Panel(models=SPEECH, env={"NUZKY_TEST_PICK": str(place() / "pick")}) as app:
        Person.begin(app, SAMPLE)
        to_projects(app)
        app.click("row-style")
        app.sees("Nuzky learns how you edit")
        app.click("learn-style")
        app.click("add-pair")
        for at, finished in enumerate((cut_of_it, OTHER)):
            for side, path in (("recording", recording), ("cut", finished)):
                picks(app, path)
                app.click(f"pair-{at}/{side}")
        app.sees("reel.mp4", "reel-1.mp4", key="pairs")
        app.click("learn-main")
        app.sees("Keeps running if you close this.")
        app.sees("Matched ", key="pair-0", seconds=500)
        app.sees("Review", key="learn", seconds=300)
        app.sees("Skipped", key="pair-1")
        assert follows(app, lambda text: True) is None, "learning alone changes the style"
        app.click("learn-main")
        app.sees("in 1 of 1 video", key="suggestions")
        titles = [s["title"] for s in app.req("StyleView")["suggestions"]]
        assert len(titles) >= 5 and "Pauses" in titles, titles
        app.click("suggestion-Pauses/moments")
        app.sees("talk.mp4", key="suggestion-Pauses")
        app.click("accept-all")
        style = follows(app, lambda text: text)
        assert all(f"## {t}" in style for t in titles), style

        rule = "Never cut the sentence where I name the product."
        app.click("own-draft")
        app.type(rule)
        app.key("Enter")
        follows(app, lambda text: f"- {rule}" in text)
        app.key("Ctrl+J")
        app.sees("Your style", key="ai-box")
        kept_by_ai = "Never cut my sign-off at the end."
        app.send(f"keep: {kept_by_ai}")
        app.sees("The AI changed your style: Added your rule", seconds=60)
        app.sees(kept_by_ai, key="your-rules")
        follows(app, lambda text: f"- {kept_by_ai}" in text)
        assert "The user writes from the Your style page" in (app.folder / "fake/runs.jsonl").read_text()
        app.named("Undo", "button")
        follows(app, lambda text: kept_by_ai not in text)
        app.gone(kept_by_ai, key="your-rules")
        app.quiet()
        app.click("close-ai")

        app.click("rule-Pauses/more")
        app.named("Remove", "menu_item")
        assert "shorten_pauses_us" not in follows(app, lambda text: "## Pauses" not in text)
        app.click("not-learned-fold")
        app.click("left-Pauses/learn-again")
        app.click("suggestion-Pauses/reject")
        app.sees("Learning leaves Pauses out")
        assert rule in follows(app, lambda text: "## Pauses" not in text)

        app.click("style-text")
        app.key("Ctrl+Home")
        app.type("Typed by hand.")
        with Agent(app) as agent:
            agent.call("change_style", action={"type": "setOwn", "text": "Keep my intro."})
        app.key("Ctrl+S")
        app.sees("Your style changed")
        assert "- Keep my intro." in edit_md(app) and "Typed by hand." in app.find("edit-md")["value"]
        app.click("cancel-text")
        app.sees("Keep my intro.", key="your-rules")
        app.click("style-text")
        app.type("Typed by hand. ")
        app.key("Ctrl+S")
        style = follows(app, lambda text: text.startswith("Typed by hand. ") and "- Keep my intro." in text)

        quiet(app)
        app.click("style-versions")
        app.named("Back to default…", "menu_item")
        app.click("to-default")
        assert follows(app, lambda text: text is None) is None
        app.sees("Your style is the default now")
        app.named("Undo", "button")
        follows(app, lambda text: text == style)


@journey("a style of an older Nuzky is rewritten once by the person's AI, the page shows what changed, and putting it back holds over a restart")
def old_style():
    from e2e.style import OLD
    old, person = OLD.read_text(), Panel()
    learned = ["Sentences said once", "Restarted sentences", "Dropped passages", "Pauses", "Cuts", "Captions", "Zoom", "Spelling"]
    (person.data / "style").mkdir()
    (person.data / "style/versions.jsonl").write_text(json.dumps({"index": 1, "at_ms": 1_760_000_000_000, "label": "AI: Added your rule", "text": old,
                                                                  "accepted": {t: {"summary": f"{t} as learned", "choices": []} for t in learned}, "frozen": {}}) + "\n")
    (person.data / "EDIT.md").write_text(old)
    with person as app:
        app.sees("Nuzky rewrote your style", seconds=40)
        now = edit_md(app)
        assert "**Covers, only for Northwind:**" in now and now.index("## Your rules") < now.index("## Pauses") < now.index("## Settings") < now.index("## Evidence"), now
        app.click("row-style")
        app.click("style-rewritten/compare")
        app.sees("Nuzky measured how these recordings", key="style-compare")
        app.click("compare-back")
        app.sees("Your style is as it was before")
        assert edit_md(app) == old and not app.find("style-rewritten")
        app.leave()
        app.again()
        time.sleep(3)
        asked = (app.folder / "fake/questions.jsonl").read_text().splitlines()
        assert edit_md(app) == old and len(asked) == 1, asked


@journey("Quick cuts opens with empty shots, dropped and chosen videos fill them in the template's time, the export waits for the last one, and the video becomes a template that goes to a file and back",
         limit=240)
def template_page():
    import zipfile
    from e2e.templates import video
    long, short, flash = (video(place() / f"{name}.mp4", colour, seconds) for name, colour, seconds in (("long", "red", 6), ("short", "green", 0.7), ("flash", "blue", 0.2)))
    with Person(env={"NUZKY_TEST_PICK": str(place() / "pick")}) as app:
        app.until("the start", lambda s: s["snapshot"])
        (app.home / "Movies").mkdir()
        app.click("row-templates")
        app.sees("Quick cuts", "Before and after", key="nuzkys")
        assert all(t["builtIn"] and not t["missing"] for t in app.req("ListTemplates"))
        app.click("template-nuzky-quick-cuts")
        app.at_work(app.until("the video", lambda s: s["page"] == "editor" and len(clips(s)) >= 10))
        app.sees("10 empty shots")
        shots = app.clips("main")
        rhythm = [(c["startUs"], c["durationUs"]) for c in shots]
        app.drop(long, short, flash)
        app.until("the videos", lambda s: {"long.mp4", "short.mp4", "flash.mp4"} <= {a["name"] for a in s["snapshot"]["project"]["assets"]})
        media = {a["name"]: a["id"] for a in app.state()["snapshot"]["project"]["assets"]}

        def drag(name, onto):
            app.ask("hover", key=f"media-{media[name]}")
            tile, there = app.find(f"media-{media[name]}"), app.find(onto)
            app.ask("drag", key=f"media-{media[name]}", dx=there["x"] + there["width"] / 2 - tile["x"] - tile["width"] / 2, dy=there["y"] + there["height"] / 2 - tile["y"] - tile["height"] / 2)

        drag("long.mp4", f"shot-{shots[0]['id']}")
        app.sees("9 empty shots")
        first = app.clips("main")[0]["content"]
        assert (first["sourceInUs"], first["speed"]) == (0, 1), first
        drag("short.mp4", f"clip-{shots[1]['id']}")
        app.sees("8 empty shots")
        assert abs(app.clips("main")[1]["content"]["speed"] - 0.7) < 0.02, app.clips("main")[1]
        drag("flash.mp4", f"clip-{shots[2]['id']}")
        app.sees("Pick a longer shot", "0.2 s", "8 empty shots")
        quiet(app)
        app.key("Ctrl+E")
        app.sees("8 shots are still empty.")
        app.click("show-empty")
        picks(app, *[long] * 8)
        app.click("choose-videos")
        app.gone("empty shot")
        assert [(c["startUs"], c["durationUs"]) for c in app.clips("main")] == rhythm
        app.key("Ctrl+E")
        app.fill("export-file-name", "made", enter=False)
        app.click("export-start")
        app.sees("Export finished", seconds=100)
        made = app.home / "Movies/made.mp4"
        assert abs(probe(made)[0] - 12) < 0.1
        for at in (0.1, 5, 11.5):
            picture = frame(made, at)
            corners = [picture.getpixel((x, y)) for x in (4, picture.width - 5) for y in (4, picture.height - 5)]
            assert picture.height > picture.width and all(max(c) > 60 for c in corners), f"black bars at {at} s: {corners}"

        title = next(c for c in app.clips("text"))
        app.edit({"type": "updateClip", "clipId": title["id"], "style": {**title["content"]["style"], "fontFamily": "No Such Font"}})
        rename(app, "Trip")
        to_projects(app)
        app.click("row-templates")
        app.click("save-template")
        app.sees("10 of 10", key="save-as-template")
        app.key("Enter")
        app.sees("Saved “Trip” as a template")
        mine = lambda: [t for t in app.req("ListTemplates") if not t["builtIn"]]
        [trip] = mine()
        card = f"template-{trip['id']}"
        assert "10 shots" in app.find(card)["name"] and "No Such Font" in app.find(card)["name"], app.find(card)
        file = place() / "Trip.nuzkytemplate"
        picks(app, file)
        app.ask("right_click", key=card)
        app.named("Save to a file…", "menu_item")
        app.sees("Saved “Trip” to a file")
        with zipfile.ZipFile(file) as held:
            names, inside = held.namelist(), held.read("template.json").decode()
        assert len(names) == 3 and "long.mp4" not in inside and str(place()) not in inside, names
        app.click("open-template")
        app.sees("Added the template “Trip 2”.", "No Such Font is not on this computer")
        assert len(mine()) == 2
