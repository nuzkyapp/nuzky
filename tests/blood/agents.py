"""An agent of the person's own at work in the open project over MCP."""
from app import Failed, clips
from rig import MEDIA, SAMPLE, SECOND, Agent, Person, alike, apart, frame, journey


@journey("an agent's run shows in the open app as it goes, holds the lock, is one step to undo and one version, and a run it discards leaves nothing")
def agent_at_work():
    with Person() as app:
        app.begin(MEDIA / "portrait.mp4")
        app.saved()
        clip = app.clips()[0]["id"]
        plain = app.go(SECOND) and app.picture()
        with Agent(app) as agent:
            with agent.run("Upside down") as run:
                app.until("the run", lambda s: s["snapshot"]["openRunLabel"] == "Upside down")
                app.sees("AI is editing")
                agent.call("apply_edits", run_id=run, request_id="flip", edits=[{"type": "updateClip", "clipId": clip, "flipHorizontal": True, "flipVertical": True}])
                app.until("the flip", lambda s: clips(s)[0]["content"].get("flipVertical"))
                app.key("S")
                assert len(app.clips()) == 1, "the person edits under the agent's lock"
            app.until("the end of the run", lambda s: not s["snapshot"]["openRunLabel"])
            alike(app.picture(), plain.rotate(180), "the flipped preview")
            alike(frame(app.export("flipped.mp4"), 1), frame(MEDIA / "portrait.mp4", 1).rotate(180), "the flipped export")
            agent.call("get_state")
            run = agent.call("begin_run", label="Never mind")["run_id"]
            agent.call("apply_edits", run_id=run, request_id="cut", edits=[{"type": "rippleDeleteRanges", "ranges": [{"startUs": 0, "endUs": SECOND}]}])
            agent.call("end_run", run_id=run, action="discard")
        app.until("the video as it was", lambda s: not s["snapshot"]["openRunLabel"] and clips(s)[0]["durationUs"] == 6 * SECOND)
        app.click("versions")
        app.sees("Upside down")
        app.key("Esc")
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: not clips(s)[0]["content"].get("flipVertical"))


@journey("a locked track stays as it is for the person and for an agent, who is told its name, and looks the same as unlocked")
def locked_track():
    with Person() as app:
        app.begin(MEDIA / "portrait.mp4")
        app.edit({"type": "addText", "startUs": SECOND, "text": "Hook", "style": {"fontSize": 200, "color": "#ffffff"}})
        title = next(c for c in app.clips() if c["content"].get("text"))
        app.go(2 * SECOND)
        free = app.picture()
        track = next(t for t in app.state()["snapshot"]["project"]["tracks"] if t["clips"][0]["id"] == title["id"])
        app.click(f"lock-{track['id']}")
        app.until("the lock", lambda s: any(t.get("locked") for t in s["snapshot"]["project"]["tracks"]))
        assert app.saved()["version"] == 17
        alike(app.picture(), free, "the locked project", 0.001)
        with Agent(app) as agent, agent.run("Remove the title") as run:
            try:
                agent.call("apply_edits", run_id=run, request_id="delete", edits=[{"type": "deleteClips", "clipIds": [title["id"]]}])
                raise AssertionError("the locked title was deleted")
            except Failed as why:
                assert f"“{track['name']}” is locked" in str(why), why
            agent.call("apply_edits", run_id=run, request_id="unlock", edits=[{"type": "updateTrack", "trackId": track["id"], "locked": False}])
        app.until("the title unlocked", lambda s: not any(t.get("locked") for t in s["snapshot"]["project"]["tracks"]) and len(clips(s)) == 2)


@journey("a lower third an agent writes as a scene shows in its corner, a name typed into its field changes there alone, and the export has it")
def motion_graphic():
    from e2e.graphics import GUIDE_COUNTER, LOWER_THIRD, LONGER_NAME
    with Person() as app:
        app.begin(SAMPLE)
        app.go(3 * SECOND)
        plain = app.picture()
        app.saved()
        with Agent(app) as agent, agent.run("Add a lower third") as run:
            made = agent.call("apply_edits", run_id=run, request_id="add", edits=[{"type": "addGraphic", "startUs": SECOND, "durationUs": 5 * SECOND, "scene": LOWER_THIRD}])["created"][0]
            agent.call("apply_edits", run_id=run, request_id="count", edits=[{"type": "addGraphic", "startUs": 7 * SECOND, "durationUs": 5 * SECOND, "scene": GUIDE_COUNTER, "values": {"count": 98765}, "cues": [{"name": "twelve", "timeUs": 7_500_000}]}])
        app.until("the graphic", lambda s: any(c["id"] == made for c in clips(s)) and not s["snapshot"]["openRunLabel"])

        def changed(a, b, left, top, right, bottom):
            box = [round(v * k) for v, k in zip((left, top, right, bottom), a.size * 2)]
            return float((apart(a.crop(box), b.crop(box)) > 24).mean())

        shown = app.picture()
        corner, rest = (0, 0.7, 0.45, 1), (0.5, 0, 1, 0.6)
        assert changed(plain, shown, *corner) > 0.1 and changed(plain, shown, *rest) < 0.01
        app.click(f"clip-{made}")
        app.sees("Name", "Role", key="inspector")
        app.named("Name", "field")
        app.key("Ctrl+A")
        app.type(LONGER_NAME)
        app.key("Enter")
        app.until("the name", lambda s: any((c["content"].get("values") or {}).get("name") == LONGER_NAME for c in clips(s)))
        renamed = app.picture()
        assert changed(shown, renamed, *corner) > 0.02 and changed(shown, renamed, *rest) < 0.01
        file = app.export("out.mp4", range={"startUs": 0, "endUs": 12 * SECOND})
        alike(renamed, frame(file, 3), "the export of the lower third")
        app.go(10 * SECOND)
        alike(app.picture(), frame(file, 10), "the export of the counter")
