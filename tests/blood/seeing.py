"""Faces, people and objects in the picture, and covers."""
from app import clips
from rig import FACES, MEDIA, SECOND, Agent, Person, agree, alike, ffmpeg, frame, journey, models_served, place

GREEN = {"type": "color", "color": "#00ff00"}
OBJECT = ("edgetam-vision-encoder.onnx", "edgetam-mask-decoder.onnx", "edgetam-memory-attention.onnx", "edgetam-memory-encoder.onnx")
ENHANCER = ("2x-nomosuni-compact-multijpg.safetensors", "2x-nomosuni-compact-otf-medium.safetensors", "yunet-2026may.onnx")


def part(image, box):
    return image.crop([round(v * size) for v, size in zip(box, (image.width, image.height) * 2)])


def green(image, box):
    """The share of a part of the picture, given in fractions, that is the green put behind."""
    points = list(part(image, box).resize((60, 60)).getdata())
    return sum(1 for r, g, b in points if g > 180 and r < 100 and b < 100) / len(points)


def detail(image, box=(0.02, 0.02, 0.98, 0.98)):
    """How much fine detail a part of the picture has."""
    import numpy as np
    g = np.asarray(part(image, box).convert("L"), dtype=float)
    return float((4 * g[1:-1, 1:-1] - g[:-2, 1:-1] - g[2:, 1:-1] - g[1:-1, :-2] - g[1:-1, 2:]).var())

COVER = ("yunet-2026may.onnx", "face-landmarks-v2.onnx", "face-blendshapes-v2.onnx", "selfie-segmenter.onnx", "birefnet-lite.onnx", "rvm-mobilenetv3.onnx")
PEOPLE = ("rvm-mobilenetv3.onnx", "yunet-2026may.onnx", "face-landmarks-v2.onnx")


@journey("a wide talking head reframed to 9:16 stays whole in the free middle of the frame all along, one undo brings the wide one back, and text over the face is looked for", limit=180, needs=FACES)
def reframe():
    from e2e.reframe import SAFE, faces
    with Person(models=FACES) as app:
        clip = clips(app.begin(MEDIA / "wide-head.mp4"))[0]["id"]
        now = dict(expected_epoch=app.epoch)
        app.edit({"type": "splitClip", "clipId": clip, "atUs": 7 * SECOND})
        app.key("Esc")
        app.click("ratio")
        app.click("place-9:16")
        app.click("layout-fill")
        app.sees("Reframed 2 clips", seconds=60)
        tall = app.until("the tall canvas", lambda s: s["snapshot"]["project"]["canvas"]["height"] == 1920)["snapshot"]["project"]
        assert [len(c["keyframes"]) // 2 for c in tall["tracks"][0]["clips"]] == [1, 0], "the picture does not follow the face once and hold still after the cut"
        outside = [(at, left, right) for at, left, right in faces(tall) if left < 0 or right > 1080 or not SAFE[0] < (left + right) / 2 < SAFE[1]]
        assert not outside, f"the face leaves the frame at {outside}"
        app.named("Done", "button")
        agree(app, app.export("tall.mp4"), 2 * SECOND, 5_500_000, 8 * SECOND, most=0.04)
        app.key("Ctrl+Z")
        app.until("the wide canvas", lambda s: s["snapshot"]["project"]["canvas"]["width"] == 1920 and not clips(s)[0]["keyframes"])
        app.key("Ctrl+Shift+Z")
        app.until("the tall canvas", lambda s: s["snapshot"]["project"]["canvas"]["width"] == 1080)
        follow = app.job(app.req("StartFollow", clip_id=clip, at_us=SECOND, region=[0.4, 0.2, 0.2, 0.3], **now))["output"]
        assert follow["clipId"] == clip and follow["foundUs"] > 0, follow
        assert "covered" in app.job(app.req("StartFaceCheck", **now))["output"]
        app.refuses("EPOCH_CHANGED", "StartReframe", width=1080, height=1920, clip_ids=None, expected_epoch="other")


@journey("the best frame for a cover is found, its person cut out, and the cover saved as a picture that is not written over", needs=COVER)
def cover():
    with Person(models=COVER) as app:
        app.begin(MEDIA / "talk.mp4")
        now, tall, out = dict(expected_epoch=app.epoch), dict(format="cover_9x16"), place() / "cover.png"
        app.refuses("THUMBNAIL_MISSING", "CoverView", width=360, refresh_mask=False, draft=None, **tall)
        app.refuses("Make the cover first", "StartCoverExport", path=str(out), replace_existing=False, **tall, **now)
        best = app.job(app.req("StartCoverPick", **tall, **now))["output"]["candidates"][0]
        assert best["face"] is not None
        assert app.job(app.req("StartCoverMask", time_us=SECOND, image=None, **now))["output"]["found"]
        app.refuses("past the end", "StartCoverMask", time_us=99 * SECOND, image=None, **now)
        draft = {**tall, "timeUs": 2 * SECOND}
        assert app.req("CoverView", width=360, refresh_mask=False, draft=draft, **tall)["picture"]["width"] == 360
        app.edit({"type": "setThumbnail", "thumbnail": draft})
        app.refuses(".png or .jpg", "StartCoverExport", path=str(out.with_suffix(".gif")), replace_existing=False, **tall, **now)
        app.job(app.req("StartCoverExport", path=str(out), replace_existing=False, **tall, **now))
        assert frame(out, 0).size == (1080, 1920)
        app.refuses("DESTINATION_EXISTS", "StartCoverExport", path=str(out), replace_existing=False, **tall, **now)
        app.req("CoverClose")


FACE, CORNERS, FLAG = (0.38, 0.28, 0.62, 0.46), (0.0, 0.0, 0.12, 0.12), (0.02, 0.02, 0.24, 0.2)


@journey("the room behind a person blurs while the face stays sharp, and a colour stands behind them in every frame, in the export as in the preview", limit=240, needs=PEOPLE)
def background():
    with Person(models=PEOPLE) as app:
        clip = clips(app.begin(MEDIA / "talking-head.mov"))[0]["id"]
        app.go(4 * SECOND)
        plain = app.picture()
        app.click(f"clip-{clip}")
        app.click("more")
        app.click("clip-background/fold")
        app.click("clip-behind/blur")
        app.job(f"matte:{app.project['assets'][0]['path']}")
        app.gone("Finding the person", key="inspector")
        blurred = app.until("the blur", lambda s: clips(s)[0]["content"].get("background") == {"type": "blur", "strength": 0.5}) and app.picture()
        assert detail(blurred, FLAG) < 0.4 * detail(plain, FLAG) and detail(blurred, FACE) > 0.75 * detail(plain, FACE)
        alike(blurred, frame(app.export("blur.mp4"), 4), "the export of the blur")
        app.edit({"type": "updateClip", "clipId": clip, "background": GREEN})
        file = app.export("green.mp4")
        for at in (0, 2, 4, 6, 7.9):
            shown = frame(file, at)
            assert green(shown, CORNERS) > 0.97 and green(shown, FACE) < 0.01, f"at {at} s green is {green(shown, CORNERS):.0%} of the room and {green(shown, FACE):.0%} of the face"
        alike(app.picture(), frame(file, 4), "the export of the colour")
        app.key("Ctrl+Z")
        app.until("the blur again", lambda s: clips(s)[0]["content"]["background"]["type"] == "blur")


@journey("an object painted over once is followed through the clip, also after it was hidden, and stays alone in the preview, the export and for an agent", limit=300, needs=OBJECT)
def cut_out():
    sideways, video = place() / "sideways.mov", place() / "phone.mov"
    ffmpeg("-t", "5", "-i", MEDIA / "talking-head.mov", "-an", "-vf", "drawbox=0:0:iw:ih:color=0x305070:t=fill:enable='between(t,3,4)',transpose=2", "-c:v", "libx265",
           "-preset", "veryfast", "-x265-params", "log-level=error:crf=18", "-tag:v", "hvc1", "-pix_fmt", "yuv420p", sideways)
    ffmpeg("-display_rotation:v:0", "-90", "-i", sideways, "-c", "copy", video)
    with models_served() as (url, _), Person(env={"NUZKY_MODEL_URL": url}) as app:
        clip = clips(app.begin(video))[0]["id"]
        app.go(SECOND)
        app.click(f"clip-{clip}")
        app.click("more")
        app.click("object/fold")
        app.sees("70 MB", key="object")
        app.click("get-object-model")
        app.shows("object-brush", 60)
        at = app.find("object-brush")
        app.ask("drag", x=at["x"] + at["width"] / 2, y=at["y"] + at["height"] * 0.35, dx=0, dy=at["height"] * 0.4)
        app.click("object-done")
        app.until("the cut out", lambda s: clips(s)[0]["content"].get("cutout", {}).get("type") == "object")
        app.sees("Not seen at", "00:03", key="object", seconds=200)
        app.edit({"type": "updateClip", "clipId": clip, "background": GREEN})
        file = app.export("kept.mp4")
        for us in (200_000, 2_600_000, 4_700_000):
            app.go(us)
            shown = app.picture()
            alike(shown, frame(file, us / SECOND), f"the export at {us / SECOND} s")
            assert green(shown, FACE) < 0.05 and green(shown, CORNERS) > 0.95, f"at {us / SECOND} s the object is not alone"
        app.saved()
        with Agent(app) as agent, agent.run("Cut the person out") as run:
            marked = agent.wait(agent.call("mark_object", run_id=run, clip_id=clip, at_us=SECOND, object=[[0.5, 0.35], [0.5, 0.6], [0.45, 0.75]], mode="remove"))
            assert marked["result"]["not_seen_us"], marked
        app.until("the agent's cut", lambda s: clips(s)[0]["content"]["cutout"].get("remove"))
        app.go(4_700_000)
        assert green(app.picture(), FACE) > 0.9


@journey("a small video is enhanced only where it shows, stops at once, looks sharper in the preview and the export, and its file stays as it was", limit=300, needs=ENHANCER)
def enhance():
    small = place() / "small.mp4"
    ffmpeg("-i", MEDIA / "wide-head.mp4", "-vf", "scale=640:360:flags=area", "-c:v", "libx264", "-crf", "24", "-pix_fmt", "yuv420p", small)
    original = small.read_bytes()
    with Person(models=ENHANCER) as app:
        clip = clips(app.begin(small))[0]["id"]
        app.edit({"type": "trimClip", "clipId": clip, "startUs": 0, "durationUs": 3 * SECOND, "sourceInUs": 0})
        app.edit({"type": "setCanvas", "width": 1920, "height": 1080, "fps": 30, "background": None, "backgroundBlur": None})
        app.go(1_500_000)
        plain, drawn = app.picture(), app.drawn(1_500_000, 1920)
        app.click(f"clip-{clip}")
        app.click("more")
        app.click("enhance/fold")
        app.sees("640 × 360 to 1280 × 720, takes about", key="enhance")
        app.click("enhance-on")
        app.sees("Stop", key="enhance")
        app.named("Stop", "button")
        app.until("the original", lambda s: not clips(s)[0]["content"].get("enhance"))
        app.click("enhance-on")
        app.sees("sharper", key="enhance", seconds=200)
        assert detail(app.picture()) > detail(plain) and detail(app.drawn(1_500_000, 1920)) > 1.15 * detail(drawn)
        alike(app.drawn(1_500_000, 1920), frame(app.export("out.mp4", resolution=1080, quality="high"), 1.5), "the export")
        assert small.read_bytes() == original
        app.saved()
        with Agent(app) as agent:
            look = agent.wait(agent.call("enhance_clip", clip_id=clip, compare_at_us=1_500_000))
            assert look["result"]["helps"], look
