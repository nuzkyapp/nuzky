"""Sounds, songs, voices and the microphone. Nothing here plays from the speakers or listens to the real microphone."""
import json
import math
import time

from app import clips
from rig import E2E, MEDIA, SAMPLE, ROOT, SECOND, Person, ffmpeg, journey, models_served, place, samples, served

READER = ("kokoro-82m-v1.0-uint8f16.onnx", "voice-en-heart.bin")
SPLITTER = ("duality_student_core_t1100.onnx", "duality_student_core_t1100.onnx.data")


@journey("a song found online plays before it is added, comes with its author for the credits, and is downloaded once")
def sound_library():
    song = "aaaaaaaa-0000-4000-8000-000000000001"
    mp3 = place() / "song.mp3"
    ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:duration=3", mp3)

    def answers(path):
        found = {"id": song, "title": "Rainy", "creator": "Ann", "license": "by", "license_version": "4.0", "license_url": "https://creativecommons.org/licenses/by/4.0/",
                 "foreign_landing_url": "https://example.org/rainy", "url": url + "/files/rainy.mp3", "duration": 3000, "source": "freesound", "category": "music", "filetype": "mp3"}
        return {"/files/rainy.mp3": mp3.read_bytes(), f"/v1/audio/{song}/": json.dumps(found).encode(),
                "/v1/audio/": json.dumps({"result_count": 1, "page_count": 1, "page": 1, "results": [found]}).encode()}.get(path)

    with served(answers) as (url, asked), Person(env={"NUZKY_OPENVERSE_URL": url + "/v1/"}) as app:
        app.begin(MEDIA / "talk.mp4")
        built = app.req("SoundLibrary")[0]["id"]
        app.req("SoundPreview", id=built)
        app.event("SoundPreviewEnded", lambda v: v == built)
        id = app.req("SoundSearch", query="rain", kind="music", page=1)["sounds"][0]["id"]
        app.req("SoundPreview", id=id)
        app.req("SoundStop")
        app.refuses("EPOCH_CHANGED", "SoundAdd", id=id, start_us=0, expected_epoch="other")
        app.req("SoundAdd", id=id, start_us=500000, expected_epoch=app.epoch)
        credits = app.req("SoundCredits", expected_epoch=app.epoch)
        assert "Rainy" in credits and "Ann" in credits, credits
        app.req("SoundAdd", id=id, start_us=2 * SECOND, expected_epoch=app.epoch)
        assert len(app.state()["snapshot"]["project"]["assets"]) == 2
        assert [a["path"] for a in asked].count("/files/rainy.mp3") == 1, asked
        kept = app.req("SetSoundSettings", freesound=True, key="secret")
        assert kept == {"freesound": True, "hasKey": True, "youtubeRights": False}, kept
        app.refuses("Only web pages", "OpenSoundPage", url="file:///etc/passwd")
        app.req("OpenSoundPage", url="https://example.org/rainy")
        assert (app.folder / "opened.txt").read_text() == "https://example.org/rainy\n"


@journey("the Audio tab adds a built-in effect by a double click and by its plus at the playhead, and Undo takes the last one out")
def sound_effects():
    with Person() as app:
        app.begin(SAMPLE)
        starts = lambda s=None: sorted(c["startUs"] for c in app.clips("audio"))
        app.click("tab-audio")
        app.click("audio-tabs/effects")
        app.click("kind-Whoosh")
        app.shows("sound-nuzky:whoosh")
        app.ask("double_click", key="sound-nuzky:whoosh")
        app.until("the first sound", lambda s: starts() == [0])
        app.go(3 * SECOND)
        app.ask("hover", key="sound-nuzky:whoosh")
        app.click("row-nuzky:whoosh/add")
        app.until("the second sound", lambda s: starts() == [0, 3 * SECOND])
        app.key("Ctrl+Z")
        app.until("the undo", lambda s: starts() == [0])


def loudness(sound, at, seconds=0.25):
    """The level in dB of a stretch of samples at 48 kHz."""
    some = sound[round(at * 48000):round((at + seconds) * 48000)].astype(float)
    return 10 * math.log10((some * some).mean() + 1e-12)


@journey("a fade, a room that rings on, a telephone voice and music lowered under speech are in the export as they were set")
def sound_settings():
    tone = place() / "tone.wav"
    ffmpeg("-f", "lavfi", "-i", "sine=frequency=5000:sample_rate=48000:duration=14", "-c:a", "pcm_s16le", tone)
    with Person() as app:
        app.begin(MEDIA / "talk.mp4", tone)
        talk = app.clips("main")[0]
        asset = next(a["id"] for a in app.project["assets"] if a["name"] == "tone.wav")
        if not app.clips("audio"):
            app.edit({"type": "addClip", "assetId": asset, "startUs": 0, "trackId": None})
        song = app.clips("audio")[0]["id"]
        high = lambda name: samples(app.export(name, audioOnly=True), filters="highpass=f=4500,highpass=f=4500")
        app.edit({"type": "updateClip", "clipId": song, "fadeInUs": SECOND})
        plain = high("fade.wav")
        full = loudness(plain, 6)
        assert loudness(plain, 0, 0.05) < full - 20 and abs(loudness(plain, 0.475, 0.05) - full + 6) < 2 and abs(loudness(plain, 1.1) - full) < 1.5, [loudness(plain, t, 0.05) - full for t in (0, 0.475, 1.1)]
        app.edit({"type": "updateClip", "clipId": song, "duckDb": 12})
        ducked = high("ducked.wav")
        under = [loudness(plain, t / 4) - loudness(ducked, t / 4) for t in range(8, 40)]
        assert 9 < max(under) < 14, f"under speech the music is {max(under):.1f} dB lower"
        app.edit({"type": "deleteClips", "clipIds": [song]})
        voice = samples(app.export("voice.wav", audioOnly=True))
        app.edit({"type": "updateClip", "clipId": talk["id"], "voiceEffect": {"kind": "telephone"}})
        thin = samples(app.export("telephone.wav", audioOnly=True), filters="lowpass=f=150")
        import numpy as np
        low = samples(place() / "voice.wav", filters="lowpass=f=150")
        rms = lambda x: 10 * math.log10(float(np.mean(np.square(x.astype(float)))) + 1e-12)
        assert rms(thin) < rms(low) - 6, "the telephone keeps the low notes"
        app.edit({"type": "updateClip", "clipId": talk["id"], "voiceEffect": {"kind": "none"}, "room": {"kind": "hall"}})
        rung = samples(app.export("hall.wav", audioOnly=True))
        quiet = min(range(4, len(voice) // 4800 - 4), key=lambda i: loudness(voice, i / 10, 0.1) if loudness(voice, i / 10 - 0.3, 0.1) > -35 else 0)
        assert loudness(rung, quiet / 10, 0.1) > loudness(voice, quiet / 10, 0.1) + 10, "the hall does not ring on"


@journey("a video from YouTube waits for its rights, plays before it is added, and only its chosen part joins the project")
def youtube():
    video = "vidAAAAAAA1"
    videos = place()
    ffmpeg("-i", MEDIA / "talk.mp4", "-an", "-c", "copy", videos / f"{video}.mp4")
    ffmpeg("-i", MEDIA / "talk.mp4", "-vn", "-c", "copy", videos / f"{video}.m4a")
    tube = lambda **so: app.event("Transport", lambda v: v["of"].endswith("Youtube") and all(v[k] == want for k, want in so.items()))
    env = {"NUZKY_YTDLP": str(E2E / "fake_ytdlp"), "NUZKY_FAKE_YTDLP_VIDEOS": str(videos), "NUZKY_FAKE_YTDLP_AUDIO": str(videos / f"{video}.m4a")}
    with Person(env=env) as app:
        app.begin(MEDIA / "wide-head.mp4")
        app.refuses("SOUND_UNAVAILABLE", "YoutubeVideoLink", url="https://www.youtube.com/watch?v=ytPrivate01")
        found = app.req("YoutubeVideoLink", url=f"https://youtu.be/{video}")
        app.refuses("RIGHTS_UNCONFIRMED", "YoutubeVideoFetch", id=video)
        app.req("ConfirmYoutubeRights")
        shown = app.req("YoutubeVideoFetch", id=video)
        assert (shown["width"], shown["height"]) == (1080, 1920), shown
        app.req("YoutubePreviewResize", width=270, height=480)
        app.req("YoutubePreviewSeek", t_us=SECOND)
        tube(tUs=SECOND)
        app.req("YoutubePreviewPlay")
        tube(playing=True)
        app.req("YoutubePreviewPause")
        strip = app.req("YoutubeFilmstrip", from_us=0, interval_us=SECOND, count=6)
        assert strip["picture"]["width"] == strip["frameWidth"] * 6, strip
        snap = app.req("YoutubeVideoAdd", video=found, part={"startUs": 5 * SECOND, "endUs": 7 * SECOND}, add_id="b", expected_epoch=app.epoch)
        assert len([a for a in snap["project"]["assets"] if a.get("part")]) == 1
        app.req("YoutubePreviewClose")
        app.refuses("CANCELLED: the video is no longer open", "YoutubeFilmstrip", from_us=0, interval_us=SECOND, count=6)
        app.req("SoundAdd", id="youtube:yt_Song0001", start_us=0, expected_epoch=app.epoch)
        assert [s["id"] for s in app.req("SoundDownloaded")] == ["youtube:yt_Song0001"]


@journey("the beat of a song is found once and the videos are cut on it")
def beats():
    with Person() as app:
        app.begin(MEDIA / "reel-1.mp4", MEDIA / "reel-2.mp4", MEDIA / "music.mp3")
        song = next(a["id"] for a in app.project["assets"] if a["kind"] == "audio")
        if not any(c["content"].get("assetId") == song for c in app.clips()):
            app.edit({"type": "addClip", "assetId": song, "startUs": 0, "trackId": None})
        music = dict(clip_id=next(c["id"] for c in app.clips() if c["content"].get("assetId") == song), expected_epoch=app.epoch)
        assert app.req("BeatPlans", **music) is None
        app.job(app.req("FindBeats", **music))
        assert app.req("FindBeats", **music) is None, "it is looked for again"
        app.refuses("EPOCH_CHANGED", "FindBeats", clip_id=music["clip_id"], expected_epoch="other")
        plans = app.req("BeatPlans", **music)
        done = app.req("CutToBeat", rhythm="calm", keep_video_sound=False, **music)
        app.until("the cut", lambda s: len(app.clips("main")) == done["clips"] and done["clips"] > 2)
        assert plans


@journey("a voiceover is recorded over the video as it plays, waits when the project changed, and a discarded one leaves nothing")
def voiceover():
    mic = place() / "mic.f32"
    ffmpeg("-i", MEDIA / "speech.wav", "-f", "f32le", "-ac", "1", "-ar", "48000", mic)
    with Person(env={"NUZKY_FAKE_MICROPHONE": str(mic)}) as app:
        app.begin(MEDIA / "talk.mp4")
        assert app.req("VoiceoverState") == {"microphone": None, "unsaved": False}
        app.refuses("VOICEOVER_BUSY", "VoiceoverRecordStart", start_us=0)
        app.req("VoiceoverOpen")
        app.event("VoiceoverLevel")
        app.req("VoiceoverRecordStart", start_us=1500000)
        time.sleep(1.5)
        app.refuses("EPOCH_CHANGED", "VoiceoverRecordStop", keep=True, expected_epoch="other")
        assert app.req("VoiceoverState")["unsaved"]
        app.req("VoiceoverRecordStop", keep=True, expected_epoch=app.epoch)
        app.until("the take", lambda s: [c["startUs"] for c in app.clips("audio")] == [1500000])
        app.req("VoiceoverRecordStart", start_us=0)
        time.sleep(0.5)
        app.req("VoiceoverRecordStop", keep=False, expected_epoch=app.epoch)
        app.req("VoiceoverClose")
        assert app.req("VoiceoverState")["microphone"] is None
        assert len(list((app.data / "recordings").iterdir())) == 1


@journey("a voice of one's own is not made from another text than the one shown, and nothing of that recording is kept")
def own_voice():
    mic = place() / "mic.f32"
    ffmpeg("-i", MEDIA / "speech.wav", "-f", "f32le", "-ac", "1", "-ar", "48000", mic)
    with Person(env={"NUZKY_FAKE_MICROPHONE": str(mic)}) as app:
        app.begin(MEDIA / "talk.mp4")
        assert app.req("OwnVoiceText") and app.req("OwnVoiceSetup")["sizeMb"] > 1000
        app.refuses("VOICEOVER_BUSY", "OwnVoiceRecordStart")
        app.req("VoiceoverOpen")
        app.req("OwnVoiceRecordStart")
        app.req("OwnVoiceRecordDiscard")
        app.refuses("NOTHING_HEARD", "StartOwnVoice")
        app.req("OwnVoiceRecordStart")
        time.sleep(0.5)
        app.job(app.req("StartOwnVoice"), ends="failed")
        assert not list(app.data.glob("recordings/*"))


@journey("a text is read aloud with a voice on this computer, lands on the timeline and is read again when it changes", needs=READER)
def read_aloud():
    with Person(models=READER) as app:
        app.begin(MEDIA / "talk.mp4")
        text = "This is a test of the commentary."
        heard = app.job(app.req("StartSpeechPreview", text=text, voice="en-heart"))["output"]
        app.req("SpeechPlay", sound=heard["sound"], id="mine")
        app.event("SoundPreviewEnded", lambda v: v == "mine")
        say = lambda text, voice="en-heart", clip=None, **so: app.job(app.req("StartSpeech", text=text, voice=voice, start_us=2 * SECOND, clip_id=clip, captions=False, expected_epoch=app.epoch), **so)["output"]
        added = say(text)
        app.until("the speech", lambda s: any(c["id"] == added["clipId"] and c["startUs"] == 2 * SECOND for c in clips(s)))
        assert say("Another sentence.", clip=added["clipId"])["startUs"] == 2 * SECOND
        say(text, voice="none", ends="failed")
        voices = app.req("RemoveVoice", voice="en-heart")
        assert not next(v for v in voices if v["id"] == "en-heart").get("downloaded")


@journey("splitting the voice from the background asks before the download, plays together as recorded, holds the two apart, and follows a cut", limit=300, needs=SPLITTER)
def split_sound():
    voice, music, talk = place() / "voice.wav", place() / "music.wav", place() / "talk-over-music.mov"
    ffmpeg("-ss", 5, "-t", 12, "-i", SAMPLE, "-vn", "-ac", 2, "-ar", 48000, "-c:a", "pcm_f32le", voice)
    ffmpeg("-ss", 20, "-t", 12, "-i", ROOT / "assets/sounds/dancing.ogg", "-af", "volume=0.25", "-ac", 2, "-ar", 48000, "-c:a", "pcm_f32le", music)
    ffmpeg("-ss", 5, "-t", 12, "-i", SAMPLE, "-i", voice, "-i", music, "-filter_complex", "[1][2]amix=inputs=2:normalize=0[a]", "-map", "0:v", "-map", "[a]",
           "-c:v", "libx264", "-preset", "veryfast", "-c:a", "pcm_f32le", talk)

    def rendered(app, stem=None):
        """The sound of the timeline, or with one of the two parts alone."""
        project = app.saved()
        for track in project["tracks"]:
            track["clips"] = [c for c in track["clips"] if not stem or track["kind"] != "audio" or c["content"].get("stem") == stem]
        copy, out = place() / "copy.json", place() / "copy.mp4"
        copy.write_text(json.dumps(project))
        app.cli("render", copy, out, "360")
        return samples(out)

    def clear(wanted, heard):
        """The dB `wanted` is over all else in `heard`."""
        n = min(len(wanted), len(heard))
        a, b = wanted[:n].astype(float), heard[:n].astype(float)
        gain = (a @ b) / (a @ a)
        return 10 * math.log10(gain * gain * (a @ a) / max(((b - gain * a) ** 2).sum(), 1e-12))

    with models_served() as (url, asked), Person(env={"NUZKY_MODEL_URL": url}) as app:
        clip = clips(app.begin(talk))[0]["id"]
        whole = rendered(app)
        app.click(f"clip-{clip}")
        app.click("tabs/audio")
        app.click("split-sound")
        app.sees("219 MB")
        app.key("Esc")
        app.gone("219 MB")
        assert not asked and not app.clips("audio")
        app.click("split-sound")
        app.sees("219 MB")
        app.key("Enter")
        app.until("the two parts", lambda s: len(app.clips("audio")) == 2, 200)
        assert [c["content"]["stem"] for c in app.clips("audio")] == ["voice", "background"]
        assert clear(whole, rendered(app)) > 25
        assert clear(samples(voice), rendered(app, "voice")) > 12 and clear(samples(music), rendered(app, "background")) > 8
        app.edit({"type": "rippleDeleteRanges", "ranges": [{"startUs": 3 * SECOND, "endUs": 5 * SECOND}], "keepTrackIds": None})
        app.edit({"type": "updateClip", "clipId": clip, "speed": 1.5})
        where = lambda clips: [(c["startUs"], c["durationUs"], c["content"]["sourceInUs"], c["content"]["speed"]) for c in clips]
        picture = where(app.clips("main"))
        parts = [where(c for c in app.clips("audio") if c["content"]["stem"] == stem) for stem in ("voice", "background")]
        assert len(picture) == 2 and parts == [picture, picture], (picture, parts)
        for _ in range(3):
            app.key("Ctrl+Z")
        app.until("the sound as recorded", lambda s: not app.clips("audio"))
