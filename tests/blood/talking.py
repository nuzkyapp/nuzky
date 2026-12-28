"""Recognised speech: the transcript, what is cut by it, captions, reels, and agents that ask for the models."""
import json

from app import clips
from rig import MEDIA, SECOND, SPEECH, Agent, Person, alike, apart, ffmpeg, frame, journey, models_served, place

CZECH = ("ggml-small.bin", "ggml-silero-v5.1.2.bin", "wav2vec2-xls-r-300m-cs-250-q8_0.gguf")
CAPTIONS = {"model": "small", "language": "en", "style": {"fontSize": 72.0, "color": "#FFFFFF"}, "animIn": None, "animOut": None, "maxWords": 3, "clipIds": None}


@journey("speech is recognised once, saved as text, corrected, cut by its words and pauses, and zoomed in on, and nothing goes by an old text", limit=240, needs=SPEECH)
def transcript():
    with Person(models=SPEECH) as app:
        app.begin(MEDIA / "reel-1.mp4")
        now = dict(expected_epoch=app.epoch)
        view = lambda: app.req("TranscriptView", level=3, speed=None)
        assert app.req("SpeechLanguage") is None
        hear = dict(model="small", language="en", refresh=False, any_model=True, **now)
        job = app.req("StartTranscript", **hear)
        app.refuses("Speech recognition is already running", "StartTranscript", **hear)
        app.job(job)
        words = view()["words"]
        assert app.req("SpeechLanguage") == "en" and len(words) > 10 and any(e["event"] == "SpeechHeard" for e in app.seen)
        said = place() / "said.txt"
        app.req("SaveTranscript", path=str(said), timed=False, replace_existing=False, **now)
        app.refuses("", "SaveTranscript", path=str(said), timed=False, replace_existing=False, **now)
        assert words[3]["text"].strip() in said.read_text()
        app.refuses("transcript changed", "CutWords", key="old", delete=[[0, 1]], hesitations=[], level=3, **now)
        key = view()
        app.req("CorrectWords", key=key.get("wordKey") or key["key"], corrections=[{"i": 0, "text": "Hello", "expected": words[0]["text"]}], **now)
        assert view()["words"][0]["text"].strip() == "Hello"
        app.req("CutWords", key=view()["key"], delete=[[2, 5]], hesitations=[], level=3, **now)
        left = view()
        assert len(left["words"]) == len(words) - 4
        if left["pauses"]:
            app.req("RemovePauses", key=left["key"], level=3, only=None, hesitations=[], sped=[], speed=None, **now)
        found = app.job(app.req("StartZoomSuggestions", **now))["output"]
        zooms = [{k: z[k] for k in ("from", "to", "scale")} for z in found["zooms"]][:1] or [{"from": 0, "to": 1, "scale": 1.2}]
        assert app.req("ApplyZooms", key=found["key"], zooms=zooms, **now)["changed"]
        app.refuses("Suggest zooms again", "ApplyZooms", key="old", zooms=zooms, **now)
        for request, args in (("AddBroll", {"choices": [{"from": 0, "to": 1, "assetId": "none"}]}), ("RemoveRetakes", {"level": 3, "speed": None}), ("ChooseTake", {"group": 0, "take": 0, "level": 3, "speed": None})):
            app.refuses("", request, key="old", **args, **now)


@journey("captions of the words said land on the timeline", limit=240, needs=SPEECH)
def captions():
    with Person(models=SPEECH) as app:
        app.begin(MEDIA / "talk.mp4")
        app.job(app.req("StartCaptions", request=CAPTIONS, any_model=True, expected_epoch=app.epoch))
        app.until("the captions", lambda s: len(app.clips()) > 5)
        said = " ".join(c["content"].get("text", "") for c in app.clips()).lower()
        assert all(w in said for w in ("welcome back", "short video", "captions", "follow along")), said
        app.export("said.mp4", srt=True)
        written = (place() / "said.srt").read_text()
        first = app.clips("text")[0]
        assert written.startswith("1\n00:00:0") and first["content"]["text"].split("\n")[0] in written and written.count(" --> ") == len(app.clips("text")), written[:300]


@journey("a reel proposed from a long video is trimmed by words and made into a project of its own, cleaned and captioned", limit=300, needs=SPEECH)
def make_reel():
    with Person(models=SPEECH) as app:
        app.begin(MEDIA / "names-1.mp4", MEDIA / "reel-1.mp4", MEDIA / "reel-2.mp4")
        words = app.hear()["words"]
        app.job(app.req("StartFindReels", expected_epoch=app.epoch))
        start, end = words[0]["startUs"], words[20]["endUs"]
        reel = {"id": "r1", "from": 0, "to": 20, "startUs": start, "endUs": end, "title": "First", "hook": "", "why": "", "durationUs": end - start, "score": 0.8, "status": "proposed"}
        app.edit({"type": "setReelCandidates", "candidates": [reel]})
        moved = app.req("ReelBounds", id="r1", **{"from": 0, "to": min(40, len(words) - 1)})
        assert moved["endUs"] > end
        app.edit({"type": "setReelCandidates", "candidates": [moved]})
        made = app.job(app.req("StartMakeReels", ids=["r1"], canvas="blur", finish={"clean": True, "captions": True, "zooms": False}, expected_epoch=app.epoch))["output"]
        project = json.loads(open(made["reels"][0]["path"]).read())
        assert made["unlisted"] is None and project["canvas"]["height"] == 1920 and len(project["tracks"]) > 1


@journey("an agent asks for a model that is missing: Not now tells it so, Download fetches it and its job goes on by itself", needs=SPEECH + ("yunet-2026may.onnx",))
def model_questions():
    with models_served() as (url, asked), Person(env={"NUZKY_MODEL_URL": url}) as app:
        app.begin(MEDIA / "wide-head.mp4", MEDIA / "talk.mp4")
        app.saved()
        with Agent(app) as agent:
            job = agent.call("transcribe")
            first = app.event("ModelQuestion", lambda v: v["id"])
            app.req("AnswerModelQuestion", id=first["id"], download=False, model=None)
            ended = agent.call("job", job_id=job["job_id"], action="wait", timeout_s=25)
            assert "MODEL_DECLINED" in json.dumps(ended), ended
            app.event("ModelQuestion", lambda v: v["id"] is None)
            with agent.run("Reframe") as run:
                app.event("RunChanged", lambda v: v == "Reframe")
                job = agent.call("reframe", run_id=run, format="9:16")
                second = app.event("ModelQuestion", lambda v: v["id"] not in (None, first["id"]))
                app.req("AnswerModelQuestion", id=second["id"], download=True, model=None)
                agent.wait(job)
            app.event("RunSummary")
            assert app.state()["snapshot"]["project"]["canvas"]["width"] == 1080 and len(asked) == 1, asked


@journey("what the person changes in an agent's cut teaches their style 10 s later", limit=180, needs=SPEECH)
def learns_from_edits():
    with Person(models=SPEECH) as app:
        app.begin(MEDIA / "talk.mp4")
        app.hear()
        app.saved()
        ripple = lambda start: {"type": "rippleDeleteRanges", "ranges": [{"startUs": start * SECOND, "endUs": (start + 1) * SECOND}]}
        with Agent(app) as agent:
            with agent.run("Cut") as run:
                agent.call("apply_edits", run_id=run, request_id="a", edits=[ripple(1)])
            app.event("RunSummary", lambda v: v["cut"])
            app.edit(ripple(5))
            assert app.req("StyleView")["sources"] == []
            app.event("StyleChanged", seconds=30)
            assert len(app.req("StyleView")["sources"]) == 1


def generate(app, style, language="Czech"):
    """Captions of the whole video from the Captions tab, in the style of a tile."""
    app.click("tab-captions")
    if app.find("speech-language")["value"] != language:
        app.click("speech-language")
        app.named(language)
    if app.find(f"style-{style}"):
        app.click(f"style-{style}")
    if app.find("captions-for/whole"):
        app.click("captions-for/whole")
    app.click("generate-captions")
    app.until("the captions", lambda s: any(j["id"].startswith("captions:") and j["status"] == "running" for j in s["jobs"]), 60)
    s = app.until("the captions", lambda s: not any(j["id"].startswith("captions:") and j["status"] == "running" for j in s["jobs"]) and any(c["content"].get("words") for c in clips(s)), 200)
    return [c for c in clips(s) if c["content"].get("words")]


def lit(image):
    """Where the yellow of the word being said is, as a box in fractions of the picture, and how much of it."""
    w, h = image.size
    found = [i for i, (r, g, b) in enumerate(image.getdata()) if r > 120 and g > 0.75 * r and b < 0.5 * r]
    xs, ys = [i % w for i in found] or [0], [i // w for i in found] or [0]
    return (min(xs) / w, min(ys) / h, (max(xs) + 1) / w, (max(ys) + 1) / h), len(found) / (w * h)


@journey("karaoke captions of Czech speech light the word being said, the same one at the same moment in the preview and the export", limit=300, needs=CZECH)
def karaoke():
    with Person(models=CZECH) as app:
        app.begin(MEDIA / "reel-2.mp4")
        said = generate(app, "Karaoke")
        assert all(c["content"]["style"].get("highlight") for c in said)
        assert all(" ".join(w["text"] for w in c["content"]["words"]) == c["content"]["text"] for c in said)
        long = lambda c: len(c["content"]["words"]) > 1 and all(w["endUs"] - w["startUs"] > 150_000 for w in c["content"]["words"][:2])
        caption = next(c for c in said if long(c))
        file, boxes = app.export("out.mp4"), []
        for word in caption["content"]["words"][:2]:
            at = app.go(round((caption["startUs"] + (word["startUs"] + word["endUs"]) / 2) * 30 / SECOND) * SECOND // 30)
            shown, written = lit(app.picture()), lit(frame(file, at / SECOND))
            assert shown[1] > 0.0005 and all(abs(a - b) < 0.02 for a, b in zip(shown[0], written[0])), (word, shown, written)
            boxes.append(shown[0])
        assert boxes[0][3] <= boxes[1][1] or boxes[0][2] <= boxes[1][0] + 0.005, f"the words light in the wrong order: {boxes}"
        app.edit({"type": "updateClip", "clipId": caption["id"], "text": caption["content"]["text"] + " nav\u00edc"})
        assert lit(app.picture())[1] == 0, "a caption with an added word lights a word"


@journey("a word corrected in the transcript changes its caption, and both stay through new captions, a restart and an agent's look", limit=300, needs=CZECH)
def corrections():
    with Person(models=CZECH) as app:
        app.begin(MEDIA / "czech-talk.mp4")
        generate(app, "Outline")
        view = app.req("TranscriptView", level=3, speed=None)
        index = next(i for i, w in enumerate(view["words"]) if len(w["text"].strip()) > 5)
        app.req("CorrectWords", key=view.get("wordKey") or view["key"], corrections=[{"i": index, "text": "Opraveno", "expected": view["words"][index]["text"]}], expected_epoch=app.epoch)
        captioned = lambda s: any("Opraveno" in c["content"].get("text", "") for c in clips(s))
        app.until("the caption", captioned)
        generate(app, "Outline")
        app.until("the corrected caption after new ones", captioned)
        app.leave()
        app.again()
        app.open(app.path)
        app.until("the project", lambda s: s["page"] == "editor" and captioned(s))
        app.click("tab-transcript")
        assert "Transcribe timeline" not in app.sees(f"{len(view['words'])} words", key="library")
        assert app.req("TranscriptView", level=3, speed=None)["words"][index]["text"].strip() == "Opraveno"
        with Agent(app) as agent:
            assert "Opraveno" in json.dumps(agent.call("get_transcript"), ensure_ascii=False)


@journey("Czech captions get English ones under them from the person's AI, as a track of their own that hides from the export", limit=300, needs=CZECH)
def translated_captions():
    from panel import Panel
    with Panel(models=CZECH) as app:
        app.begin(MEDIA / "czech-talk.mp4")
        app.key("Ctrl+J")
        app.gone("Message to Claude Code")
        said = generate(app, "Outline")
        app.click("translate-captions")
        app.until("the English captions", lambda s: len([t for t in s["snapshot"]["project"]["tracks"] if t["kind"] == "text"]) == 2, 120)
        app.quiet()
        app.key("Ctrl+J")
        tracks = [t for t in app.saved()["tracks"] if t["kind"] == "text"]
        english = next(t for t in tracks if t["clips"][0]["id"] not in {c["id"] for c in said})
        czech = next(t for t in tracks if t is not english)
        assert [c["content"]["text"] for c in czech["clips"]] == [c["content"]["text"] for c in said]
        middle = english["clips"][0]
        at = middle["startUs"] + middle["durationUs"] // 2
        app.go(at)
        both = app.picture()
        app.click(f"hide-{english['id']}")
        app.until("the hidden track", lambda s: any(t["id"] == english["id"] and t["hidden"] for t in s["snapshot"]["project"]["tracks"]))
        alone = app.picture()
        assert float((apart(both, alone) > 24).mean()) > 0.002
        alike(alone, frame(app.export("czech.mp4"), app.state()["timeUs"] / SECOND), "the export without the hidden captions")


TURBO = ("ggml-large-v3-turbo-q5_0.bin", *CZECH[1:])


@journey("a first reel from a phone video: Czech captions, retakes, fillers and pauses gone in one step, and a file for Reels in which every kept word is whole", limit=600, needs=TURBO)
def first_reel():
    from e2e import first_reel as flow, reel

    class Judge:
        """What the checks of the Rust app's flow write to; each has to hold."""
        work, shots, env = place(), [], {}

        def check(self, name, ok, detail=None):
            assert ok, f"{name}: {detail}"
            return True

    video, judge = MEDIA / "first-reel.mov", Judge()
    truths = [t for t in reel.truth([(video, [p for p in reel.phrases() if p[0] in (1, 2, 4)])]) if t[1] != "hesitation"]
    with Person(models=TURBO) as app:
        app.begin(video)
        canvas = app.state()["snapshot"]["project"]["canvas"]
        assert (canvas["width"], canvas["height"]) == (1080, 1920)
        app.go(SECOND // 2)
        assert flow.upright(flow.marker_box(app.picture()), 40), "the picture is not upright"
        generate(app, "Outline")
        before = app.saved()
        app.click("tab-transcript")
        app.click("remove-retakes")
        s = app.until("the cut", lambda s: len([c for t in s["snapshot"]["project"]["tracks"] if t["id"] == "main" for c in t["clips"]]) > 1, 30)
        app.sees("retake", f"{sum(t[1] == 'filler' for t in truths)} filler words", "pauses over 0.5 s")
        state = s["snapshot"]["project"]
        cuts = reel.check_cut(judge, state, {state["assets"][0]["id"]: 1}, truths, 0.6)
        kept = app.req("TranscriptView", level=3, speed=None)["words"]
        said = [c for c in clips(s) if c["content"].get("words")]
        assert reel.words(" ".join(c["content"]["text"] for c in sorted(said, key=lambda c: c["startUs"]))) == reel.words(" ".join(w["text"] for w in kept)), "the captions say other words than are heard"
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: s["snapshot"]["project"]["tracks"] == before["tracks"] or len(clips(s)) == len([c for t in before["tracks"] for c in t["clips"]]))
        app.key("Ctrl+Shift+Z")
        app.until("the redo", lambda s: s["snapshot"]["project"]["tracks"] == state["tracks"])
        out = app.export("reel.mp4", preset="reels", resolution=1080, quality="recommended")
        reel.check_file(judge, out, max(c["startUs"] + c["durationUs"] for c in clips(s)) / SECOND, cuts)
        flow.check_quiet_inside(judge, out, state, state["assets"][0]["id"], truths)
        assert flow.upright(flow.marker_box(frame(out, 0.5)), 12)
        reel.check_captions(judge, out, said)
        app.saved()
        app.opens(out)
        again = app.hear("cs", TURBO[0])["words"]
        reel.recognise = flow.recognise = lambda *_: again
        reel.check_words(judge, out, {"words": kept}, truths)
        flow.check_whole_words(judge, out, kept, cuts)


@journey("opening another project stops what the one before was doing, shows none of it, and transcribes its own speech at once", limit=300, needs=SPEECH + ("yunet-2026may.onnx",))
def switch_work():
    long = place() / "long.mp4"
    ffmpeg("-i", MEDIA / "speech.wav", "-f", "lavfi", "-i", "color=s=320x568:r=30", "-af", "aresample=16000,apad=whole_dur=16,aloop=loop=7:size=256000", "-c:v", "libx264", "-preset", "ultrafast",
           "-c:a", "aac", "-shortest", long)
    with Person(models=SPEECH + ("yunet-2026may.onnx",)) as app:
        app.begin(MEDIA / "talk.mp4")
        app.saved()
        short = app.path
        app.opens(long)
        app.click("tab-transcript")
        app.click("transcribe")
        app.until("the recognition", lambda s: any(j["id"].startswith("transcript") and j["status"] == "running" for j in s["jobs"]), 60)
        app.sees("Recognising speech", seconds=60)
        old = {j["id"] for j in app.state()["jobs"] if j["status"] == "running"}
        app.open(short)
        app.until("the short project", lambda s: s["page"] == "editor" and s["snapshot"]["path"] == str(short))
        text = app.outline()
        assert "Recognising speech" not in text and "Transcribe timeline" in text
        app.click("transcribe")
        s = app.until("its own words", lambda s: any(j["id"].startswith("transcript") and j["status"] == "done" for j in s["jobs"]), 200)
        assert not old & {j["id"] for j in s["jobs"]} or all(j["status"] != "running" for j in s["jobs"])
        words = app.req("TranscriptView", level=3, speed=None)["words"]
        assert 20 < len(words) < 60, len(words)
        assert "cancelled" in (app.data / "logs/nuzky.log").read_text()
