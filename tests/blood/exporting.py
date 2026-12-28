"""Files written, and that they show and play what the preview does."""
import contextlib
import json
import os
import subprocess

from app import Failed, clips
from rig import ASK_FIRST, EXPORT, MEDIA, SAMPLE, SECOND, Person, agree, alike, frame, journey, place, probe, samples

TITLE = {"type": "addText", "startUs": 0, "text": "Morning RUN", "style": {"fontSize": 160, "color": "#ffe14d"}}


@journey("exports run one at a time, two timelines in one job, never over a file, and a stopped one leaves nothing behind")
def exports():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        out = place() / "out"
        out.mkdir()
        files = lambda *names, **options: [{"path": str(out / n), "options": {**EXPORT, **options}} for n in names]
        start = lambda files, epoch=app.epoch: dict(files=files, expected_epoch=epoch, **ASK_FIRST)
        id = app.req("StartExports", **start(files("a.mp4")))
        app.refuses("An export is already running", "StartExports", **start(files("b.mp4")))
        done = app.job(id)
        assert done["output"] == str(out / "a.mp4") and done["label"] == "Exporting a.mp4", done
        app.refuses("DESTINATION_EXISTS: a.mp4 already exists", "StartExports", **start(files("a.mp4")))
        app.refuses("Choose a timeline", "StartExports", **start([]))
        app.refuses("EPOCH_CHANGED", "StartExports", **start(files("c.mp4"), "other"))
        assert app.job(app.req("StartExports", **start(files("one.mp4", "two.mp4"))))["label"] == "Exporting 2 timelines"
        id = app.req("StartExports", **start(files("stopped.mp4", resolution=1080, quality="high")))
        app.event("Job", lambda j: j["id"] == id and j["progress"] > 0)
        app.req("CancelJob", id=id)
        app.job(id, ends="cancelled")
        assert sorted(p.name for p in out.iterdir()) == ["a.mp4", "one.mp4", "two.mp4"]
        seconds, streams = probe(out / "two.mp4")
        assert (streams["video"]["width"], streams["video"]["height"]) == (720, 1280) and abs(seconds - clips(app.state())[0]["durationUs"] / SECOND) < 0.1


@journey("quitting while an export runs asks first, and Quit leaves no unfinished file")
def quit_while_exporting():
    with Person() as app:
        out = place() / "out"
        out.mkdir()
        app.begin(MEDIA / "talk.mp4")

        id = app.req("StartExports", files=[{"path": str(out / "long.mp4"), "options": {**EXPORT, "resolution": 2160, "fps": 60, "quality": "high"}}], expected_epoch=app.epoch, **ASK_FIRST)
        app.event("Job", lambda j: j["id"] == id and j["progress"] > 0)
        assert list(out.iterdir()), "it writes nowhere"
        app.close()
        app.until("the projects", lambda s: s["page"] == "home")
        app.close()
        app.sees("An export is still running.")
        with contextlib.suppress(Failed):
            app.click("quitting/quit")
        assert app.ended() == 0 and not list(out.iterdir()), list(out.iterdir())


@journey("a recap shows the video before and after the cut, as long as it says")
def recap():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        app.edit({"type": "rippleDeleteRanges", "ranges": [{"startUs": a * SECOND, "endUs": b * SECOND} for a, b in ((2, 6), (8, 9))]})
        info = app.req("RecapInfo", run_id=None, expected_epoch=app.epoch)
        out = place() / "recap.mp4"
        make = dict(out=str(out), run_id=None, end_card=True, replace_existing=False, replace_credits=False, expected_epoch=app.epoch)
        app.job(app.req("StartRecap", **make))
        app.refuses("DESTINATION_EXISTS", "StartRecap", **make)
        assert abs(probe(out)[0] - info["durationUs"] / SECOND) < 0.2, info


@journey("the timeline goes to another editor as OpenTimelineIO, Final Cut and Premiere files, and never over one that is there")
def for_other_editors():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        app.go(3 * SECOND)
        app.key("S")
        app.until("the cut", lambda s: len(clips(s)) == 2)
        app.saved()
        for ending in ("otio", "fcpxml", "xml"):
            out = place() / f"cut.{ending}"
            to = dict(format=ending, path=str(out))
            plan = app.req("TimelineExportPlan", **to)
            assert not out.exists()
            write = dict(**to, replace_timeline=False, replace_captions=False, expected_epoch=app.epoch)
            assert app.req("ExportTimeline", **write) == plan and "talk.mp4" in out.read_text()
            app.refuses("OUTPUT_EXISTS", "ExportTimeline", **write)
            app.refuses("EPOCH_CHANGED", "ExportTimeline", **{**write, "replace_timeline": True, "expected_epoch": "other"})
        assert json.loads((place() / "cut.otio").read_text())["OTIO_SCHEMA"].startswith("Timeline")


@journey("a video with a title, a circle in its corner, a flip, a turn, adjusted colours, a crossfade and a new speed exports as the preview shows it", limit=180)
def like_the_preview():
    with Person() as app:
        app.begin(MEDIA / "close-head.mp4", MEDIA / "portrait.mp4", MEDIA / "wide.mp4")
        asset = {a["name"]: a["id"] for a in app.project["assets"]}
        for clip in app.clips("main")[1:]:
            app.edit({"type": "deleteClips", "clipIds": [clip["id"]]})
        app.edit({"type": "addClip", "assetId": asset["portrait.mp4"], "startUs": None, "trackId": "main"})
        head, portrait = (c["id"] for c in app.clips("main"))
        app.edit({"type": "trimClip", "clipId": head, "startUs": 0, "durationUs": 4 * SECOND, "sourceInUs": SECOND})
        app.edit({"type": "setTransition", "clipId": portrait, "transition": {"kind": "dissolve", "durationUs": SECOND}})
        app.edit({"type": "addClip", "assetId": asset["wide.mp4"], "startUs": SECOND, "trackId": None})
        wide = next(c["id"] for c in app.clips() if c["content"].get("assetId") == asset["wide.mp4"])
        plain = {"x": 0, "y": 0, "scale": 1, "rotation": 0, "opacity": 1}
        app.edit({"type": "updateClip", "clipId": wide, "transform": {**plain, "x": 250, "y": -500, "scale": 0.5, "crop": {"left": 0.21875, "right": 0.21875, "top": 0, "bottom": 0}},
                  "shape": {"radius": 1, "borderWidth": 8, "borderColor": "#ffffff", "shadow": 0.5}})
        app.edit({"type": "updateClip", "clipId": portrait, "speed": 1.5, "transform": {**plain, "rotation": 10, "scale": 1.2}, "flipHorizontal": True})
        app.edit({"type": "updateClip", "clipId": head, "adjust": {"exposure": 0.2, "contrast": 0.2, "saturation": -0.6}})
        app.edit(TITLE)
        end = max(c["startUs"] + c["durationUs"] for c in app.clips("main"))
        file = app.export("out.mp4", quality="high")
        assert abs(probe(file)[0] - end / SECOND) < 0.1
        agree(app, file, 500_000, 2_000_000, 3_500_000, 4_500_000, 6_000_000)


@journey("ProRes 4444 keeps the empty canvas see-through, and when the hardware encoder fails halfway the export finishes in software and says so")
def see_through():
    with Person(env={"NUZKY_BREAK_HARDWARE_ENCODER": "30"}) as app:
        clip = clips(app.begin(MEDIA / "talk.mp4"))[0]
        app.edit({"type": "updateClip", "clipId": clip["id"], "transform": {"x": 0, "y": 0, "scale": 0.6, "rotation": 0, "opacity": 1}})
        out = place() / "title.mov"
        done = app.job(app.req("StartExports", files=[{"path": str(out), "options": {**EXPORT, "codec": "prores_4444"}}], expected_epoch=app.epoch, **ASK_FIRST))
        _, streams = probe(out)
        assert (streams["video"]["codec_name"], streams["video"]["codec_tag_string"], streams["audio"]["codec_name"]) == ("prores", "ap4h", "pcm_s24le"), streams
        assert abs(int(streams["video"]["nb_frames"]) - clip["durationUs"] * 30 / SECOND) < 1
        alpha = subprocess.run(["ffmpeg", "-v", "error", "-i", out, "-vf", "alphaextract,format=gray", "-frames:v", "1", "-f", "rawvideo", "-"], capture_output=True).stdout
        assert alpha[0] == 0 and alpha[len(alpha) // 2 + 540] == 255
        assert "encoded in software" in (done["message"] or ""), done


@journey("HEVC and AV1 at a chosen bit rate, and a part of the timeline as a video and as the very samples of its sound")
def other_formats():
    import numpy as np
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        seconds = app.clips()[0]["durationUs"] / SECOND
        for codec in ("hevc", "av1"):
            file = app.export(f"{codec}.mp4", codec=codec, bitrate=4_000_000)
            took, streams = probe(file)
            rate = file.stat().st_size * 8 / took / 1e6
            assert streams["video"]["codec_name"] == codec and abs(took - seconds) < 0.1 and 2 < rate < 6, (codec, streams["video"]["codec_name"], rate)
        part = app.export("part.mp4", range={"startUs": 4_500_000, "endUs": 8 * SECOND})
        _, streams = probe(part)
        assert streams["video"]["nb_frames"] == "105" and abs(float(streams["audio"]["duration"]) - 3.5) < 0.03, streams
        for at in (0, 3.4):
            app.go(round((4.5 + at) * SECOND))
            alike(app.picture(), frame(part, at), f"the part at {at} s")
        whole, some = (samples(app.export(name, audioOnly=True, range=part)) for name, part in (("whole.wav", None), ("part.wav", {"startUs": 4_100_000, "endUs": 7_600_000})))
        assert len(some) == 168_000 and float(abs(some - whole[196_800:364_800]).max()) < 1e-4 and float(abs(some).max()) > 0.05, len(some)


@journey("an export into a folder that takes no files says so in plain words, leaves the finished file, and works once the folder does; the log names no folder")
def cannot_write():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        folder = place() / "Private Holiday"
        folder.mkdir()
        file = app.export("Private Holiday/reel.mp4")
        before = file.read_bytes()
        folder.chmod(0o500)
        again = dict(files=[{"path": str(file), "options": EXPORT}], expected_epoch=app.epoch, **{**ASK_FIRST, "replace_existing": True})
        app.refuses("NOT_WRITABLE", "StartExports", **again)
        folder.chmod(0o700)
        assert file.read_bytes() == before and [p.name for p in folder.iterdir()] == ["reel.mp4"]
        app.job(app.req("StartExports", **again))
        assert "Private Holiday" not in (app.data / "logs/nuzky.log").read_text()


@journey("copied texts pasted 10 s later look in the export as at their first place, and a cut and paste moves them as one step")
def paste_later():
    with Person() as app:
        app.begin(SAMPLE)
        app.edit({**TITLE, "startUs": SECOND})
        title = next(c for c in app.clips() if c["content"].get("text"))
        app.click(f"clip-{title['id']}")
        app.key("Ctrl+C")
        app.go(11 * SECOND)
        app.key("Ctrl+V")
        texts = lambda: sorted(c["startUs"] for c in app.clips() if c["content"].get("text"))
        app.until("the copy", lambda s: texts() == [SECOND, 11 * SECOND])
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: texts() == [SECOND])
        app.key("Ctrl+Shift+Z")
        app.until("the redo", lambda s: len(texts()) == 2)
        file = app.export("out.mp4", range={"startUs": 0, "endUs": 14 * SECOND})
        for at in (2, 12):
            app.go(at * SECOND)
            alike(app.picture(), frame(file, at), f"the export at {at} s")
        yellow = lambda image: sum(1 for r, g, b in image.resize((180, 101)).getdata() if r > 200 and g > 180 and b < 120)
        assert yellow(frame(file, 12)) > 50 and yellow(frame(file, 5)) < yellow(frame(file, 12)) / 4
