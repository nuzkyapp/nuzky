"""Plugins and their gallery, templates, the creator's style, the sample, and recording the screen."""
import json
import shutil
import time

from app import Failed, clips
from rig import E2E, EXAMPLES, MEDIA, SECOND, SPEECH, Person, ffmpeg, gallery, journey, place


@journey("a plugin put into its folder shows, is tried without changing anything, runs as one edit, and one from the gallery installs and goes to the Trash")
def plugins():
    with gallery("vhs") as (url, asked), Person(env={"NUZKY_GALLERY_URL": url}) as app:
        app.begin(MEDIA / "talk.mp4")
        assert app.req("ListPlugins") == []
        shutil.copytree(EXAMPLES / "remove-short-clips", app.data / "plugins/remove-short-clips")
        app.event("PluginsChanged")
        [mine] = app.req("ListPlugins")
        assert mine["status"] == "ok" and not asked
        [shared] = app.req("GalleryPlugins", refresh=True)
        app.refuses("GALLERY", "InstallGalleryPlugin", id=shared["id"], key="other", replacing=None)
        assert app.req("InstallGalleryPlugin", id=shared["id"], key=shared["key"], replacing=None)[0]["state"] == "installed"
        assert app.req("EffectIssues") == []
        app.edit({"type": "splitClip", "clipId": app.clips()[0]["id"], "atUs": 200000})
        run = dict(id="remove-short-clips", values={i["id"]: i.get("default") for i in mine["manifest"]["inputs"]}, selection=[], playhead_us=0)
        assert app.req("PreviewPlugin", **run)["error"] is None and len(app.clips()) == 2
        app.req("CancelPluginPreview")
        app.refuses("EPOCH_CHANGED", "RunPlugin", action=None, file=None, expected_epoch="other", **run)
        assert app.req("RunPlugin", action=None, file=None, expected_epoch=app.epoch, **run)["snapshot"]
        app.event("RunSummary")
        app.until("the short clip gone", lambda s: len(clips(s)) == 1)
        app.refuses("PLUGIN_NOT_FOUND", "ShowPluginFolder", id="../models")
        app.req("ShowPluginFolder", id="vhs")
        assert (app.folder / "opened.txt").read_text().strip().endswith("plugins/vhs")
        app.refuses("", "AllowPluginAccess", id="vhs", key="wrong")
        app.req("RemovePlugin", id="vhs")
        assert (app.home / ".Trash/vhs").is_dir() and len(app.req("ListPlugins")) == 1


@journey("a plugin with full access runs only once it is allowed, again after its script changes, and writes the timeline where the person chose without touching the project")
def full_access():
    with Person() as app:
        shutil.copytree(EXAMPLES / "export-xml", app.data / "plugins/export-xml")
        app.begin(MEDIA / "talk.mp4")
        before, out = app.saved(), place() / "timeline.xml"
        this = lambda: next(p for p in app.req("ListPlugins") if p["id"] == "export-xml")
        run = dict(id="export-xml", values={}, action="save", selection=[], playhead_us=0, file=str(out), expected_epoch=app.epoch)
        app.click("tab-plugins")
        app.named("Export XML")
        app.sees("Full access: it can read, change and delete your files", key="inspector")
        app.refuses("", "RunPlugin", **run)
        assert not this()["allowed"] and not list(place().glob("*.xml"))
        app.req("AllowPluginAccess", id="export-xml", key=this()["accessKey"])
        app.req("RunPlugin", **run)
        assert "talk.mp4" in out.read_text() and app.saved() == before and not app.state()["snapshot"]["canUndo"]
        script = app.data / "plugins/export-xml/plugin.js"
        script.write_text(script.read_text() + "\n// changed\n")
        app.event("PluginsChanged")
        assert not this()["allowed"]
        app.refuses("", "RunPlugin", **{**run, "file": str(place() / "again.xml")})
        assert not (place() / "again.xml").exists()


@journey("a plugin turned on for imports runs by itself on the next new project, one toast says what it did, and its undo takes it all back")
def runs_after_import():
    from e2e.plugins import AUTO_PLUGINS
    with Person() as app:
        shutil.copytree(EXAMPLES / "remove-pauses", app.data / "plugins/remove-pauses")
        name, description, script = AUTO_PLUGINS["title-card"]
        (app.data / "plugins/title-card").mkdir()
        (app.data / "plugins/title-card/plugin.json").write_text(json.dumps({"nuzkyPlugin": 2, "id": "title-card", "name": name, "version": "1.0.0", "description": description}))
        (app.data / "plugins/title-card/plugin.js").write_text(script)
        assert len(clips(app.begin(MEDIA / "talk.mp4"))) == 1
        app.click("tab-plugins")
        for plugin in ("Remove pauses", "Title card"):
            app.named(plugin)
            app.shows("run-after-import")
            app.click("run-after-import")
        app.opens(MEDIA / "reel-1.mp4")
        app.until("the plugins' work", lambda s: len(app.clips("main")) > 1 and any(c["content"].get("text") == "Title card" for c in clips(s)))
        app.sees("Plugins ran after import. Remove pauses: removed", "Title card: added a title.")
        app.named("Undo", "button")
        app.until("the video as imported", lambda s: len(clips(s)) == 1)


@journey("the project is saved as a template, goes to a file and back, and starts a new project with its shots empty")
def templates():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        app.saved()
        built = app.req("ListTemplates")
        assert built and all(t["builtIn"] for t in built) and app.req("TemplatePoster", id=built[0]["id"])["width"] > 0
        shot = app.req("TemplatePlan", path=str(app.path))["clips"][0]["clipIds"][0]
        save = dict(path=str(app.path), name="Můj střih", empty=[{"clipId": shot, "name": "Me"}])
        made = app.req("SaveTemplate", replace=False, **save)
        app.refuses("TEMPLATE_EXISTS", "SaveTemplate", replace=False, **save)
        assert app.req("SaveTemplate", replace=True, **save)["name"] == "Můj střih"
        id = app.req("RenameTemplate", id=made["id"], name="Talk")["id"]
        out = place() / "talk.nuzkytemplate"
        app.req("ExportTemplate", id=id, path=str(out))
        snap = app.req("NewProjectFromTemplate", id=id)
        assert snap["path"] != str(app.path) and snap["project"]["name"] == "Talk" and any(a.get("emptyShot") for a in snap["project"]["assets"])
        app.req("TrashTemplate", id=id)
        assert all(t["builtIn"] for t in app.req("ListTemplates")) and list((app.home / ".Trash").glob("*.nuzkytemplate"))
        back = app.req("ImportTemplate", path=str(out))
        assert back["name"] == "Talk" and not back["missing"], back


@journey("one click connects Claude Code and Codex, keeps the rest of their settings and a copy, and turns Agent access on")
def connect_agents():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        claude, codex = app.home / ".claude.json", app.home / ".codex/config.toml"
        codex.parent.mkdir()
        claude.write_text('{\n  "theme": "dark",\n  "mcpServers": {"other": {"command": "x"}}\n}\n')
        codex.write_text('model = "m" # mine\n')
        assert [c["state"] for c in app.req("AgentConnections")][:2] == ["ConnectState.Missing"] * 2
        for agent, file in (("claude", claude), ("codex", codex)):
            before = file.read_text()
            assert app.req("ConnectAgent", agent=agent)["state"] == "ConnectState.Connected"
            [kept] = file.parent.glob(f"{file.name}.nuzky-backup-*")
            assert kept.read_text() == before
        servers = json.loads(claude.read_text())["mcpServers"]
        assert servers["nuzky"]["args"] == ["mcp", "--current", "--allow-write"] and servers["other"]
        assert codex.read_text().startswith('model = "m" # mine\n') and "[mcp_servers.nuzky]" in codex.read_text()
        assert app.req("AgentAccess") == {"on": True, "atLaunch": True}


@journey("a change of the style's file shows at once, its settings stick, CapCut's drafts are offered, and learning says what it cannot use")
def style():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        assert app.req("StyleView")["text"] is None and app.req("StyleIsOld") is False
        (app.data / "EDIT.md").write_text("# Editing style\n\n## Your rules\n\n- Keep it short.\n")
        app.event("StyleChanged")
        assert app.req("StyleView")["own"] == ["Keep it short."]
        changed = {k: not v if isinstance(v, bool) else v for k, v in app.req("StyleSettings").items()}
        assert app.req("SetStyleSettings", settings=changed) == changed
        assert app.req("SetCutLevel", level=5)["level"] == 5
        app.event("CutLevelChanged")
        app.refuses("", "SetCutLevel", level=9)
        draft = place() / "drafts/One"
        draft.mkdir(parents=True)
        (draft / "draft_info.json").write_text(json.dumps({"tracks": [], "materials": {}}))
        (draft / "draft_meta_info.json").write_text(json.dumps({"draft_name": "First", "tm_draft_modified": 1700000000000000, "tm_duration": 5000000}))
        ffmpeg("-ss", "1", "-i", MEDIA / "talk.mp4", "-frames:v", "1", draft / "draft_cover.jpg")
        [found] = app.req("StyleCapcutDrafts", folder=str(draft.parent))
        assert (found["name"], found["durationUs"]) == ("First", 5 * SECOND) and app.req("CapcutDraftCover", path=found["path"])["height"] == 360
        app.refuses("Choose 1 to 3", "StartStyleLearning", pairs=[])
        app.refuses("Choose a project", "StartTimelineLearning", paths=[])
        app.refuses("Choose a finished video", "StartTemplateLearning", path=None, link=None)
        app.refuses("NOT_LEARNED", "StyleUseLearned", job_id="style:1")
        app.job(app.req("StartTimelineLearning", paths=["/nowhere.xml"]), ends="failed")


@journey("the style is learned from a recording and its cut, and a finished video becomes rules and a template", limit=400, needs=SPEECH)
def learn_style():
    talk, short = MEDIA / "talk.mp4", place() / "short.mp4"
    ffmpeg("-i", talk, "-vf", "select='lt(t,4)+gt(t,7)',setpts=N/FRAME_RATE/TB", "-af", "aselect='lt(t,4)+gt(t,7)',asetpts=N/SR/TB", short)
    with Person(models=SPEECH) as app:
        app.begin(talk)
        app.job(app.req("StartStyleLearning", pairs=[{"recording": str(talk), "cut": str(short)}]), 300)
        pair = app.event("StylePair")
        assert pair["error"] is None and pair["matched"] > 0.5, pair
        id = app.req("StartTemplateLearning", path=str(short), link=None)
        app.job(id, 300)
        assert app.req("TemplateView", job_id=id)["durationUs"] > 5 * SECOND
        try:
            seen = app.req("TemplatePreview", job_id=id, leave_out=[])["version"]
        except Failed as why:
            assert "one shot" in str(why) or "NOT" in str(why), why
        else:
            assert app.req("TemplateAddToStyle", job_id=id, leave_out=[], seen=seen)["rules"]


@journey("the sample opens offline with its words, and the tour's edit cuts its pauses and captions it in one run")
def sample():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        opened = app.req("OpenSample")["snapshot"]["sessionEpoch"]
        app.refuses("EPOCH_CHANGED", "SampleRun", expected_epoch=app.epoch)
        done = app.req("SampleRun", expected_epoch=opened)
        assert done["pauses"] >= 10 and done["captions"] >= 20 and done["words"] == 0 and done["afterUs"] < done["beforeUs"] - 3 * SECOND, done
        app.event("RunSummary", lambda v: v["cut"])


@journey("a screen recording lands in Media with its pointer, zooms in on its clicks once it is placed, as a step of its own, ends when the system ends it, and Discard keeps nothing")
def record_screen():
    log, end, pointer = place() / "capture.log", place() / "capture-end", place() / "pointer.json"
    pointer.write_text(json.dumps({"version": 1, "moves": [[0, 0.5, 0.5], [1500000, 0.2, 0.3], [6000000, 0.7, 0.6]], "clicks": [[2000000, 0.2, 0.3], [5000000, 0.7, 0.6]]}))
    env = {"NUZKY_SCREENCAPTURE": str(E2E / "fake_screencapture"), "NUZKY_FAKE_SCREENCAPTURE_LOG": str(log), "NUZKY_FAKE_SCREENCAPTURE_VIDEO": str(MEDIA / "wide-head.mp4"),
           "NUZKY_FAKE_SCREENCAPTURE_END": str(end), "NUZKY_FAKE_POINTER": str(pointer)}
    with Person(env=env) as app:
        app.begin(MEDIA / "talk.mp4")
        now = dict(expected_epoch=app.epoch)
        began = app.req("ScreenRecordStart", window=None)
        app.refuses("RECORDING", "ScreenRecordStart", window=None)
        assert app.req("ScreenRecording")["startedMs"] == began["startedMs"] and abs(began["startedMs"] / 1000 - time.time()) < 5
        time.sleep(1.2)
        recorded = app.req("ScreenRecordStop", keep=True, take_shape=False, **now)["project"]["assets"][-1]
        assert app.req("RecordedClicks") == [{"assetId": recorded["id"], "clicks": 2}]
        placed = lambda s: next((c for c in clips(s) if c["content"].get("assetId") == recorded["id"]), {})
        app.ask("hover", key=f"media-{recorded['id']}")
        app.named(f"Add {recorded['name']} at playhead", "button")
        clip = placed(app.until("the zoom on the clicks", lambda s: placed(s).get("keyframes")))["id"]
        app.sees("Zoomed in on 2 clicks")
        app.key("Ctrl+Z")
        app.until("the recording without its zoom", lambda s: placed(s) and not placed(s).get("keyframes"))
        app.key("Ctrl+Shift+Z")
        app.until("the zoom again", lambda s: placed(s).get("keyframes"))
        again = app.req("ZoomOnClicks", clip_ids=[clip], fresh=False, **now)
        assert again["snapshot"] is None and again["zooms"], again
        app.refuses("NO_POINTER", "ZoomOnClicks", clip_ids=[next(c["id"] for c in app.clips() if c["id"] != clip)], fresh=False, **now)
        app.req("ScreenRecordStart", window={"id": 7, "app": "Notes", "title": "List"})
        end.write_text("")
        app.event("ScreenRecordingEnded")
        app.refuses("EPOCH_CHANGED", "ScreenRecordStop", keep=True, take_shape=True, expected_epoch="other")
        assert app.req("ScreenRecordStop", keep=True, take_shape=True, **now)["project"]["assets"][-1]["name"] == "Notes · List"
        assert {"-l7", "-o"} <= set(json.loads(log.read_text().splitlines()[1]))
        end.unlink()
        kept = len(list((app.data / "recordings").iterdir()))
        app.req("ScreenRecordStart", window=None)
        assert app.req("ScreenRecordStop", keep=False, take_shape=False, **now) is None
        assert len(list((app.data / "recordings").iterdir())) == kept


@journey("while the screen is recorded, the places of the real pointer are kept beside it")
def record_pointer():
    env = {"NUZKY_SCREENCAPTURE": str(E2E / "fake_screencapture"), "NUZKY_FAKE_SCREENCAPTURE_LOG": str(place() / "capture.log"),
           "NUZKY_FAKE_SCREENCAPTURE_VIDEO": str(MEDIA / "wide-head.mp4"), "NUZKY_FAKE_SCREENCAPTURE_END": str(place() / "capture-end")}
    with Person(env=env) as app:
        app.begin(MEDIA / "talk.mp4")
        app.req("ScreenRecordStart", window=None)
        time.sleep(2)
        kept = app.req("ScreenRecordStop", keep=True, take_shape=False, expected_epoch=app.epoch)["project"]["assets"][-1]["path"]
        kept = json.loads(open(kept + ".pointer.json").read())
        assert kept["version"] == 1 and kept["moves"], kept


@journey("without a network every model says why it did not come, and nothing is taken for downloaded")
def missing_models():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        models = app.req("SpeechModels")
        assert not any(m["downloaded"] for m in models)
        app.req("PickSpeechLanguage", language="cs")
        app.refuses("", "PickSpeechLanguage", language="xx")
        app.req("PickSpeechModel", model=models[0]["id"], language="cs")
        app.refuses("Unknown speech model", "StartTranscript", model="none", language="en", refresh=False, any_model=False, expected_epoch=app.epoch)
        app.job(app.req("StartSpeechSetup", model=models[0]["id"], language="en"), ends="failed")
        app.job(app.req("StartVisionModels", repair=False, set=None), ends="failed")
        voice = app.req("Voices")[0]["id"]
        app.job(app.req("StartVoiceDownload", voice=voice), ends="failed")
        assert app.req("NoVoiceFor", text="Dobrý den, tohle je český text o počasí.", voice="en-heart")["why"]
        assert app.req("VoiceSample", voice="en-heart", id="v")["durationUs"] > 0
        assert not any(m["downloaded"] for m in app.req("SpeechModels"))
