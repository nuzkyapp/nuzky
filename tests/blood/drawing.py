"""What was set on a picture, a text or a scene, drawn the same in the preview, by the engine and in the export."""
import json
import shutil

from app import clips
from rig import MEDIA, ROOT, SAMPLE, SECOND, Agent, Person, agree, alike, changed, ffmpeg, frame, gallery, journey, models_served, place

PLAIN = {"x": 0, "y": 0, "scale": 1, "rotation": 0, "opacity": 1}
WIDE = {"type": "setCanvas", "width": 1920, "height": 1080, "background": None, "backgroundBlur": None, "fps": None}


def coloured(image):
    """The part of a picture that is not the black of the canvas."""
    lit = image.convert("RGB").split()[2].point(lambda v: 255 * (v > 30))
    return image.crop(lit.getbbox())


def inner(image):
    """A picture without its edges, where handles lie over it."""
    w, h = image.size
    return image.crop((round(w * 0.12), round(h * 0.12), round(w * 0.88), round(h * 0.88)))


@journey("a picture keeps just what its crop showed, also when it is turned, flipped and zooms, in the preview and the export")
def crop():
    import numpy as np
    from PIL import Image
    across, down = np.meshgrid(np.arange(960), np.arange(540))
    Image.fromarray(np.stack([across * 255 // 959, down * 255 // 539, np.full_like(across, 60)], 2).astype("uint8")).save(place() / "map.png")
    with Person() as app:
        clip = clips(app.begin(place() / "map.png"))[0]["id"]
        app.edit({"type": "setCanvas", "width": 1080, "height": 1920, "background": None, "backgroundBlur": None, "fps": None})

        def cropped(ratio, dx, dy, name, *times):
            app.click(f"clip-{clip}")
            app.key("C")
            app.shows("crop-overlay")
            app.click(f"crop-{ratio}")
            app.ask("drag", key="crop-body", dx=dx, dy=dy)
            chosen = app.look("crop-body")
            app.key("Enter")
            app.until("the crop", lambda s: clips(s)[0]["content"]["transform"].get("crop") or any(k["transform"].get("crop") for k in clips(s)[0]["keyframes"]))
            for shown in agree(app, app.export(name), *times):
                part = coloured(shown)
                w, h = (int(v) for v in ratio.split(":"))
                assert abs(part.width / part.height / (w / h) - 1) < 0.03, f"{ratio} became {part.size}"
                alike(inner(part), inner(chosen).resize(inner(part).size), f"what the {ratio} crop keeps")

        app.go(SECOND)
        cropped("9:16", 60, 0, "crop.mp4", SECOND)
        app.key("Ctrl+Z")
        app.until("the whole picture", lambda s: not clips(s)[0]["content"]["transform"].get("crop"))
        app.edit({"type": "updateClip", "clipId": clip, "transform": {**PLAIN, "rotation": 90}, "flipHorizontal": True})
        cropped("4:5", 0, 40, "turned.mp4", SECOND)
        app.edit({"type": "updateClip", "clipId": clip, "transform": PLAIN, "flipHorizontal": False})
        app.edit({"type": "setKeyframes", "clipId": clip, "keyframes": [{"tUs": 0, "transform": PLAIN, "ease": "linear"}, {"tUs": 2 * SECOND, "transform": {**PLAIN, "scale": 1.5}, "ease": "linear"}]})
        cropped("1:1", -40, 0, "zoomed.mp4", 300_000, 1_700_000)


@journey("masks stacked on a clip, one taken out of another and one that moves, look the same in the preview and the export, on a steadied clip too, and an agent sets them")
def masks():
    with Person() as app:
        app.begin(MEDIA / "portrait.mp4")
        clip = app.clips()[0]["id"]
        heart = {"kind": "heart", "x": 0, "y": -0.1, "width": 0.8, "height": 0.4, "rotation": 15, "feather": 0.05}
        hole = {"kind": "circle", "x": 0, "y": -0.1, "width": 0.3, "height": 0.15, "rotation": 0, "feather": 0, "mode": "subtract"}
        path = {"kind": "path", "x": 0, "y": 0.3, "width": 0.6, "height": 0.2, "rotation": 0, "feather": 0, "points": [[0, 0], [1, 0.2], [0.8, 1], [0.1, 0.9]]}
        lower = lambda m: {**m, "y": m["y"] + 0.12}
        plain = app.go(SECOND) and app.picture()
        app.edit({"type": "setKeyframes", "clipId": clip, "keyframes": [
            {"tUs": 0, "transform": {**PLAIN, "masks": [heart, hole, path]}, "ease": "linear"},
            {"tUs": 2 * SECOND, "transform": {**PLAIN, "masks": [lower(m) for m in (heart, hole, path)]}, "ease": "linear"}]})
        first, last = agree(app, app.export("masks.mp4", range={"startUs": 0, "endUs": 3 * SECOND}), 200_000, 1_700_000)
        assert changed(plain, first) > 0.4 and changed(first, last) > 0.05
        app.edit({"type": "updateClip", "clipId": clip, "stabilize": {"type": "tripod"}})
        app.until("the steady clip", lambda s: any(j["id"].startswith("stabilize") and j["status"] == "done" for j in s["jobs"]), 60)
        agree(app, app.export("steady.mp4", range={"startUs": 0, "endUs": 3 * SECOND}), SECOND)
        app.saved()
        with Agent(app) as agent, agent.run("Star") as run:
            agent.call("apply_edits", run_id=run, request_id="star", edits=[
                {"type": "setKeyframes", "clipId": clip, "keyframes": []},
                {"type": "updateClip", "clipId": clip, "transform": {**PLAIN, "masks": [{"kind": "star", "width": 0.8, "height": 0.45}]}}])
        app.until("the star", lambda s: not s["snapshot"]["openRunLabel"] and clips(s)[0]["content"]["transform"].get("masks", [{}])[0].get("kind") == "star" or clips(s)[0]["content"]["transform"].get("mask"))
        assert changed(last, app.picture()) > 0.1


@journey("capitals, spacing, an outline and a soft shadow show under a text in the preview as in the export, while the project keeps it as typed")
def text_look():
    grey = place() / "grey.png"
    ffmpeg("-f", "lavfi", "-i", "color=0x808080:s=1080x1920", "-frames:v", "1", grey)
    with Person() as app:
        app.begin(grey)
        shadow = {"color": "#000000", "opacity": 0.9, "blur": 0.15, "distance": 12, "angle": -45}
        app.edit({"type": "addText", "startUs": 0, "text": "ahoj světe", "style": {"fontSize": 150, "color": "#ffe14d"}})
        text = next(c["id"] for c in app.clips() if c["content"].get("text"))
        app.go(SECOND)
        plain = app.picture()
        app.edit({"type": "updateClip", "clipId": text, "style": {"fontSize": 150, "color": "#ffe14d", "letterCase": "upper", "letterSpacing": 0.1, "shadow": shadow}})
        [shown] = agree(app, app.export("text.mp4", quality="high"), SECOND)
        width = lambda image: (lambda xs: max(xs) - min(xs))([i % image.width for i, (r, g, b) in enumerate(image.getdata()) if r > 180 and b < 140])
        dark = lambda image: sum(1 for r, g, b in image.getdata() if r < 90) / (image.width * image.height)
        assert width(shown) > 1.15 * width(plain), (width(plain), width(shown))
        assert dark(plain) < 0.0005 < 0.002 < dark(shown), (dark(plain), dark(shown))
        assert next(c for t in app.saved()["tracks"] for c in t["clips"] if c["id"] == text)["content"]["text"] == "ahoj světe"


@journey("an effect and a transition from the gallery go on with one click, draw the same in the preview and the export, and are asked for where they are missing, not fetched")
def gallery_looks():
    with gallery("rain-on-glass", "paper-tear") as (url, asked), Person(env={"NUZKY_GALLERY_URL": url}) as app:
        app.begin(MEDIA / "talk.mp4")
        app.go(4 * SECOND)
        app.key("S")
        first, second = (c["id"] for c in app.until("the cut", lambda s: len(clips(s)) == 2) and app.clips())
        app.go(2 * SECOND)
        plain = app.picture()
        app.click(f"clip-{first}")
        app.click("tab-effects")
        app.shows("browse-gallery")
        assert not asked, asked
        app.click("browse-gallery")
        app.click("browse-shared") if app.find("browse-shared") else None
        app.shows("shared-rain-on-glass-rain-on-glass")
        app.sees("Rain on glass", "GPL-3.0-or-later")
        assert not any(a["path"].endswith(".wgsl") for a in asked), asked
        app.click("shared-rain-on-glass-rain-on-glass")
        app.until("the effect", lambda s: [e["effect"] for e in clips(s)[0].get("effects") or []] == ["rain-on-glass"])
        app.edit({"type": "setTransition", "clipId": second, "transition": {"kind": "dissolve", "durationUs": SECOND, "look": {"plugin": "paper-tear", "effect": "paper-tear", "name": "Paper tear", "version": "1.0.0", "params": {}}}})
        app.sees("isn't installed", seconds=10) if app.click(f"clip-{second}") else None
        [issue] = [i for i in app.req("EffectIssues") if i["effect"] == "paper-tear"]
        assert issue["installed"] is None, issue
        assert not any("paper-tear" in a["path"] and a["path"].endswith(".wgsl") for a in asked), "a missing look was fetched by itself"
        [shared] = [p for p in app.req("GalleryPlugins", refresh=False) if p["id"] == "paper-tear"]
        app.req("InstallGalleryPlugin", id="paper-tear", key=shared["key"], replacing=None)
        assert app.req("EffectIssues") == []
        wet, torn = agree(app, app.export("looks.mp4", quality="high"), 2 * SECOND, 4_200_000)
        assert changed(plain, wet) > 0.03
        app.leave()
        kept = place() / "rain"
        shutil.move(app.data / "plugins/rain-on-glass", kept)
        before = len(asked)
        app.again()
        app.open(app.path)
        app.until("the project", lambda s: s["page"] == "editor" and s.get("frame"))
        app.go(2 * SECOND)
        assert changed(plain, app.picture()) < 0.01, "a look that is not here is drawn"
        shutil.copytree(kept, app.data / "plugins/rain-on-glass")
        app.event("PluginsChanged")
        app.ask("wait", ms=1500)
        alike(app.picture(), wet, "the look put back by hand")
        assert not any(a["path"].endswith(".wgsl") for a in asked[before:])


@journey("a 3D scene an agent writes shows its number and place as fields, a new number shows there alone, it plays on, and the export has it", limit=180)
def scene_3d():
    from e2e.graphics import DIAL
    with Person() as app:
        app.begin(SAMPLE)
        app.edit(WIDE)
        app.go(3 * SECOND)
        plain = app.picture()
        app.saved()
        with Agent(app) as agent:
            with agent.run("Add a dial") as run:
                done = agent.call("apply_edits", run_id=run, request_id="add", edits=[{"type": "addGraphic", "startUs": SECOND, "durationUs": 6 * SECOND, "scene": DIAL}])
            assert not any(g["findings"] for g in done["graphics"]), done["graphics"]
            made = done["created"][0]
            app.until("the scene", lambda s: any(c["id"] == made for c in clips(s)) and not s["snapshot"]["openRunLabel"])
            shown = app.picture()
            assert changed(plain, shown) > 0.5
            app.click(f"clip-{made}")
            app.sees("Degrees", "Place", key="inspector")
            app.named("Degrees", "field")
            app.key("Ctrl+A")
            app.type("12")
            app.key("Enter")
            values = lambda s: next(c["content"].get("values") for c in clips(s) if c["id"] == made)
            app.until("the number", lambda s: values(s) == {"degrees": 12})
            dial, corner = (0.4, 0.4, 0.6, 0.6), (0.05, 0.05, 0.2, 0.2)
            colder = app.picture()
            assert changed(shown, colder, dial) > 0.02 and changed(shown, colder, corner) < 0.01, (changed(shown, colder, dial), changed(shown, colder, corner))
            app.key("Space")
            app.until("playing on", lambda s: s["timeUs"] > 5 * SECOND)
            app.key("Space")
            with agent.run("Turn the disc white") as run:
                agent.call("apply_edits", run_id=run, request_id="white", edits=[{"type": "updateGraphic", "clipId": made, "set": {"three.objects[1].color": "#FFFFFF", "three.objects[1].metalness": 0}}])
        app.until("the end of the run", lambda s: not s["snapshot"]["openRunLabel"])
        assert values(app.state()) == {"degrees": 12}
        [white] = agree(app, app.export("scene.mp4", range={"startUs": 0, "endUs": 7 * SECOND}), 3 * SECOND)
        assert changed(colder, white, dial) > 0.02


@journey("an agent puts the speaker on a 3D stage without the person models: its edit answers at once, the app asks, Not now tells it, and Download puts them there", limit=300)
def on_stage():
    from e2e.graphics import STAGE
    from app import Failed
    with models_served() as (url, asked), Person(env={"NUZKY_MODEL_URL": url}) as app:
        app.begin(SAMPLE)
        app.go(1_500_000)
        app.saved()
        stage = {"type": "addGraphic", "startUs": SECOND, "durationUs": SECOND, "scene": STAGE}
        with Agent(app) as agent:
            with agent.run("Put them on a stage") as run:
                made = agent.call("apply_edits", run_id=run, request_id="one", edits=[stage])["created"][0]
                question = app.event("ModelQuestion", lambda v: v["id"], 10)
                app.req("AnswerModelQuestion", id=question["id"], download=False, model=None)
                try:
                    agent.call("inspect_frames", times_us=[1_500_000])
                    raise AssertionError("the stage was drawn without its models")
                except Failed as why:
                    assert "MODEL_DECLINED" in str(why), why
            app.until("the end of the run", lambda s: not s["snapshot"]["openRunLabel"])
            assert not asked
            app.click(f"clip-{made}")
            app.sees("needs the person models (204 MB)", key="inspector")
            waiting = app.picture()
            app.click(f"clip-{made}")
            app.named("Download", "button")
            app.gone("person models", key="inspector", seconds=60)
            app.until("the person", lambda s: (m := [j for j in s["jobs"] if j["id"].startswith("matte:")]) and all(j["status"] == "done" for j in m), 150)
            app.ask("wait", ms=1000)
            assert changed(waiting, app.picture()) > 0.05, "the person is not on the stage"
            assert len(asked) == len({a["path"] for a in asked}) == 3, asked
            [shown] = agree(app, app.export("stage.mp4", range={"startUs": 0, "endUs": 2 * SECOND}), 1_500_000)
            seen = agent.call("inspect_frames", times_us=[1_500_000])
            assert "MODEL" not in json.dumps(seen)[:400]


@journey("colour fields move the video aside, list every beat's words and numbers, and a new number shows in the preview and the export", limit=180, needs=("rvm-mobilenetv3.onnx",))
def colour_fields():
    from e2e.graphics import SHEETS
    with Person(models=("rvm-mobilenetv3.onnx",)) as app:
        app.begin(SAMPLE)
        app.edit(WIDE)
        app.go(3 * SECOND)
        plain = app.picture()
        app.saved()
        with Agent(app) as agent, agent.run("Show the sheets") as run:
            done = agent.call("apply_edits", run_id=run, request_id="add", edits=[{"type": "addGraphic", "startUs": SECOND, "durationUs": 7 * SECOND, "scene": SHEETS}])
        made = done["created"][0]
        assert not any(g["findings"] for g in done["graphics"]), done["graphics"]
        app.until("the person", lambda s: (m := [j for j in s["jobs"] if j["id"].startswith("matte:")]) and all(j["status"] == "done" for j in m), 100)
        assert changed(plain, app.picture()) > 0.5
        app.click(f"clip-{made}")
        app.sees("Nine sheets a week", "Now two", "Time for clients", "back a day", key="inspector")
        app.go(7 * SECOND)
        six = app.picture()
        app.click(f"clip-{made}")
        app.named("Number 3.1", "field")
        app.key("Ctrl+A")
        app.type("3")
        app.key("Enter")
        app.until("the number", lambda s: any((c["content"].get("values") or {}).get("number 3.1") == 3 for c in clips(s)))
        [three] = agree(app, app.export("fields.mp4", range={"startUs": 0, "endUs": 8 * SECOND}), 7 * SECOND)
        assert changed(six, three) > 0.02
