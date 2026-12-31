"""The preview: what it shows, how it plays, and its second window."""
import json
import os
import time

from app import clips
from rig import MEDIA, ROOT, SAMPLE, SECOND, Person, alike, ffmpeg, frame, journey, load, of_the_moment, place, probe


def add(app, *names):
    """Puts the media called `names` at the end of the main track, those that are not there yet."""
    for name in names:
        asset = next(a["id"] for a in app.state()["snapshot"]["project"]["assets"] if a["name"] == name)
        if not any(c["content"].get("assetId") == asset for c in app.clips()):
            app.edit({"type": "addClip", "assetId": asset, "startUs": None, "trackId": None})


@journey("a phone's sideways, uneven HEVC shows upright and at its own time in the preview and the export, as FFmpeg reads the file")
def phone_video():
    with Person() as app:
        for name, at in (("talking-head.mov", 3), ("phone_hevc_vfr.mov", 2), ("portrait.mp4", 4)):
            app.begin(MEDIA / name) if name == "talking-head.mov" else app.opens(MEDIA / name)
            canvas = app.state()["snapshot"]["project"]["canvas"]
            assert (canvas["height"] > canvas["width"]) == (name != "phone_hevc_vfr.mov"), (name, canvas)
            app.go(at * SECOND)
            shown = app.picture()
            alike(shown, frame(MEDIA / name, at), f"the preview of {name}")
            if name != "talking-head.mov":
                of_the_moment(shown, MEDIA / name, at, f"the preview of {name}")
            file = app.export(f"{name}.mp4", fps=canvas["fps"])
            alike(shown, frame(file, at), f"the export of {name}")
            assert abs(probe(file)[0] - app.clips()[0]["durationUs"] / SECOND) < 0.1


@journey("an iPhone's HEIC photo made of tiles shows whole and upright in the preview and the export")
def heic_photo():
    from e2e.heic import comparison, heic
    from PIL import Image
    files = []
    for name, columns, rows, width, height, turned, mirrored, hlg in (("IMG_4032.HEIC", 8, 6, 4032, 3024, 3, None, False), ("freeze.heic", 3, 4, 1080, 1920, 0, 1, True)):
        source = place() / f"{name}.png"
        ffmpeg("-f", "lavfi", "-i", f"testsrc2=size={width}x{height}:rate=1", "-vf", "drawbox=x=0:y=0:w=iw/3:h=ih/3:color=white:t=fill", "-frames:v", "1", source)
        heic(place() / name, source, columns, rows, width, height, turned, mirrored, hlg)
        ffmpeg("-i", place() / name, "-frames:v", "1", source)
        files.append((name, Image.open(source).convert("RGB"), hlg))

    def check(what, image, real, hlg, allowed=4):
        aspect, likeness, off = comparison(image, real)
        assert aspect < 0.02 and likeness >= 0.95 and (hlg or off < allowed), f"{what}: proportions {aspect:.1%} off, likeness {likeness:.3f}, colours {off:.1f} of 255 off"

    with Person() as app:
        app.begin(*[place() / name for name, _, _ in files])
        add(app, *[name for name, _, _ in files])
        assets = {a["name"]: a for a in app.state()["snapshot"]["project"]["assets"]}
        export = app.export("photos.mp4")
        for (name, real, hlg), clip in zip(files, app.clips("main")):
            assert assets[name]["kind"] == "image" and (assets[name]["width"], assets[name]["height"]) == real.size, assets[name]
            at = clip["startUs"] + SECOND
            app.go(at)
            check(f"the preview of {name}", app.picture(), real, hlg)
            check(f"the export of {name}", frame(export, at / SECOND), real, hlg)


@journey("a phone's HDR, HLG and PQ, shows as Apple's own conversion shows it, the same as the engine draws, without blown out walls and faces")
def hdr():
    import types
    from e2e.hdr import PATCHES, centre, hlg_to_pq, phone_clip
    folder, back = types.SimpleNamespace(work=place()), list(reversed(PATCHES))
    hlg = phone_clip(folder, "hlg", "arib-std-b67", list(PATCHES.values()))
    pq = phone_clip(folder, "pq", "smpte2084", [hlg_to_pq(PATCHES[name]) for name in back])
    apart = lambda a, b: max(abs(x - y) for name in PATCHES for x, y in zip(a[name], b[name]))
    with Person() as app:
        app.begin(hlg, pq)
        add(app, "hlg.mov", "pq.mov")
        app.go(SECOND)
        seen = {name: centre(app.picture(), i) for i, name in enumerate(PATCHES)}
        drawn = app.drawn(SECOND, 360)
        assert apart(seen, {name: centre(drawn, i) for i, name in enumerate(PATCHES)}) <= 8, seen
        assert abs(seen["grey 75 %"][1] - 155) <= 8 and max(seen["wall"]) < 235 and seen["grey 95 %"][1] - seen["grey 85 %"][1] > 20, seen
        assert max(seen["lit forehead"]) < 248 and seen["lit forehead"][0] - seen["lit cheek"][0] >= 4, seen
        app.go(3 * SECOND)
        other = {name: centre(app.picture(), i) for i, name in enumerate(back)}
        assert apart(seen, other) <= 12, (seen, other)


@journey("heavy phone video plays from a light copy made in the background, which Stop stops for good, while the export reads the original; old copies go", limit=300)
def preview_copies():
    from e2e.proxy import aged, phone_clip
    phone_clip(place() / "phone.mov", 3)
    phone_clip(place() / "long.mov", 6, loops=9)
    with Person() as app:
        app.begin(place() / "phone.mov")
        folder = app.home / "Library/Caches/nuzky/proxy"
        copy = lambda status: lambda s: any(j["id"].startswith("proxy:") and j["status"] == status for j in s["jobs"])
        copies = lambda: sorted(folder.glob("*.mp4"))
        app.until("the copy", copy("done"), 120)
        app.go(1500000)
        alike(app.picture(), app.drawn(1500000, 360), "the preview from the copy against the original")
        ffmpeg("-f", "lavfi", "-i", "color=magenta:s=192x108:r=30:d=4", "-c:v", "libx264", place() / "magenta.mp4")
        [own] = copies()
        os.replace(place() / "magenta.mp4", own)
        time.sleep(6)
        app.go(2 * SECOND)
        shown = app.picture()
        r, g, b = shown.getpixel((shown.width // 2, shown.height // 2))
        assert r > 200 and g < 60 and b > 200, "the preview does not read the copy"
        alike(frame(app.export("out.mp4"), 2), app.drawn(2 * SECOND, 720), "the export against the original")
        app.drop(place() / "long.mov")
        app.until("the next copy", copy("running"), 30)
        app.click("stop-work")
        app.until("the stop", copy("cancelled"), 5)
        assert len([p for p in folder.iterdir() if p.suffix != ".lock"]) == 1, list(folder.iterdir())
        add(app, "long.mov")
        time.sleep(3)
        assert not copy("running")(app.state()), "the next edit makes the stopped copy again"
        app.saved()
        forgotten, foreign = aged(folder / "9-9-0123456789abcdef.v2.mp4", 50), aged(folder / "holiday.mp4", 50)
        aged(own, 50)
        app.leave()
        app.again()
        end = time.monotonic() + 20
        while forgotten.exists():
            assert time.monotonic() < end, "a copy unused for 50 days stays"
            time.sleep(0.2)
        assert own.exists() and foreign.exists()
        app.leave()
        own.unlink()
        app.again()
        app.open(app.path)
        end = time.monotonic() + 100
        while not own.exists():
            assert time.monotonic() < end, "a copy that went is not made again"
            time.sleep(0.2)


@journey("a phone video in many pieces under an adjustment plays every frame once, at its time", alone=True)
def smooth_playback():
    talk = place() / "talk.mp4"
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=1080x1920:r=30", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "20", "-c:v", "libx264", "-g", "15",
           "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", talk)
    with Person() as app:
        app.begin(talk)
        app.edit({"type": "rippleDeleteRanges", "ranges": [{"startUs": 800_000 + k * 1_200_000, "endUs": 1_200_000 + k * 1_200_000} for k in range(16)], "keepTrackIds": None})
        app.edit({"type": "addAdjustment", "startUs": 0, "durationUs": 13_600_000, "adjust": {
            "exposure": 0.1, "tint": 0, "highlights": 0.4, "shadows": -0.15, "fade": 0, "brightness": 0, "contrast": 0.2, "saturation": 0.25, "temperature": -0.1, "vignette": 0.2}})
        assert len(app.clips("main")) == 17
        app.key("Space")
        first = app.until("playing", lambda s: s["playing"] and s["timeUs"] > SECOND)
        began = time.monotonic()
        time.sleep(10)
        last = app.state()
        took = time.monotonic() - began
        shown, passed = last["framesShown"] - first["framesShown"], (last["timeUs"] - first["timeUs"]) / SECOND
        assert abs(passed - took) < 0.1 and abs(shown - passed * 30) <= 3, f"{shown} frames and {passed:.2f} s in {took:.2f} s {load()}"


@journey("without a graphics card the preview says what to do, and once one opens the picture comes back without a restart and the export works")
def graphics_fallback():
    refused = place() / "refused"
    refused.write_text("99")
    with Person(env={"NUZKY_TEST_REFUSE_GPUS": str(refused)}) as app:
        app.begin(MEDIA / "portrait.mp4")
        app.sees("Update the graphics driver", "move the playhead")
        refused.write_text("0")
        app.key("Shift+→")
        app.gone("Update the graphics driver")
        alike(app.picture(), frame(MEDIA / "portrait.mp4", 1), "the picture once a card opened")
        alike(app.picture(), frame(app.export("out.mp4"), 1), "the export")


@journey("the preview is muted on this computer only, through a restart, is drawn in more pixels in full screen, and plays faster and backwards without changing the project")
def preview_only():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4")
        project = app.saved()
        app.key("M")
        app.sees("Unmute the preview", key=None)
        app.leave()
        app.again()
        app.reopen()
        app.sees("Unmute the preview")
        app.key("M")
        small = app.until("the frame", lambda s: s.get("frame"))["frame"]["height"]
        app.key("F")
        app.until("the frame of the full screen", lambda s: s.get("frame", {}).get("height", 0) > small * 1.4)
        app.key("Esc")
        app.until("the frame of the editor", lambda s: s.get("frame", {}).get("height") == small)

        def speed(low, high):
            time.sleep(0.7)
            now = app.pace(1)
            assert low < now < high, f"it plays at {now:.2f}, not {low} to {high}"

        app.key("L")
        speed(0.9, 1.1)
        app.key("L")
        speed(1.35, 1.65)
        app.key("K")
        app.until("the stop", lambda s: not s["playing"])
        app.go(5 * SECOND)
        app.key("J")
        speed(-1.1, -0.9)
        app.key("K")
        assert app.saved() == project and not app.state()["snapshot"]["canUndo"]


@journey("the preview in a window of its own shows the same frame, plays by its own keys, and closes without leaving the editor")
def preview_window():
    with Person() as app:
        app.begin(SAMPLE)
        app.go(4 * SECOND)
        app.key("Shift+F")
        app.until("the window", lambda s: s["previewWindow"])
        app.ask("wait", ms=500)
        alike(app.picture(), app.picture("preview"), "the second window against the editor")
        app.ask("key", chord="Space", window="preview")
        app.until("playing", lambda s: s["playing"] and s["timeUs"] > 4 * SECOND)
        app.ask("key", chord="Space", window="preview")
        app.until("the pause", lambda s: not s["playing"])
        alike(app.picture(), app.picture("preview"), "the second window after playing")
        app.ask("close", window="preview")
        assert app.until("one window", lambda s: not s["previewWindow"])["page"] == "editor"


@journey("a media item plays in the preview in place of the timeline")
def media_preview():
    with Person() as app:
        app.begin(MEDIA / "talk.mp4", MEDIA / "wide-head.mp4")
        now = lambda **so: app.event("Transport", lambda v: v["of"].endswith("Item") and all(v[k] == want for k, want in so.items()))
        app.refuses("Unknown asset", "SourcePreviewOpen", asset_id="none")
        first, second = (a["id"] for a in app.project["assets"][:2])
        assert app.req("SourcePreviewOpen", asset_id=first)["height"] == 1920
        app.req("SourcePreviewResize", width=270, height=480)
        app.req("SourcePreviewSeek", t_us=2 * SECOND)
        now(tUs=2 * SECOND)
        app.req("SourcePreviewPlay")
        now(playing=True)
        time.sleep(1)
        app.req("SourcePreviewPause")
        app.event("Transport", lambda v: v["of"].endswith("Item") and not v["playing"] and v["tUs"] > 2200000)
        assert app.req("SourcePreviewOpen", asset_id=second)["width"] == 1920
        app.req("SourcePreviewClose")


@journey("a folder renamed while the project was closed leaves its media missing; one file found brings the rest back as one step, and the export as it was")
def relink():
    trip, times = place() / "Trip", (1.5, 4.0, 6.0)
    (trip / "day 2").mkdir(parents=True)
    for name, colour in (("a.mp4", "red"), ("b.mp4", "green"), ("day 2/c.mp4", "blue")):
        ffmpeg("-f", "lavfi", "-i", f"color=c={colour}:s=640x360:r=30:d=3", "-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-shortest", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", trip / name)
    ffmpeg("-f", "lavfi", "-i", "color=red:s=640x360:r=30:d=1", "-f", "lavfi", "-i", "sine=duration=1", "-shortest", place() / "short.mp4")

    def colour(image):
        channels = image.getpixel((image.width // 2, image.height // 2))
        strong = [name for name, value in zip(("red", "green", "blue"), channels) if value > 100]
        return strong[0] if len(strong) == 1 else "none"

    with Person() as app:
        app.begin(trip / "a.mp4", trip / "b.mp4", trip / "day 2/c.mp4")
        add(app, "a.mp4", "b.mp4", "c.mp4")
        green = app.clips("main")[1]
        app.edit({"type": "trimClip", "clipId": green["id"], "startUs": green["startUs"], "durationUs": 2 * SECOND, "sourceInUs": 500_000})
        cut = app.saved()["tracks"]
        shown = lambda file: [colour(frame(file, t)) for t in times]
        before = shown(app.export("before.mp4"))
        assert before == ["red", "green", "blue"], before
        app.leave()
        trip.rename(place() / "Trip 2024")
        app.again()
        app.open(app.path)
        missing = lambda count: app.until(f"{count} missing files", lambda s: s["page"] == "editor" and len(s["snapshot"]["missing"]) == count)
        s = missing(3)
        app.epoch = s["snapshot"]["sessionEpoch"]
        app.sees("Relink a.mp4", "Relink b.mp4", "Relink c.mp4")
        first = next(a["id"] for a in s["snapshot"]["project"]["assets"] if a["name"] == "a.mp4")
        app.refuses("short.mp4 is 1.0 s and the clips of a.mp4 need 3.0 s", "RelinkMedia", asset_id=first, path=str(place() / "short.mp4"), expected_epoch=app.epoch)
        app.req("RelinkMedia", asset_id=first, path=str(place() / "Trip 2024/a.mp4"), expected_epoch=app.epoch)
        missing(0)
        saved = app.saved()
        assert saved["tracks"] == cut and all("Trip 2024" in a["path"] for a in saved["assets"])
        app.go(6 * SECOND)
        assert colour(app.picture()) == "blue"
        assert shown(app.export("after.mp4")) == before
        app.key("Ctrl+Z")
        missing(3)
        app.key("Ctrl+Shift+Z")
        missing(0)


@journey("ten minutes of a phone's talk in hundreds of pieces, with captions, pictures over it and a song, opens, seeks, scrubs, plays in real time and exports", limit=900, alone=True)
def long_project():
    """Says how long each took; the limits are what nobody would wait for, on a busy computer too."""
    minutes, took = 10, {}
    stored, talk, photo = place() / "stored.mov", place() / "talk.mov", place() / "photo.png"
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=30", "-vf", "noise=alls=10:allf=t", "-c:v", "libx265", "-preset", "ultrafast", "-b:v", "8M", "-x265-params", "log-level=error:keyint=60",
           "-tag:v", "hvc1", "-pix_fmt", "yuv420p", stored)
    ffmpeg("-stream_loop", minutes * 2 - 1, "-display_rotation", "-90", "-i", stored, "-stream_loop", minutes * 60 // 12, "-i", MEDIA / "speech.wav", "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac", "-ar", "48000",
           "-t", minutes * 60, talk)
    stored.unlink()
    ffmpeg("-f", "lavfi", "-i", "testsrc2=s=1080x1350,hue=h=40", "-frames:v", "1", photo)
    with Person() as app:
        app.begin(talk, photo, ROOT / "assets/sounds/dancing.ogg")
        asset = {a["name"]: a["id"] for a in app.project["assets"]}
        extra = [c["id"] for c in app.clips() if c["content"].get("assetId") != asset["talk.mov"]]
        if extra:
            app.edit({"type": "deleteClips", "clipIds": extra})
        pieces = 300
        app.edit({"type": "rippleDeleteRanges", "keepTrackIds": None, "ranges": [{"startUs": 1_600_000 + k * 2 * SECOND, "endUs": 2 * SECOND + k * 2 * SECOND} for k in range(pieces - 1)]})
        length = max(c["startUs"] + c["durationUs"] for c in app.clips("main"))
        app.edit({"type": "addCaptions", "style": {"fontSize": 72.0, "color": "#ffffff"}, "segments": [{"startUs": k * SECOND, "endUs": (k + 1) * SECOND, "text": f"Caption {k}"} for k in range(length // SECOND)]},
                 {"type": "addClip", "assetId": asset["dancing.ogg"], "startUs": 0, "trackId": None},
                 *[{"type": "addOverlay", "assetId": asset["photo.png"], "startUs": length * k // 12, "durationUs": 4 * SECOND} for k in range(12)])
        assert len(app.clips()) > 750, len(app.clips())
        app.until("the copy for the preview", lambda s: not any(j["status"] == "running" for j in s["jobs"]), 400)

        def timed(what, most, ready, *does):
            began = time.monotonic()
            for do in does:
                do()
            app.until(what, ready, 60)
            took[what] = round(time.monotonic() - began, 2)
            assert took[what] < most, f"{took} {load()}"

        app.leave()
        app.again()
        timed("opening", 8, lambda s: s["page"] == "editor" and s["snapshot"]["path"] == str(app.path) and s.get("frame"), lambda: app.open(app.path))
        app.reopen()
        ruler = app.find("ruler")
        for k, share in enumerate((0.2, 0.8, 0.5)):
            before = app.state()["timeUs"]
            timed(f"seek {k + 1}", 3, lambda s: s["timeUs"] != before and s.get("frame", {}).get("timeUs") == s["timeUs"], lambda: app.ask("click", x=ruler["x"] + ruler["width"] * share, y=ruler["y"] + ruler["height"] / 2))
        count = len(app.clips("main"))
        timed("a cut", 3, lambda s: len(app.clips("main")) == count + 1, lambda: app.key("S"))
        timed("its undo", 3, lambda s: len(app.clips("main")) == count, lambda: app.key("Ctrl+Z"))
        app.key("Space")
        app.until("playing", lambda s: s["playing"])
        shown = app.state()["framesShown"]
        began = time.monotonic()
        speed = app.pace(8)
        rate = (app.state()["framesShown"] - shown) / (time.monotonic() - began)
        took["frames a second"] = round(rate, 1)
        assert 0.95 < speed < 1.05 and rate > 24, f"it plays at {speed:.3f} of real time, {took} {load()}"
        app.key("Space")
        began = time.monotonic()
        file = app.export("long.mp4")
        took["export"] = round(time.monotonic() - began)
        assert abs(probe(file)[0] - length / SECOND) < 0.2
        return ", ".join(f"{what} {value} s" if what != "frames a second" else f"{value} frames a second" for what, value in took.items())
