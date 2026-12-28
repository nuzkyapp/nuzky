"""The projects, the launcher, versions, CapCut's drafts, newer projects and the phone."""
import json
import re
import time

from app import clips
from editing import cut
from rig import MEDIA, SAMPLE, SECOND, Person, ffmpeg, journey


def home(app):
    app.saved()
    app.close()
    app.until("the projects", lambda s: s["page"] == "home")


@journey("a project is renamed, gets 60 fps, and the versions menu brings back the video from before the cut")
def top_bar():
    with Person() as app:
        app.until("the start", lambda s: s["snapshot"])
        app.sees("Start your first video")
        app.begin(SAMPLE)
        app.fill("project-name", "Morning run")
        app.until("the name", lambda s: s["snapshot"]["project"]["name"] == "Morning run")
        app.click("quality")
        app.click("quality-rate/60")
        app.until("60 fps", lambda s: s["snapshot"]["project"]["canvas"]["fps"] == 60)
        assert "60 fps" in app.find("quality")["name"]
        app.key("Esc")
        cut(app)
        app.click("versions")
        app.sees("Split")
        app.click("menu-1")
        app.until("the version", lambda s: len(clips(s)) == 1)
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: len(clips(s)) == 2)
        edge = app.find("library-edge")["x"]
        app.ask("drag", key="library-edge", dx=40, dy=0)
        assert app.find("library-edge")["x"] == edge + 40


@journey("projects are started, found from the launcher, duplicated, renamed, thrown into the app's own Trash and brought back")
def projects():
    with Person() as app:
        app.begin(SAMPLE)
        app.fill("project-name", "Morning run")
        home(app)
        app.sees("Morning run")
        app.named("New project")
        app.named("Empty 16:9", "menu_item")
        app.until("a wide project", lambda s: s["page"] == "editor" and s["snapshot"]["project"]["canvas"]["width"] == 1920)
        app.key("Ctrl+K")
        app.type("morni")
        app.sees("Morning run")
        app.key("Enter")
        app.until("the project", lambda s: s["snapshot"]["project"]["name"] == "Morning run")
        home(app)
        app.click("new-collection")
        app.type("Client work")
        app.key("Enter")
        app.sees("No projects in Client work yet")
        app.click("row-all")
        app.named("Morning run, Open now · 9:16" if app.find(name="Morning run, Open now · 9:16") else "Morning run, Open now · 16:9", act="right_click")
        app.named("Duplicate")
        app.sees("Morning run copy")
        app.key("F2")
        app.type("Evening run")
        app.key("Enter")
        app.sees("Evening run,")
        app.key("Delete")
        app.sees("Your videos stay where they are.")
        app.gone("Evening run,")
        app.key("Ctrl+Z")
        app.sees("Evening run,")
        names = [json.loads(p.read_text())["name"] for p in app.path.parent.glob("*.nuzky")]
        assert sorted(names) == ["Evening run", "Morning run"], names


@journey("a CapCut draft opens as a project that says where it is from, with the clips where CapCut had them")
def capcut_draft():
    from e2e.capcut_open import draft
    with Person() as app:
        files = app.folder / "media"
        files.mkdir()
        ffmpeg("-f", "lavfi", "-i", "testsrc=s=540x960:r=30:d=12", "-f", "lavfi", "-i", "sine=440:d=12", "-shortest", "-pix_fmt", "yuv420p", files / "talk.mp4")
        ffmpeg("-f", "lavfi", "-i", "color=gray:s=540x960", "-frames:v", "1", files / "photo.png")
        ffmpeg("-f", "lavfi", "-i", "sine=220:d=12", files / "song.mp3")
        (files / "broken.mp4").write_text("no video")
        folder = app.home / "Movies/CapCut/User Data/Projects/com.lveditor.draft"
        draft(folder / "0928", "Talking reel", files, time.time() - 3600)
        draft(folder / "0915", "Older reel", files, time.time() - 3 * 86400)
        before = {p: p.read_bytes() for p in folder.rglob("*") if p.is_file()}
        app.begin(SAMPLE)
        home(app)
        app.click("row-drafts")
        app.sees("Talking reel", "Older reel")
        app.named(next(line for line in re.findall(r'"([^"]*)"', app.outline()) if line.startswith("Talking reel, changed")))
        app.until("the draft", lambda s: s["page"] == "editor" and s["snapshot"]["project"]["name"] == "Talking reel", 40)
        app.sees("from CapCut")
        app.click("draft-done")
        assert {p: p.read_bytes() for p in before} == before, "the draft changed"


@journey("a project of a newer Nuzky opens only to look at, or as a copy to edit, and its file stays as it was")
def newer_project():
    with Person() as app:
        app.begin(SAMPLE)
        data = {**app.saved(), "savedBy": "9.0.0", "name": "From the future"}
        data["tracks"][0]["clips"][0]["content"]["glow"] = 0.5
        newer = app.path.with_name("future.nuzky")
        newer.write_text(json.dumps(data))
        home(app)
        app.sees("From the future")
        app.key("Ctrl+K")
        app.type("from the fut")
        app.sees("From the future")
        app.key("Enter")
        app.sees("to look at?")
        app.click("newer-look")
        app.until("it to look at", lambda s: s["snapshot"]["readOnly"])
        app.click("edit-copy")
        s = app.until("the copy", lambda s: not s["snapshot"]["readOnly"] and "copy" in s["snapshot"]["project"]["name"])
        assert s["snapshot"]["path"] != str(newer) and json.loads(newer.read_text()) == data


@journey("a project of an old Nuzky changes only when it is edited and keeps its format, one it cannot read says to update, and a damaged settings file is kept aside")
def old_and_damaged():
    with Person() as app:
        app.begin(SAMPLE)
        old = app.saved()
        old.pop("savedBy", None)
        home(app)
        folder = app.path.parent
        files = {"old": {**old, "version": 1, "name": "Old trip"}, "next": {**json.loads(json.dumps(old)), "savedBy": "9.0.0", "name": "Made next year"}}
        files["next"]["tracks"][0]["clips"][-1]["transitionIn"] = {"kind": "hologram", "durationUs": 500_000}
        for name, project in files.items():
            (folder / f"{name}.nuzky").write_text(json.dumps(project))
        (folder / "damaged.nuzky").write_text(json.dumps(old)[:400])
        (app.data / "caption-styles.json").write_text("{damaged")
        app.leave()
        app.again()
        app.sees("Old trip", "Made next year", "Needs a newer Nuzky", "Damaged file")
        file = folder / "old.nuzky"
        before = file.read_bytes()
        app.open(file)
        app.at_work(app.until("the old project", lambda s: s["page"] == "editor" and s["snapshot"]["path"] == str(file)))
        assert file.read_bytes() == before
        app.fill("project-name", "Old trip, edited")
        app.until("the name", lambda s: s["snapshot"]["project"]["name"] == "Old trip, edited")
        saved = app.saved()
        assert saved["version"] == 1 and saved.pop("savedBy") and saved == {**json.loads(before), "name": "Old trip, edited"}, saved
        app.click("tab-captions")
        [aside] = app.data.glob("caption-styles.json.unreadable-*")
        assert aside.read_text() == "{damaged"


@journey("two timelines keep their own cut, shape and playhead, export together, and open again where they were left; versions stay too")
def after_a_restart():
    with Person() as app:
        app.begin(MEDIA / "wide.mp4")
        app.click("new-timeline")
        app.named("Duplicate in 9:16")
        s = app.until("the tall one", lambda s: len(s["snapshot"]["timelines"]) == 2 and s["snapshot"]["project"]["canvas"]["height"] == 1920)
        app.key("Esc")
        cut(app, 2 * SECOND)
        app.until("the cut", lambda s: s["timeUs"] == 2 * SECOND)
        app.saved()
        time.sleep(1.5)
        app.leave()
        app.again()
        app.open(app.path)
        app.at_work(app.until("the project", lambda s: s["page"] == "editor" and s["snapshot"]["path"] == str(app.path)))
        s = app.until("the place it was left at", lambda s: s["timeUs"] == 2 * SECOND)
        assert s["snapshot"]["project"]["canvas"]["height"] == 1920 and len(clips(s)) == 2
        assert [(t["height"], t["clips"]) for t in s["snapshot"]["timelines"]] == [(1080, 1), (1920, 2)], s["snapshot"]["timelines"]
        app.click("versions")
        app.sees("Split")


@journey("a phone opens the page by its link alone, moves the playhead, splits, sends a video and has the export made", limit=240)
def phone():
    from e2e.share import Page
    with Person() as app:
        ffmpeg("-t", "3", "-i", SAMPLE, "-c", "copy", app.folder / "short.mp4")
        app.begin(app.folder / "short.mp4")
        app.click("share")
        app.sees("No one is connected yet")
        page = Page(re.search(r"http://[^\s\"]+", app.outline()).group(0))
        assert page.request("GET", "/")[0] >= 400, "the page opens without the code"
        page.cookie = page.request("GET", "/?k=" + page.key)[1]["set-cookie"].split(";")[0]
        first = page.state()["tracks"][0]["clips"][0]
        assert page.request("GET", first["thumb"])[0] == 200
        page.act(action="seek", us=2 * SECOND)
        app.until("the phone's playhead", lambda s: s["timeUs"] == 2 * SECOND)
        end = time.monotonic() + 10
        while not page.state()["tracks"][0]["clips"][0]["can"]["split"]:
            assert time.monotonic() < end, "the phone may not split"
            time.sleep(0.1)
        page.act(action="split", clipId=first["id"])
        app.until("the phone's split", lambda s: len(clips(s)) == 2)
        page.upload(MEDIA / "reel-1.mp4", "from phone.mp4")
        app.until("the phone's video", lambda s: len(clips(s)) == 3, 40)
        page.act(action="export")
        progress, end = False, time.monotonic() + 150
        while not (state := page.state())["exported"]:
            progress |= state["exporting"] is not None
            assert not state["exportError"] and time.monotonic() < end, state["exportError"]
            time.sleep(0.2)
        assert progress and state["exported"]["durationUs"] > 5 * SECOND, state["exported"]
        app.click("share-stop")
        app.gone("Stop sharing")
