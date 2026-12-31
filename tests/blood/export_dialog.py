"""The Export dialog used by hand: what is chosen in it is what its files hold."""
import json
import re
import subprocess
import time

from app import Failed, clips
from panel import Panel
from rig import MEDIA, ROOT, SECOND, SPEECH, Agent, Person, alike, changed, ffmpeg, frame, journey, place, probe, samples
from seeing import COVER
from talking import CZECH, generate

TITLE = {"type": "addText", "startUs": 0, "text": "PART", "style": {"fontSize": 200, "color": "#ffffff"}}


class Exporter(Person):
    """Somebody at the Export dialog. The system's dialogs for files answer the path given to `answers`."""

    def __init__(self, models=(), env=None):
        self.picked = place() / "picked.txt"
        super().__init__(models, {"NUZKY_TEST_PICK": str(self.picked), **(env or {})})
        self.movies = self.home / "Movies"
        self.movies.mkdir(parents=True)

    def answers(self, path):
        self.picked.write_text(f"{path}\n")

    def dialog(self, side=None):
        """Opens the dialog and waits until it has looked for a file in the way, whose notice moves the rows under it."""
        self.key("Ctrl+E")
        self.shows("export-dialog")
        self.ask("wait", ms=400)
        if side:
            self.click(f"what/{side}")

    def leave_dialog(self):
        self.key("Esc")
        self.closed()

    def closed(self):
        self.ask("wait", ms=20_000, key="export-dialog", gone=True)

    def says(self, *words):
        return self.sees(*words, key="export-dialog")

    def menu(self, key, item):
        self.click(key)
        self.named(item, "menu_item")

    def off(self, key):
        return self.find(key)["off"]

    def is_on(self, *keys):
        return all(self.find(k)["on"] for k in keys)

    def call_it(self, name, folder=None):
        """Chooses the folder and types the name, and waits until the dialog has looked at what is there."""
        if folder:
            self.answers(folder)
            self.click("change-folder")
        self.fill("export-file-name", name, enter=False)
        self.ask("wait", ms=400)

    def part(self, start, end):
        self.click("export-range/part")
        self.fill("part-start", start)
        self.fill("part-end", end)

    def begun(self, act=None):
        """The id of the export that Export, or another `act`, starts."""
        self.seen += self.ask("events")
        before = {e["value"]["id"] for e in self.seen if e["event"] == "Job"}
        act() if act else self.click("export-start")
        return self.event("Job", lambda j: j["id"].startswith(("export:", "cover-export:")) and j["id"] not in before, 60)["id"]

    def exported(self, act=None):
        """Exports, after which the dialog has closed, and answers the finished job."""
        id = self.begun(act)
        self.closed()
        return self.job(id)


def inside(folder):
    """What is in a folder, without what an export that could not take its file along left when the folder was locked."""
    return sorted(p.name for p in folder.iterdir() if not p.name.startswith(".nuzky-part-"))


def loud(path):
    """The loudness of a file as a whole, in LUFS."""
    said = subprocess.run(["ffmpeg", "-nostats", "-i", path, "-af", "ebur128", "-f", "null", "-"], capture_output=True, text=True, check=True).stderr
    return float(re.findall(r"I:\s+(-?[\d.]+) LUFS", said)[-1])


@journey("Export in the top bar writes the file its dialog names, by a preset too; a file already there stays until replacing it is ticked, and Cancel under the capsule leaves nothing")
def export_by_hand():
    with Exporter() as app:
        app.begin(MEDIA / "talk.mp4")
        first = app.movies / "First.mp4"
        app.click("export")
        assert app.find("export-file-name")["value"] == app.project["name"]
        app.key("Ctrl+A")
        app.type("First")
        id = app.begun(lambda: app.key("Enter"))
        app.closed()
        app.click("export-capsule")
        app.sees("First.mp4", "1080p", key="export-popover")
        app.job(id)
        app.sees("Export finished")
        app.click("last-open")
        assert str(first) in (app.folder / "opened.txt").read_text()
        app.refuses("only the files it exported", "OpenExport", path=str(app.path))
        app.key("Esc")
        seconds, streams = probe(first)
        assert (streams["video"]["codec_name"], streams["video"]["width"], streams["video"]["height"], streams["audio"]["codec_name"]) == ("h264", 1080, 1920, "aac"), streams
        assert abs(seconds - clips(app.state())[0]["durationUs"] / SECOND) < 0.1

        app.edit({"type": "setCanvas", "width": 1920, "height": 1080})
        before = first.read_bytes()
        app.dialog()
        app.call_it("First")
        app.says("First.mp4 is already in Movies")
        app.key("Enter")
        assert app.off("export-start") and first.read_bytes() == before
        app.menu("export-preset", "YouTube 1080p")
        app.click("export-rate/25")
        app.click("replace-existing")
        app.exported()
        _, streams = probe(first)
        assert (streams["video"]["width"], streams["video"]["height"], streams["video"]["r_frame_rate"]) == (1920, 1080, "25/1"), streams
        assert abs(loud(first) + 14) < 1.5, loud(first)
        alike(frame(first, 5), app.drawn(5 * SECOND), "the export over the first one")

        app.dialog()
        app.click("export-resolution/2160")
        app.click("export-rate/60")
        app.call_it("Long")
        id = app.begun()
        app.key("Ctrl+E")
        app.shows("export-popover")
        app.click(f"cancel-{id}")
        app.job(id, ends="cancelled")
        app.shows("export")
        assert inside(app.movies) == ["First.mp4"], inside(app.movies)


@journey("the quality chip says what the export starts from: the last one's size on a new project, then what is chosen in it, which the file has")
def quality_chosen():
    with Exporter() as app:
        app.begin(MEDIA / "talk.mp4")
        app.dialog()
        app.click("export-resolution/720")
        app.part("0", "1")
        app.call_it("small")
        app.exported()
        app.opens(MEDIA / "portrait.mp4")
        assert app.find("quality")["name"] == "Quality: HD, 30 fps"
        app.dialog()
        assert app.is_on("export-resolution/720", "export-rate/30")
        app.leave_dialog()
        app.click("quality")
        app.click("quality-size/1080")
        app.click("quality-rate/60")
        about = app.text("about").replace("about", "").strip()
        app.key("Esc")
        app.dialog()
        assert app.is_on("export-resolution/1080", "export-rate/60") and f"About {about}" in app.text("export-size"), (about, app.text("export-size"))
        app.leave_dialog()
        app.click("quality")
        app.click("quality-size/720")
        app.key("Esc")
        app.dialog()
        assert app.is_on("export-resolution/720", "export-rate/60")
        app.call_it("chosen")
        app.exported()
        _, streams = probe(app.movies / "chosen.mp4")
        video = streams["video"]
        assert (video["width"], video["height"], video["r_frame_rate"], video["nb_frames"]) == (720, 1280, "60/1", "360"), video


@journey("the format, the encoder and a bit rate typed under Advanced are those of the file: HEVC in software, AV1, and a see-through ProRes whose hardware encoder fails", limit=240)
def formats_by_hand():
    with Exporter(env={"NUZKY_BREAK_HARDWARE_ENCODER": "30"}) as app:
        clip = clips(app.begin(MEDIA / "talk.mp4"))[0]
        app.edit({"type": "updateClip", "clipId": clip["id"], "transform": {"x": 0, "y": 0, "scale": 0.6, "rotation": 0, "opacity": 1}})
        app.dialog()
        app.click("export-resolution/720")
        app.menu("export-format", "HEVC")
        app.click("export-advanced")
        app.click("export-encoder/software")
        app.click("export-bitrate/hand")
        app.fill("export-mbps", "4")
        app.says("About 8 MB")
        app.call_it("newer")
        done = app.exported()
        seconds, streams = probe(app.movies / "newer.mp4")
        rate = int(streams["video"]["bit_rate"]) / 1e6
        assert (streams["video"]["codec_name"], streams["video"]["codec_tag_string"]) == ("hevc", "hvc1") and 2.5 < rate < 5.5 and not done["message"], (streams["video"], done)

        app.dialog()
        assert "HEVC" in app.find("export-format")["name"] and app.is_on("export-bitrate/hand", "export-encoder/software")
        app.menu("export-format", "AV1")
        app.click("export-encoder/software")
        app.fill("export-mbps", "2")
        app.part("0", "4")
        app.call_it("newest")
        app.exported()
        seconds, streams = probe(app.movies / "newest.mp4")
        assert streams["video"]["codec_name"] == "av1" and abs(seconds - 4) < 0.1 and 1 < int(streams["video"]["bit_rate"]) / 1e6 < 3, streams["video"]

        app.dialog()
        app.menu("export-format", "ProRes 4444")
        app.says("See-through wherever no clip covers the canvas.")
        app.click("export-encoder/hardware")
        app.part("0", "3")
        app.call_it("title")
        done = app.exported()
        app.sees("encoded in software")
        out = app.movies / "title.mov"
        _, streams = probe(out)
        assert (streams["video"]["codec_name"], streams["video"]["codec_tag_string"], streams["audio"]["codec_name"], streams["video"]["nb_frames"]) == ("prores", "ap4h", "pcm_s24le", "90"), streams
        alpha = subprocess.run(["ffmpeg", "-v", "error", "-i", out, "-vf", "alphaextract,format=gray", "-frames:v", "1", "-f", "rawvideo", "-"], capture_output=True).stdout
        assert alpha[0] == 0 and alpha[len(alpha) // 2 + 360] == 255 and "encoded in software" in done["message"], done

        app.dialog()
        app.menu("export-preset", "Reels & TikTok")
        assert "H.264" in app.find("export-format")["name"]


@journey("HDR is offered once a clip was filmed in it, and its file is ten-bit HLG with the light the phone recorded")
def hdr_by_hand():
    import types
    from e2e.hdr import PATCHES, centre, phone_clip
    from PIL import Image
    phone = phone_clip(types.SimpleNamespace(work=place()), "hlg", "arib-std-b67", list(PATCHES.values()))
    with Exporter() as app:
        app.begin(MEDIA / "portrait.mp4")
        app.dialog()
        app.click("export-format")
        hdr = lambda: app.ask("find", name="HEVC HDR", role="menu_item")
        assert "HDR" in hdr()["off"], hdr()
        app.key("Esc")
        app.leave_dialog()
        app.opens(phone)
        app.dialog()
        app.menu("export-format", "HEVC HDR")
        app.says("HLG, as iPhones record")
        app.call_it("light")
        app.exported()
        video = probe(app.movies / "light.mp4")[1]["video"]
        assert [video.get(k) for k in ("codec_name", "pix_fmt", "color_transfer", "color_primaries", "color_space")] == ["hevc", "yuv420p10le", "arib-std-b67", "bt2020", "bt2020nc"], video
        ffmpeg("-ss", "1", "-i", app.movies / "light.mp4", "-vf", "scale=in_color_matrix=bt2020:in_range=tv,format=rgb24", "-frames:v", "1", place() / "light.png")
        shown = Image.open(place() / "light.png").convert("RGB")
        off = {name: max(abs(a / 255 - b) for a, b in zip(centre(shown, i), PATCHES[name])) for i, name in enumerate(PATCHES)}
        assert max(off.values()) < 0.03, off


@journey("a part with typed times is that part, its cut, title and music included, as a video and as the very samples of its sound, in every sound format", limit=240)
def part_by_hand():
    with Exporter() as app:
        app.begin(MEDIA / "talk.mp4", MEDIA / "portrait.mp4", MEDIA / "music.mp3")
        asset = {a["name"]: a["id"] for a in app.project["assets"]}
        app.edit({"type": "deleteClips", "clipIds": [c["id"] for c in app.clips() if c["content"]["assetId"] != asset["talk.mp4"]]})
        app.edit({"type": "addClip", "assetId": asset["portrait.mp4"], "startUs": None, "trackId": "main"})
        app.edit({"type": "rippleDeleteRanges", "ranges": [{"startUs": 3 * SECOND, "endUs": 4_500_000}]})
        length = sum(c["durationUs"] for c in app.clips("main"))
        app.edit({**TITLE, "startUs": 12 * SECOND})
        title = next(c for c in app.clips() if c["content"].get("text"))
        app.edit({"type": "trimClip", "clipId": title["id"], "startUs": 12 * SECOND, "durationUs": 4 * SECOND, "sourceInUs": None})
        app.edit({"type": "addClip", "assetId": asset["music.mp3"], "startUs": 0, "trackId": None})
        song = next(c for c in app.clips() if c["content"].get("assetId") == asset["music.mp3"])
        app.edit({"type": "trimClip", "clipId": song["id"], "startUs": 0, "durationUs": length, "sourceInUs": None})
        assert 12 * SECOND < app.clips("main")[-1]["startUs"] < 15 * SECOND

        app.go(4 * SECOND)
        app.key("Esc")
        app.dialog()
        app.click("export-range/part")
        times = lambda: (app.find("part-start")["value"], app.find("part-end")["value"])
        assert times() == ("0:04.00", "0:14.00"), times()
        app.fill("part-end", "0:15")
        app.fill("part-start", "11.5")
        assert times() == ("0:11.50", "0:15.00") and app.find("export-file-name")["value"].endswith("0m11s-0m15s"), times()
        app.says("3.5 s video")
        app.call_it("part")
        app.exported()
        part = app.movies / "part.mp4"
        _, streams = probe(part)
        assert streams["video"]["nb_frames"] == "105" and streams["video"]["r_frame_rate"] == "30/1" and abs(float(streams["audio"]["duration"]) - 3.5) < 0.03, streams
        for at in (0, 104):
            alike(frame(part, at / 30), app.drawn(11_500_000 + at * SECOND // 30), f"frame {at} of the part")

        app.dialog("audio")
        assert app.is_on("export-range/whole")
        app.call_it("whole")
        app.exported()
        app.dialog("audio")
        app.part("4.1", "7.6")
        app.call_it("some")
        app.exported()
        whole, some = samples(app.movies / "whole.wav"), samples(app.movies / "some.wav")
        assert len(some) == 168_000 and float(abs(some - whole[196_800:364_800]).max()) < 1e-4 and float(abs(some).max()) > 0.05, len(some)
        for kind, codec in (("flac", "flac"), ("m4a", "aac"), ("mp3", "mp3")):
            app.dialog("audio")
            app.click(f"export-audio-format/{kind}")
            app.click("export-loudness/podcast")
            app.call_it("said")
            app.exported()
            file = app.movies / f"said.{kind}"
            seconds, streams = probe(file)
            assert list(streams) == ["audio"] and streams["audio"]["codec_name"] == codec and abs(seconds - length / SECOND) < 0.1 and abs(loud(file) + 16) < 1.5, (streams, loud(file))

        app.click(f"clip-{title['id']}")
        app.dialog()
        app.click("export-range/part")
        assert times() == ("0:12.00", "0:16.00"), times()


class Captioner(Panel, Exporter):
    """Somebody at the Export dialog whose agent answers."""


def text_tracks(app):
    return [t for t in app.saved()["tracks"] if t["kind"] == "text"]


@journey("captions alone go to the file chosen, two languages to a file each, also one hidden from the picture; the video, they and the cover share a folder, and files there wait for Replace", limit=300, needs=CZECH)
def captions_by_hand():
    from e2e.export_srt import cues, expected, ffmpeg_cues
    with Captioner(models=CZECH) as app:
        app.begin(MEDIA / "czech-talk.mp4")
        app.key("Ctrl+J")
        app.gone("Message to Claude Code")
        folder = place() / "exports"
        folder.mkdir()
        said = generate(app, "Outline")
        app.dialog()
        app.click("export-srt")
        app.answers(folder / "Morning.srt")
        app.click("export-srt-only")
        app.says("Saved to", "Morning.srt")
        assert inside(folder) == ["Morning.srt"], inside(folder)
        czech = text_tracks(app)[0]
        assert cues((folder / "Morning.srt").read_text()) == expected(czech) == ffmpeg_cues(folder / "Morning.srt")
        app.click("export-done")
        app.closed()

        app.click("translate-captions")
        app.until("the English captions", lambda s: len([t for t in s["snapshot"]["project"]["tracks"] if t["kind"] == "text"]) == 2, 120)
        app.quiet()
        app.key("Ctrl+J")
        app.click(f"hide-{czech['id']}")
        app.dialog()
        assert app.is_on("export-srt")
        app.call_it("Morning")
        app.says("Morning.cs.srt", "Morning.en.srt", "exports")
        app.exported()
        english = next(t for t in text_tracks(app) if t["id"] != czech["id"])
        tongues = {folder / "Morning.cs.srt": expected(czech), folder / "Morning.en.srt": expected(english)}
        assert inside(folder) == ["Morning.cs.srt", "Morning.en.srt", "Morning.mp4", "Morning.srt"], inside(folder)
        assert len(said) == len(expected(czech)) and all(cues(f.read_text()) == lines for f, lines in tongues.items())

        (folder / "Morning.cs.srt").write_text("my own notes")
        app.dialog()
        app.click("export-srt-only")
        app.says("Morning.cs.srt and Morning.en.srt already exist. Replace them?")
        assert (folder / "Morning.cs.srt").read_text() == "my own notes"
        app.click("export-replace")
        app.says("Saved to")
        assert all(cues(f.read_text()) == lines for f, lines in tongues.items())
        app.click("export-done")
        app.closed()

        app.click("cover-tile")
        app.shows("cover-stage")
        app.dialog()
        app.says("Export cover", "exports")
        app.call_it("Morning cover")
        app.exported()
        assert "Morning cover.png" in inside(folder) and not inside(app.movies), (inside(folder), inside(app.movies))


@journey("the chapters an agent proposed go beside the video as the list YouTube takes, timed on the file, and only with the whole video", limit=300, needs=SPEECH)
def chapters_by_hand():
    with Exporter(models=SPEECH) as app:
        app.begin(MEDIA / "talk.mp4", MEDIA / "reel-1.mp4")
        app.hear()
        with Agent(app) as agent:
            said = agent.call("get_transcript", detail="sentences")
            words = app.req("TranscriptView", level=3, speed=None)["words"]
            starts = [next(i for i, w in enumerate(words) if w["startUs"] >= at * SECOND) for at in (0, 11, 22)]
            with agent.run("Chapters") as run:
                listed = agent.call("propose_chapters", run_id=run, transcript_key=said["transcript_key"], chapters=[{"from": n, "title": t} for n, t in zip(starts, ("Hello", "The middle", "The end"))])
        app.dialog()
        app.click("export-chapters")
        app.click("export-resolution/720")
        app.call_it("Talk")
        app.exported()
        written = (app.movies / "Talk.chapters.txt").read_text().strip()
        assert written == listed["text"].strip() and written.startswith("00:00 Hello\n") and len(written.splitlines()) == 3, (written, listed)
        app.dialog()
        app.click("export-range/part")
        assert "whole video" in app.off("export-chapters") and "whole video" in app.off("export-srt")


@journey("two timelines ticked in the dialog go out as one job, each as it is on its tab, to files named after them", limit=180)
def timelines_by_hand():
    with Exporter() as app:
        app.begin(MEDIA / "wide.mp4", MEDIA / "portrait.mp4")
        app.click("new-timeline")
        app.named("Duplicate in 9:16")
        s = app.until("the copy", lambda s: len(s["snapshot"]["timelines"]) == 2 and s["snapshot"]["project"]["canvas"]["height"] == 1920)
        copy = next(t for t in s["snapshot"]["timelines"] if t["open"])
        app.pick(app.clips("main")[0]["id"])
        app.key("Delete")
        app.until("the cut", lambda s: len(clips(s)) == 1)
        app.dialog()
        app.click("timeline-timeline-1")
        app.says("Saves 2 files, each named after its timeline")
        app.call_it("Trip", place())
        job = app.exported()
        assert job["label"] == "Exporting 2 timelines"
        for tab, name, size in (("timeline-1", "Timeline 1", (1920, 1080)), (copy["id"], copy["name"], (1080, 1920))):
            app.click(f"tab-{tab}")
            s = app.until("the tab", lambda s: s["snapshot"]["project"]["canvas"]["width"] == size[0])
            file = place() / f"Trip - {name}.mp4"
            seconds, streams = probe(file)
            assert (streams["video"]["width"], streams["video"]["height"]) == size and abs(seconds - sum(c["durationUs"] for c in clips(s)) / SECOND) < 0.1, (seconds, streams["video"])
            alike(frame(file, 1), app.drawn(SECOND), f"the file of {name}")
        app.dialog()
        app.click("timeline-timeline-1")
        app.click(f"timeline-{copy['id']}")
        app.says("Saves 1 file, named after its timeline")


class Later(Exporter):
    """Somebody whose exports fail, with other projects to open meanwhile."""

    def project_of(self, name, *media):
        """A project of `media` called `name`; answers its file."""
        (self.begin if not hasattr(self, "path") else self.opens)(*media)
        self.edit({"type": "renameProject", "name": name})
        self.saved()
        return self.path

    def show(self, path):
        self.open(path)
        self.at_work(self.until("the project", lambda s: s["page"] == "editor" and s["snapshot"] and s["snapshot"]["path"] == str(path)))

    def fails(self, folder, act):
        """Has the folder take no more files once the export that `act` starts writes there."""
        there = len(list(folder.iterdir()))
        id = self.begun(act)
        self.closed()
        end = time.monotonic() + 20
        while len(list(folder.iterdir())) <= there:
            assert time.monotonic() < end, "the export writes nothing"
            time.sleep(0.01)
        folder.chmod(0o500)
        self.job(id, ends="failed")
        folder.chmod(0o700)

    def way(self):
        """What the button of the dialog that starts an export says."""
        return self.find("export-start")["name"]

    def tries_again(self):
        assert self.way() == "Retry", self.way()
        return self.exported()


@journey("a failed export says why and is tried again only from its own project and timeline, part or whole; with another open the finished file stays, and an agent's export leaves no Retry", limit=240)
def retry_by_hand():
    with Later() as app:
        talk = app.project_of("Talk", MEDIA / "talk.mp4")
        other = app.project_of("Other", MEDIA / "portrait.mp4")
        app.show(talk)
        folder = place() / "single"
        folder.mkdir()
        file = folder / "talk.mp4"
        app.dialog()
        app.call_it("talk", folder)
        app.exported()
        before, length = file.read_bytes(), probe(file)[0]

        def over():
            app.dialog()
            app.call_it("talk")
            app.click("replace-existing")
            app.fails(folder, None)
            assert file.read_bytes() == before

        over()
        app.show(other)
        app.named("Details")
        app.says("Export failed", "Nuzky isn't allowed to save in that folder", "This was an export of “Talk”. Open that project to export it again.")
        assert app.way() == "Export" and not app.find("export-replace")
        app.show(talk)
        app.says("Export failed")
        app.tries_again()
        assert file.read_bytes() and abs(probe(file)[0] - length) < 0.05 and inside(folder) == ["talk.mp4"], inside(folder)

        before = file.read_bytes()
        app.click("new-timeline")
        app.named("Duplicate in 16:9")
        s = app.until("the copy", lambda s: len(s["snapshot"]["timelines"]) == 2 and s["snapshot"]["project"]["canvas"]["width"] == 1920)
        copy = next(t["id"] for t in s["snapshot"]["timelines"] if t["open"])
        app.click("tab-timeline-1")
        app.until("the first timeline", lambda s: s["snapshot"]["project"]["canvas"]["width"] == 1080)
        over()
        app.click(f"tab-{copy}")
        app.until("the copy", lambda s: s["snapshot"]["project"]["canvas"]["width"] == 1920)
        app.dialog()
        app.says("This was an export of the timeline “Timeline 1”.")
        assert app.way() == "Export" and file.read_bytes() == before
        app.leave_dialog()

        folder = place() / "part"
        folder.mkdir()
        app.dialog()
        app.click("export-range/part")
        app.call_it("part", folder)
        folder.chmod(0o500)
        app.click("export-start")
        app.says("Export failed")
        folder.chmod(0o700)
        app.show(other)
        assert app.find("export-dialog") and app.way() == "Export"
        app.show(talk)
        assert app.is_on("export-range/part")
        app.tries_again()
        assert abs(probe(folder / "part.mp4")[0] - 10) < 0.1

        with Agent(app) as agent:
            try:
                agent.call("export_video", path=str(file), resolution=720, fps=30)
                raise AssertionError("an agent's export went over a finished file")
            except Failed as why:
                assert "OUTPUT_EXISTS" in str(why), why
            folder = place() / "agent"
            folder.mkdir()
            agent.call("export_video", path=str(folder / "talk.mp4"), resolution=720, fps=30)
            app.show(other)
            end = time.monotonic() + 60
            while list(folder.iterdir()) and not (folder / "talk.mp4").exists():
                assert time.monotonic() < end, "the agent's export goes on with another project open"
                time.sleep(0.05)
            assert not inside(folder) or abs(probe(folder / "talk.mp4")[0] - length) < 0.05, inside(folder)
        app.dialog()
        assert app.way() == "Export" and not app.find("export-replace")


@journey("two timelines that failed together are tried again together from either of them, and not from a copy of their project", limit=240)
def retry_timelines():
    with Later() as app:
        talk = app.project_of("Talk", MEDIA / "talk.mp4")
        app.click("new-timeline")
        app.named("Duplicate in 16:9")
        s = app.until("the copy", lambda s: len(s["snapshot"]["timelines"]) == 2 and s["snapshot"]["project"]["canvas"]["width"] == 1920)
        copy = next(t["id"] for t in s["snapshot"]["timelines"] if t["open"])
        folder = place() / "several"
        folder.mkdir()
        app.dialog()
        app.click("timeline-timeline-1")
        app.click("export-resolution/720")
        app.call_it("Trip", folder)
        app.exported()
        before = {folder / name: (folder / name).read_bytes() for name in inside(folder)}
        assert len(before) == 2, before.keys()
        app.dialog()
        app.click("timeline-timeline-1")
        app.call_it("Trip")
        app.click("export-start")
        app.says("already exist. Replace them?")
        app.fails(folder, lambda: app.click("export-replace"))
        app.click("tab-timeline-1")
        app.until("the first timeline", lambda s: s["snapshot"]["project"]["canvas"]["width"] == 1080)
        app.dialog()
        assert app.way() == "Retry", app.way()
        app.show(app.req("DuplicateProject", path=str(talk)))
        app.edit({"type": "rippleDeleteRanges", "ranges": [{"startUs": SECOND, "endUs": 5 * SECOND}]})
        app.says("This was an export of “Talk”")
        assert app.way() == "Export" and {f: f.read_bytes() for f in before} == before
        app.show(talk)
        assert app.way() == "Retry" and app.is_on("timeline-timeline-1", f"timeline-{copy}")
        written = {f: f.stat().st_mtime_ns for f in before}
        app.click("export-start")
        app.says("already exist. Replace them?")
        app.exported(lambda: app.click("export-replace"))
        assert inside(folder) == sorted(f.name for f in before) and all(f.stat().st_mtime_ns > written[f] and abs(probe(f)[0] - 14.53) < 0.1 for f in before)


@journey("the cut goes to the file chosen in each editor's format with its captions beside it, over a file only when asked, and one that failed waits for its own project", limit=180)
def cut_by_hand():
    import xml.etree.ElementTree as xml
    with Later() as app:
        other = app.project_of("Other", MEDIA / "portrait.mp4")
        talk = app.project_of("Talk", MEDIA / "talk.mp4")
        app.go(3 * SECOND)
        app.key("S")
        app.until("the cut", lambda s: len(clips(s)) == 2)
        folder = place() / "cut"
        folder.mkdir()

        def to(kind, file):
            app.dialog("timeline")
            app.click(f"cut-editor/{kind}")
            app.answers(file)
            app.click("cut-export")

        def taken():
            app.says("Saved to")
            app.click("cut-done")
            app.closed()

        to("fcpxml", folder / "Talk.fcpxml")
        taken()
        clip = [c for c in xml.parse(folder / "Talk.fcpxml").getroot().iter() if c.tag in ("asset-clip", "clip")]
        assert len(clip) == 2 and "talk.mp4" in (folder / "Talk.fcpxml").read_text(), clip
        to("otio", folder / "Talk.otio")
        taken()
        track = json.loads((folder / "Talk.otio").read_text())["tracks"]["children"][0]["children"]
        lengths = [c["source_range"]["duration"]["value"] / c["source_range"]["duration"]["rate"] for c in track if c["OTIO_SCHEMA"].startswith("Clip")]
        assert [round(n, 1) for n in lengths] == [3.0, 11.5], lengths

        # A name typed without its ending is another file than the one the system's dialog asked about.
        (folder / "Talk.otio").write_text("finished")
        to("otio", folder / "Talk")
        app.says("Talk.otio already exists. Replace it?")
        assert (folder / "Talk.otio").read_text() == "finished"
        app.click("cut-replace")
        taken()
        assert json.loads((folder / "Talk.otio").read_text())["tracks"]

        (folder / "talk.xml").write_text("finished")
        folder.chmod(0o500)
        to("xml", folder / "talk.xml")
        app.says("Export failed")
        folder.chmod(0o700)
        assert app.find("cut-retry")
        app.show(other)
        app.says("This was an export of “Talk”")
        assert not app.find("cut-retry") and (folder / "talk.xml").read_text() == "finished"
        app.show(talk)
        app.shows("cut-retry")
        app.click("cut-retry")
        taken()
        assert len(list(xml.parse(folder / "talk.xml").getroot().iter("clipitem"))) >= 2


@journey("the cover made from the dialog, its hook behind the person, is the picture the file has; YouTube's goes out as a small JPEG, and one that failed is tried again in its own format", limit=240, needs=COVER)
def cover_by_hand():
    with Later(models=COVER) as app:
        app.begin(MEDIA / "face-thumb.mp4")
        app.dialog("cover")
        app.says("There is no cover yet")
        app.click("cover-make")
        app.shows("cover-stage")
        for _ in range(8):
            app.key("Shift+→")
        app.click("add-text")
        app.type("I QUIT SUGAR")
        app.click("cover-behind")
        hook = lambda s: (s["snapshot"]["project"].get("thumbnails") or [{}])[0].get("texts") or [{}]
        app.until("the hook behind the person", lambda s: hook(s)[0].get("text") == "I QUIT SUGAR" and hook(s)[0]["behind"])
        app.click("cover-position")
        app.fill("cover-y-value", "-22")
        app.key("Esc")
        front = app.look("cover-stage")
        app.gone("Not cut out yet", "Finding the person", seconds=90)
        assert changed(front, app.look("cover-stage")) > 0.005, "the hook is not behind the person"
        app.click("export")
        app.says("Export cover", "PNG", "1080 × 1920")
        app.call_it("cover")
        app.exported()
        png = app.movies / "cover.png"
        assert png.read_bytes()[:4] == b"\x89PNG" and frame(png).size == (1080, 1920)
        alike(app.look("cover-stage"), frame(png), "the cover on the screen and its file")

        app.click("cover-format/youtube_16x9")
        app.click("export")
        assert app.is_on("cover-export-format/youtube_16x9", "cover-export-kind/jpg")
        app.call_it("thumbnail")
        app.exported()
        jpg = app.movies / "thumbnail.jpg"
        assert jpg.read_bytes()[:2] == b"\xff\xd8" and frame(jpg).size == (1280, 720) and jpg.stat().st_size < 2 * 1024 * 1024
        alike(app.look("cover-stage"), frame(jpg), "the thumbnail on the screen and its file")

        before = png.read_bytes()
        app.click("cover-format/cover_9x16")
        app.click("export")
        app.call_it("cover")
        app.says("cover.png is already in Movies")
        assert app.off("export-start")
        app.click("replace-existing")
        app.movies.chmod(0o500)
        app.click("export-start")
        app.ask("wait", ms=1000)
        app.movies.chmod(0o700)
        if not app.find("export-dialog"):
            app.named("Details")
        app.says("Export failed")
        assert app.way() == "Retry"
        app.click("cover-export-format/youtube_16x9")
        app.gone("Export failed", key="export-dialog")
        assert app.way() == "Export" and png.read_bytes() == before


@journey("an export waits for the plugins turned on for it: Cancel export writes nothing, Skip goes on without one, each timeline gets the others' work, and an agent at work keeps them away", limit=300)
def plugins_before_export():
    from e2e.plugins import AUTO_PLUGINS
    with Later() as app:
        for id, (name, description, script) in AUTO_PLUGINS.items():
            (app.data / "plugins" / id).mkdir(parents=True)
            (app.data / "plugins" / id / "plugin.json").write_text(json.dumps({"nuzkyPlugin": 2, "id": id, "name": name, "version": "1.0.0", "description": description}))
            (app.data / "plugins" / id / "plugin.js").write_text(script)
        app.begin(MEDIA / "talk.mp4")
        titles = lambda: [c for c in app.clips() if c["content"].get("text") == "Title card"]

        def rewrite(script):
            app.seen += app.ask("events")
            app.seen = [e for e in app.seen if e["event"] != "PluginsChanged"]
            (app.data / "plugins/slow-check/plugin.js").write_text(script)
            app.event("PluginsChanged")

        def switch(which, *names):
            """A plugin is tried out as it opens in the inspector, which Slow check would never end, so it hurries meanwhile."""
            rewrite("function run(ctx) { return { edits: [] }; }")
            app.click("tab-plugins")
            for name in names:
                app.named(name)
                app.shows(which)
                app.click(which)
            app.named("Title card")
            rewrite(AUTO_PLUGINS["slow-check"][2])

        def exports(name):
            app.dialog()
            app.call_it(name)
            app.click("export-start")

        plain = app.drawn(SECOND // 2)
        switch("run-before-export", "Add logo", "Slow check", "Title card")
        exports("none")
        app.says("Waiting for Slow check…", "2 of 3", "Add logo failed: the logo file is missing. Nothing changed.")
        app.click("export-cancel")
        app.says("Export cancelled. No file was written.", "Slow check was stopped. Nothing changed.")
        app.leave_dialog()

        exports("some")
        app.says("Waiting for Slow check…")
        app.click("export-hide")
        app.closed()
        app.dialog()
        app.says("Waiting for Slow check…")
        id = app.begun(lambda: app.click("export-skip"))
        app.closed()
        app.sees("Plugins ran before export. Slow check: stopped, nothing changed. Title card: added a title.")
        assert len(titles()) == 1
        titled = place() / "titled.nuzky"
        titled.write_text(json.dumps(app.saved()))
        app.named("Undo", "button")
        app.until("the title gone", lambda s: not titles())
        app.job(id)
        some = app.movies / "some.mp4"
        assert inside(app.movies) == ["some.mp4"] and abs(probe(some)[0] - 14.53) < 0.1, inside(app.movies)
        alike(frame(some, 0.5), app.drawn(SECOND // 2, project=titled), "the export after the plugins")
        assert changed(plain, frame(some, 0.5)) > 0.005

        with Agent(app) as agent, agent.run("Tighten the intro"):
            app.until("the agent's run", lambda s: s["snapshot"]["openRunLabel"])
            app.dialog()
            app.call_it("meanwhile")
            id = app.begun()
            app.sees("Plugins didn't run before export: the AI is editing.")
            app.job(id)
            assert not titles() and (app.movies / "meanwhile.mp4").exists()

        switch("run-before-export", "Add logo", "Slow check")
        app.click("new-timeline")
        app.named("Duplicate this one")
        s = app.until("the copy", lambda s: len(s["snapshot"]["timelines"]) == 2)
        copy = next(t for t in s["snapshot"]["timelines"] if t["open"])
        app.dialog()
        app.click("timeline-timeline-1")
        app.call_it("both")
        app.exported()
        assert app.state()["snapshot"]["project"] and len(titles()) == 1
        for name in ("Timeline 1", copy["name"]):
            alike(frame(app.movies / f"both - {name}.mp4", 0.5), frame(some, 0.5), f"the title on {name}")

        # An export during the work after an import waits for that, and stays cancelled once it ends.
        switch("run-before-export", "Title card")
        switch("run-after-import", "Slow check")
        app.opens(MEDIA / "portrait.mp4")
        exports("late")
        app.says("Waiting for plugins…")
        app.click("export-cancel")
        app.says("Export cancelled. No file was written.")
        app.leave_dialog()
        app.req("StopRun", discard=False, expected_epoch=app.epoch)
        time.sleep(2)
        assert "late.mp4" not in inside(app.movies)


@journey("a dialog for files that macOS shows stays open, one it leaves off the screen closes by itself and is told, and a closed one's check leaves the next alone; the app's own native code, in a window outside of every display")
def file_dialog():
    here, native = ROOT / "tests/blood/file_dialog.m", ROOT / "blood/shell/native"
    program, movies = place() / "file_dialog", place() / "Movies"
    movies.mkdir()
    parts = [w for f in ("AppKit", "CoreGraphics", "Foundation", "UniformTypeIdentifiers", "ApplicationServices") for w in ("-framework", f)]
    subprocess.run(["clang", "-fobjc-arc", f"-I{native}", here, native / "dialogs.m", *parts, "-o", program], check=True)
    env = {"HOME": str(place()), "CFFIXED_USER_HOME": str(place()), "TMPDIR": str(place()), "PATH": "/usr/bin:/bin"}
    done = subprocess.run([program, movies], env=env, capture_output=True, text=True, timeout=60)
    assert done.returncode == 0, done.stderr
