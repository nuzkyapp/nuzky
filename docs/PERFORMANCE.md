# Performance on a long phone project

`docs/INTERACTION.md` (Response time) promises feedback in the next frame and smooth seeking, scrubbing and zooming on long projects. This page records how that was measured on a long project from a phone, where the time goes, and what changed.

## Running the benchmark

```sh
bash scripts/fixtures.sh
NUZKY_REPRO_RELEASE=1 python3 scripts/repro.py long_project
```

`NUZKY_REPRO_RELEASE=1` runs the optimised build, as users get it, with only the app crate keeping a debug build's test hooks; without it the flow runs the debug build, which took three times as long to transcribe. In both the pages come from Vite in development mode, so React is its slower development build. The flow takes about 15 minutes and writes `tmp-test/repro/long_project/bench.json`. `--all` leaves it out, so `scripts/check.sh` does not run it. Do not edit files under `tests/` or `src/` while it runs: Vite reloads the page and the run fails.

The first run makes the media in `tmp-test/long-project-<hash>/`, about a minute:

- `talk.mov`: 10 minutes of speech from espeak-ng with breaths, long pauses and sentences started again, over HEVC 10 bit HLG 1920×1080 stored landscape and shown portrait, at a jittered frame rate with grain, 8 Mbit/s, a keyframe every 2 s, as a phone records it.
- `street.mov`, `hands.mov`: 15 s of HEVC b-roll without sound. B-roll with sound needs a transcript of its own before the transcript can cut words, so with it the flow could not time cutting.
- `photo.png`.

The flow imports them, waits until the preview copies are made or found not to be needed, transcribes the talk with the most accurate model, removes retakes and pauses, makes captions, and puts 12 b-roll clips and pictures, 3 titles and a song with its beats on top: 8:56 long, 48 pieces of talk, 41 captions and 105 clips on 5 tracks. Then it measures:

| Key | What a person waits for |
|---|---|
| `preview_copies_s`, `preview_copies` | Import until each of the three phone videos has its lighter preview copy or was found to play smoothly without one, and which got one |
| `transcribe_s`, `transcribe_phases` | Transcribe until the words show, and when each step of the job started |
| `open_ms` | Opening the project from another one: `shown` until the timeline draws its clips, `first` until the preview paints, `strips` until every video has its filmstrip. 4 opens |
| `seek_ms` | A jump to a random time until its frame is painted, and the longest display frame meanwhile. 24 seeks |
| `scrub` | Dragging the playhead along the ruler for 3 s, 6 s of video a second, with the preview copies (H.264) ready where there are any: seeks the drag makes a second, frames of different times painted a second, how long each takes to show after the drag first asked for its time, and how long the last one takes after letting go. 3 drags |
| `play` | 20 s of playing where b-roll, pictures and captions come and go: frames painted, skipped, shown twice, and display frames the page missed. 2 runs |
| `zoom` | Ctrl + wheel from 4 px a second to 600 and back, a notch a display frame: how long those frames took. 2 sweeps, 144 frames |
| `transcript_cut_ms`, `transcript_undo_ms` | Delete on a word of the transcript, and Undo, until the project has changed (`applied`) and the next display frame (`drawn`). 5 each |
| `export_s` | 1080p export of the whole project at Recommended quality |

p95 is the smallest time that at least 95 % of the tries took no longer than. The checks only say that the measured work happened, as every seek painting the frame asked for and the export being as long as the project. Times depend on the computer and what else it does, so they are reported, not checked.

## Results

MacBook Pro with an Apple M4 Pro (12 cores, 24 GB), macOS 27.2.1, December 2026, the optimised build with every change below. Other work kept the computer's CPU and GPU busy during every run (load average 2 to 35 of 12 cores), so the same step took up to twice as long in one run as in another: the preview copies, before the change to them, 61 s in one run and 114 s in the one before it.

| What | Result |
|---|---|
| Preview copies of 10 min HEVC | 39.1 s |
| Transcription of 10 min | 53.4 s: recognition 50.3 s, then word times 2.6 s. Since 24 December 34.5 s, measured on its own ("Several stretches of speech in one pass" below) |
| Remove retakes and pauses; captions | 0.13 s; 0.11 s |
| Open the project: clips drawn, first frame, filmstrips (median of 4) | 47, 55, 508 ms |
| Seek: median, p95, worst of 24 | 33, 50, 57 ms; the longest display frame meanwhile 19 ms |
| Scrub through 18 s of video in 3 s, through the preview copies (H.264) | Snapping is on, as by default, so the playhead stops at the edges of clips and captions: the drag seeks 60 times a second, to 21 to 23 different times a second. 86 to 91 % of those are painted, 18 to 20 frames a second, each 18 to 20 ms (median; p95 34 to 35 ms) after the drag first asked for it. After letting go the last one showed 0, 37 and 14 ms later |
| Play 2 × 20 s | 599 and 601 frames, none skipped, one shown twice, no display frame missed |
| Zoom from 4 px a second to 600 and back: median, p95, worst of 144 frames | 17, 22, 32 ms (a display frame is 17 ms) |
| Delete a word in the transcript: project changed, drawn (median of 5) | 12, 45 ms |
| Undo it: project changed, drawn (median of 5) | 3, 56 ms, with one display frame of 55 ms (69 ms at worst) |
| Export 1080p of 8:56 | 121.9 s, 4.4 times faster than it plays |

The same flow before the changes on this page took 78.8 s to transcribe and 60.5 s for the preview copies; with flash attention alone, 66.7 to 77.2 s to transcribe; with every change before the review fixes, 48.4 s and 38.7 s. Export took 99 to 128 s in every run, as nothing on this page changes it.

What these runs show for the promises of Response time, on this computer and nothing slower: no frame was skipped while playing; zooming drew 95 % of its frames within 22 ms, about one refresh; seeks painted their frame within 57 ms in this run, 65 ms in the slowest earlier one, while no display frame took longer than 20 ms; scrubbing painted 84 to 94 % of the different times the drag asked for across runs, 18 to 20 ms after it asked (p95 37 ms), and the last frame within 37 ms of letting go. Cutting a word shows in 36 to 45 ms, two to three refreshes. Undo keeps the page busy for one display frame of 50 to 60 ms, three to four refreshes. The flow does not measure Play and Pause while the preview waits for a slow frame, nor anything on a slower computer. The pages ran React's development build; the built pages could not be measured, because their content security policy blocks the scripts the test bridge runs.

## Where the time goes

What people wait for on a long project is the work in the background: transcription, export and the preview copies. Profiles were taken with macOS `sample` for 12 s during each job.

- **Transcription**: Whisper's encoder on the GPU, which works on 30 s however short the speech is, about 0.7 s each time. The talk has 68 stretches of speech, many under a second, and each had a pass of its own; now 22 windows and 7 stretches recognised alone make 29. The decoder takes 6 of the 27 s that recognition takes alone; with word times measured beside it, as in the app, it takes 33 s. Measuring word times on the processor goes on beside it and ends about 2 s after it.
- **Export** keeps about 9.5 of the 12 cores busy. x264 at `medium` takes about half of that: alone it encodes this 1080×1920 video at about 300 frames a second, while the whole export makes about 160. Decoding the phone's HEVC in software takes about 15 % (31 s of CPU for 2 minutes of video; on the GPU 3 s), converting colours and rendering the rest. Nuzky's own code takes under 1 %. A video full of graphics was held up elsewhere ("Export of a video full of graphics" below).
- **Preview copies** decode on the GPU of a Mac and encode with x264 at `veryfast`, two parts at once (#152), each encoder on two threads before the change below.
- The debug build took three times as long to transcribe: measure with `NUZKY_REPRO_RELEASE=1`.

## Changes

**Several stretches of speech in one pass** (`crates/analysis/src/windows.rs`). Stretches of up to 28 s together lie in one window with 2 s of silence between them, and Whisper encodes it once. The decoder still writes each stretch on its own and does not hear the speech of the others, so words cannot move between them and a sentence said twice stays twice. As its neighbours in the window change a little what the encoder makes of a stretch, a text counts only when two decodings, which hear different parts of the silence, agree in 94 % of their letters, and when neither leaves out 0.7 s or more of the stretch, as Whisper may stop after a short sentence; a stretch that does not get there is recognised alone, as all were before. A decoding takes about 45 ms, a pass of the encoder 700. That rule, added later, sends few more stretches to be recognised alone: 15 instead of 13 in 12 minutes of Czech and 2 instead of 1 in 9 minutes of English read aloud.

On the graphics card this pays off only with the most accurate model, whose decoder has 4 layers to the encoder's 32. Balanced and Fast decode with as many layers as they encode, so writing each stretch twice took as long as the encoder saved (0.9 to 1.2 times as fast with Balanced, 0.6 to 1.0 with Fast); there they work as before. On the processor every model gains, and recognition there now takes half of the processor's threads, 4 to 8, instead of 4.

**Word times with Apple's matrix product** (`crates/analysis/src/wav2vec2.rs`). On a Mac and an iPhone the word timing model multiplies its matrices with Accelerate, which uses the matrix units of Apple's processors, instead of gemm. Measuring the talk alone takes 9.2 to 10.9 s instead of 21.4 to 30.3 s (three runs each, alternating) with less than half of the processor time, and 12 minutes of Czech 17 and 25 s instead of 51 and 60 s. All 2812 words of both keep their times exactly.

The whole transcription, as the app runs it, before and after both changes, alternating, each run started once at least 80 % of the processor was idle:

| | Before, runs (s) | Median | After, runs (s) | Median | |
|---|---|---|---|---|---|
| Most accurate, 10 min of English talk | 64.9, 65.6, 63.7, 66.3, 65.7 | 65.6 s | 33.4, 34.5, 31.0, 46.9, 34.5 | 34.5 s | 1.9× |
| Most accurate, 12 min of Czech | 132.9, 154.1, 164.8, 132.0, 144.3 | 144.3 s | 64.8, 64.3, 77.0, 55.4, 58.9 | 64.3 s | 2.2× |
| Most accurate on the processor only, the talk | 218.3, 170.9, 171.1 | 171.1 s | 75.0, 74.3, 72.4 | 74.3 s | 2.3× |
| Balanced on the processor only, the talk | 61.7, 61.4, 64.0 | 61.7 s | 31.8, 31.7, 33.0 | 31.8 s | 1.9× |

Recognition alone went from 56.8 to 32.7 s for the talk, from 102.8 to 60.2 s for the Czech, from 152.2 to 66.1 s on the processor and from 41.4 to 24.7 s there with Balanced. "On the processor only" is the same code told not to use Metal, on the same M4 Pro. A slower computer, a graphics card on Windows or Linux and a phone were not measured.

Words wrong on the same recordings, compared with what was said, in lower case without punctuation: 60 sentences a language from [FLEURS](https://huggingface.co/datasets/google/fleurs), read aloud with a second between them, and three takes made from the same sentences, with pauses of half a second to 14 s and short phrases between them, with every sentence said two or three times, and over pink noise 12 dB below the speech. About 40 minutes in all:

| | English, 2358 words: before | after | Czech, 2070 words: before | after |
|---|---|---|---|---|
| Most accurate | 143 | 142 | 421 | 348 |
| Balanced | 201 | 187 | 1091 | 967 |
| Fast | 292 | 276 | 1791 | 1697 |

- Balanced and Fast are counted in windows, as on the processor; on a graphics card they write what they did before.
- With the most accurate model, Czech read aloud went from 170 to 160 words wrong and Czech in noise from 131 to 65. Only Czech sentences said several times got worse, from 78 to 86 of 384: other spellings of words it misheard before too, with no sentence lost. No English take changed by more than 3 words.
- A minute of a fan, hum, clicks and breaths, and a minute of music, give no words, as before.
- Whisper's estimates of when a word starts lie 80 ms (median) and 350 ms (p95) from where the word timing model hears it in English, before and after, and in Czech 90 and 400 ms before, 100 and 430 ms after. In the app both languages are measured in the sound afterwards.
- Words show as soon as their stretch is recognised, the first ones after 2.4 s before and 2.6 s now. Of 3032 words shown, two read otherwise once their times were measured ("35 mm" became "35mm").

What did not work, on the same recordings: shortening what the encoder hears to the length of the speech (`audio_ctx`) made Whisper loop, with more words wrong than were said, and so did giving the decoder recorded silence in place of what is then missing, as Whisper keeps notes about the speech in its silence. Recognising a window as one text was as fast but lost repeated sentences: 154 of 443 words wrong instead of 29.

`cargo test --workspace -- --ignored phrases_in_one_window` checks the accuracy on real Czech speech, quiet and in noise, and on English: each phrase in its place, repeated ones every time, no words in between, and those shown while recognising unchanged at the end. `scripts/speech-models-bench.py words` counts the FLEURS words, with `NUZKY_ANALYZE` naming the build to compare.

**Flash attention for recognition on a Mac** (`crates/analysis/src/speech.rs`). whisper.cpp uses flash attention by default since 1.8, but whisper-rs turns it off unless asked, and Nuzky did not ask. On the Mac's GPU it is now on; other systems keep what they were tested with. Recognition of the 10 minute talk with `nuzky-analyze words --lang en`, run six times each, alternating:

| | Runs (s) | Median |
|---|---|---|
| Before | 56.6, 54.3, 54.7, 49.4, 61.0, 65.9 | 55.7 s |
| Flash attention | 44.5, 52.1, 49.6, 44.6, 46.3, 52.4 | 48.0 s |

Each run with flash attention was faster than the run next to it, 14 % at the median; the load of the computer changed during the runs, so the spread is wide. Each version gave the same 1656 words in all six of its runs. With flash attention 6 of them differ: five in a comma, a full stop or a capital letter, and "reals" became "Reels", as said. In the app, word times are then measured again for languages with a word timing model, so cuts land where the words are heard. Export and preview are untouched. In a test take spoken by espeak, recognition heard "Claude Code" right without the user's names, where it heard "Cloud Code" before; it heard "Nuzky" as "husky" with or without flash attention.

**Word times heard while recognising** (`crates/analysis/src/align.rs`, `restarts.rs`, `crates/mcp/src/transcript.rs`). The word timing model hears each span of words, with its own sound, independently of the others. While Whisper recognises a stretch on a Mac's GPU, the model now hears the spans Whisper has finished, and after recognition it hears the rest four spans at a time, each still on all cores (since 24 December on as many as Accelerate takes on a Mac). Other systems, where Whisper may run on the CPU, and phones, which would hold a second model in memory, keep measuring after recognition, and phones one span after another as before. A span that follows the one before without a pause, where a long run of speech is split, is heard only once the span before is placed, as where it starts depends on that. The model hears with while recognising only once its file passes the same check as when it is loaded for measuring. Measuring the finished transcript takes a span already heard only when its sound is exactly the same, so the words come out the same, byte for byte, in every run below. Measuring word times of the talk alone, nine runs each, alternating:

| | Runs (s) | Median |
|---|---|---|
| One span at a time | 131.3, 49.3, 25.1, 22.4, 25.8, 24.8, 35.3, 25.2, 25.0 | 25.2 s |
| Four at a time | 21.6, 20.9, 20.7, 21.7, 27.8, 46.1, 20.8, 20.1, 20.3 | 20.9 s |

The whole transcription of the talk (`recognise`, as the app runs it), six runs each, alternating:

| | Runs (s) | Median |
|---|---|---|
| Word times after recognition | 64.1, 71.8, 72.5, 63.8, 65.8, 71.1 | 68.5 s |
| Heard while recognising | 47.2, 56.7, 64.2, 54.1, 60.9, 63.6 | 58.8 s |

Measuring after recognition now takes 2 to 6 s instead of 20 to 24 s, but recognition itself takes 43 to 60 s instead of 42 to 48 s while the CPU works beside it; giving the model only half the cores did not change that (57.2, 62.4, 64.7 s). The heavy runs at the start of each table are other work on the computer.

**Preview copies with four encoder threads** (`crates/engine/src/proxy.rs`). Each of the two parts' x264 encoders had two threads, to leave cores to the preview. With four, the copy of the talk took 36.9 and 43.2 s instead of 59.8 and 56.6 s (three: 44.0 and 43.0 s), measured with `nuzky bench --proxy`. Decoding the original for the preview meanwhile takes about a quarter of a core, and four cores stay free. The copies keep the same frames at the same times; only x264's own choices inside the file can differ.

**Preview copies on Windows and on small processors** (`crates/engine/src/media.rs`, `card.rs`, `proxy.rs`). On Windows the copy of H.264 and HEVC is decoded on the graphics card through Direct3D 11 (D3D11VA), and in software when there is no card, it refuses the video or it fails on the way. The video is one part, not two as on a Mac: a decoder of 4K takes about half a gigabyte of the card's memory, and how many an old card holds is unknown. The card's pictures are laid out as the software decoder's before they are scaled, so the copy is the same file, byte for byte. A card that decodes wrongly reports no error, so the first five pictures, and five from a keyframe every 10 s, are compared with the software decoder's, and one sample that differs sends the whole file to software. After a crash the next start keeps off the card, as the crash may have been in its driver. Export decodes in software, as before.

x264 gets half the processor's threads, at most four: four from eight threads on, as the M4 Pro above, two on four threads and one on two.

**No copy has been made on a real card on Windows yet, nor timed there.** What follows ran on Linux: the same code read the pictures of a Radeon RX 6800 XT through VAAPI instead of Direct3D 11, in a test build with the engine optimised as in a release, on a Ryzen 7 5800X3D (8 cores, 16 threads) whose other work kept the load average at 17 to 39. Each clip has 45 Mbit/s 4K or 14 Mbit/s 1080p 10-bit HEVC. Five runs each, alternating, 10 s of 4K and 30 s of 1080p:

| | Time (s) | Median | Processor time, median |
|---|---|---|---|
| 4K, software | 14.9, 13.8, 15.9, 5.4, 9.5 | 13.8 s | 32.4 s |
| 4K, card | 8.9, 9.0, 9.5, 4.0, 8.5 | 8.9 s | 15.0 s |
| 1080p, software | 20.7, 27.9, 20.9, 6.4, 10.4 | 20.7 s | 46.0 s |
| 1080p, card | 17.0, 18.7, 11.8, 6.7, 13.1 | 13.1 s | 32.0 s |

The processor time is the steady number: a card saves half of it at 4K and a third at 1080p, where x264 takes most of the rest. How long a copy takes changed threefold with the other work. A clip that is light to decode gains no time on a processor this fast: 11 s of a 1440p test pattern in 10-bit HEVC took 4.6 s with the card and 3.5 s without, one run each.

To see what is left for the preview, the 1080p clip was also decoded at its own speed while its copy was made, both kept on four processor threads, and frames ready more than 0.2 s late were counted. In software with four x264 threads 21 to 84 % of the frames were late in ten runs (median 52 %), with two 3 to 77 % (median 23 %), fewer in nine of the ten pairs; the copy took no measurably different time. With the card 0 to 70 % were late in five runs (median 40 %), against 63 % for the software runs beside them with two threads.

**Preview copies only where the original does not play smoothly** (`crates/engine/src/plays.rs`). Every HEVC, AV1 and VP9 video and every one above 1080p used to get a copy. Now Nuzky first plays the original as the preview does: four jumps to the frame before a keyframe, the slowest there are, then a second forwards and a second backwards, with as many decoders at once as the timeline shows videos over each other. A jump may take 150 ms, playing forwards half of the time shown and backwards three quarters; a try that fails is repeated once, as other work may have held the processor, and anything slower or unknown gets a copy, as do more than four videos at once and every clip played faster than recorded or on a speed ramp, as only normal speed is tried: 1080p HEVC fell behind at four times the speed, and backwards at double speed. A try took 0.4 to 2.9 s.

Measured on 27 Dec 2026 on Linux on a Ryzen 7 5800X3D (8 cores, 16 threads), where the preview decodes in software as on every system, with ten test patterns with grain of 12 or 20 s: HEVC of 720p, 1080p at 30 (with and without rows that decode in parallel) and 60 frames a second and 4K 10 bit at 30 and 60, H.264 of 1440p and 4K, and VP9 and AV1 of 1080p with a keyframe every 5 s. Imported together into the app they got 7 copies instead of 10, 338 MB instead of 514 MB. The 720p, one 1080p at 30 and the 1440p played from the original; the last is at the limit and got a copy in tries outside the app. With the program kept to two threads, only the 720p did without a copy (the five lightest were tried).

From asking for a frame to having it decoded, dragging over 12 s of video there and back at 6 s of video a second; medians of 5 runs in turns, two at once are two videos over each other:

| | Original, median (range) | p95 | Copy, median (range) | p95 |
|---|---|---|---|---|
| 720p HEVC, plays from the original now | 20 ms (20–21) | 45 ms | 12 ms (12–12) | 17 ms |
| 720p HEVC, two at once | 22 ms (22–23) | 52 ms | 13 ms (13–13) | 19 ms |
| 1080p HEVC, plays from the original now | 36 ms (36–38) | 81 ms | 29 ms (29–30) | 39 ms |
| 1080p HEVC, two at once | 42 ms (40–43) | 102 ms | 31 ms (30–31) | 42 ms |
| 4K 10-bit HEVC, still gets a copy | 104 ms (99–106) | 264 ms | 22 ms (22–22) | 29 ms |

In the app two of the 1080p over each other played from the original, and a third made its copy. Not measured: a Mac, Windows, a computer that is really slow, and footage from a real phone. The results of the long project above are from before this change.

**Preview copies: encoder reuse, priority and scheduling** (`crates/engine/src/proxy.rs`, `crates/core/src/prepare.rs`, `crates/engine/src/plays.rs`, `crates/core/src/jobs.rs`, `src-tauri/src/lib.rs`).

On an Apple M3 Pro (11 cores), a 30 s 4K 30 fps 10-bit HEVC clip copied to 1080p with `GOP=15, bf=0`:

| Encoder | Wall (s) | CPU (s) | Size (MB) |
|---|---|---|---|
| `libx264 veryfast crf 20 bicubic` | 3.66 | 22.04 | 22 |
| `libx264 veryfast crf 20 bilinear` | 3.45 | 17.25 | 17 |
| `h264_videotoolbox` full hardware (`scale_vt`) | 4.68 | 0.60 | 32 |

`bilinear` is now used: it matches `qa_proxy`'s reference filter and measured 22 % less CPU, 23 % smaller files and 6 % less wall time. `h264_videotoolbox` stays off by default: two copies in parallel took 11.52 s on hardware against 5.83 s with `libx264`.

Scaling then still held up everything else: in a profile of a 4K copy the thread that scales was busy all the time, nine tenths of it in swscale, while the decoder waited for it three quarters of the time. On two threads the copy is the same file, byte for byte. 60 s of 4K 30 fps 10-bit HEVC at 45 Mbit/s on an M4 Pro (12 cores), five runs each in turns, beside other work that kept the load average at 6 to 20, engine optimised as in a release:

| | Time (s) | Median | Processor time, median |
|---|---|---|---|
| Bicubic, parts of 2 s | 7.4, 8.3, 9.2, 14.7, 19.1 | 9.2 s | 50.1 s |
| Bilinear, longer parts | 6.0, 7.1, 7.2, 7.6, 8.5 | 7.2 s | 48.0 s |
| and scaling on two threads | 4.7, 5.8, 5.9, 6.5, 6.9 | 5.9 s | 52.7 s |
| on three | 5.1, 5.9, 6.2, 7.2, 7.6 | 6.2 s | 54.1 s |
| on eight | 5.5, 5.7, 5.8, 6.0, 7.8 | 5.8 s | 54.8 s |

1080p HEVC took the same time either way, one run each: x264 takes most of it.

What changed in this pass:

- `crates/engine/src/proxy.rs`: adaptive `part_us` (2 to 10 s, `duration / 4` clamped to that range) cuts encoder teardowns on long clips, with `PARTS_AHEAD` lowered to 2 (about 20 s lookahead). The scaler and its destination frame are reused across parts and rebuilt only when format, size, matrix or range changes, and scaling runs on two threads (below). A `YUV420P` frame already at proxy size (such as 1080p) skips `sws_scale` and goes straight to the encoder.
- `crates/core/src/prepare.rs`: preview copies are ordered open timeline's visible video tracks first (high `at_once` first, then earliest start), then hidden tracks and closed timelines, then unplaced library assets.
- `crates/engine/src/plays.rs`: deterministic failures (missing keyframe info, keyframes over 10 s apart, decoder error or cancellation) skip the second try; timing misses still retry once.
- `crates/core/src/jobs.rs` and `src-tauri/src/lib.rs`: a cancelled preview copy releases its slot immediately, switching projects cancels only proxies for files the next project lacks, and filmstrip decodes are capped at 2 at a time, apart from thumbnails.

## Export of a video full of graphics

An 85 s vertical video for Reels, made by a user: 21 pieces of 1080p HEVC HLG from an iPhone, 159 captions, 19 graphics with the speaker standing in a 3D scene, 15 flat ones with pictures and 11 tracks of sound. It took 115 s to export while only 2 to 3 of the 12 cores were busy: 80 % of the time the processor waited for the graphics card to draw the 955 frames with a 3D scene, 123 ms each. High quality, preset reels, five runs each on an M4 Pro with 83 to 94 % of the processor idle before a run, both alternating with a version in between:

| | Runs (s) | Median |
|---|---|---|
| Before | 112.3, 113.7, 114.6, 115.4, 115.6 | 114.6 s |
| After | 30.9, 32.6, 33.1, 33.2, 35.0 | 33.1 s |

Now x264 takes about three quarters of the processor time, so little is left to gain without changing the file. The most memory it held went from 2.5 to 3.2 GB. Without graphics, at 1080p and Recommended quality (three runs each, alternating): 60 s from the iPhone 16.1 to 13.2 s, 20 s of 4K HEVC 8.6 to 5.3 s, and 60 s of 8-bit H.264 as long as before, 13.2 and 13.1 s.

- **3D scenes draw only what shows** (`crates/engine/src/graphics/three/draw.rs`, `three.wgsl`). Lamps that are off, the shadow of a sky nothing mirrors and a person the scene does not light were worked out in full and then multiplied by zero, and pictures nothing reads were written to memory. Without them 34 frames of the 19 scenes took 1.3 s instead of 4.7 s, every pixel the same.
- **Scenes without shadows, lenses and beams average fewer pictures**: 8, or as many as the fastest thing in them moves pixels, instead of always 32, each still with 4 samples a pixel. The same frames then took 0.4 s, and 0.26 s without the grain on surfaces no lamp lights. They differ from before by a PSNR of 53 dB on average and 46 dB at worst, along edges. Scenes with shadows keep all 32.
- **The next frame is prepared while the card draws one** (`render.rs`, `gpu.rs`), and **flat graphics are drawn up to 8 frames ahead** on three threads (`graphics/ahead.rs`). A phone prepares the next frame too, unless drawing is held ("On a phone" below), and draws no flat graphics ahead, as it has less memory.
- **A Mac decodes H.264 and HEVC on its video chip** (`media.rs`, `worker.rs`), and in software when that fails, also in the middle of a file. For ordinary files its frames are the software decoder's, byte for byte, in 8 and 10 bits, at full and half size, for SDR and HDR; where a file is damaged the two fill in the missing part differently. The chip ignores a crop on the left or at the top and changes the colours of HEVC with transparency without an error, so the first five pictures each decoder reads that are not one colour all over are compared with the software decoder's, and one that differs sends the file to software. Comparing again after every cut made this export 1.5 s longer. Single frames, as for covers, are decoded in software as before. An earlier try was slower, as the colours of 10-bit frames were converted on one thread; now they are on several.
- **The loudness of each track is measured at the same time as the others'** (`export.rs`), and without the peaks nobody reads. The sound of the file is the same.

**The preview of that video no longer turns blocky after a cut** (`crates/preview/src/pace.rs`). The first frame of a graphic takes up to 60 ms to prepare on the processor. The preview blamed the graphics card, dropped to half the size and took 1.5 s to come back. Playing 14 s of it, 21 % of the frames were drawn in fewer pixels before and none in three runs now; with an export beside it 23 to 25 % before and 4 to 6 % now. As many frames were shown, 419 or 420 of 420 alone; beside an export 415 to 419 in two of three runs, and in the first, right after the export started, 307 before and 341 now.

Not measured: Windows, Linux, a slower Mac, and scenes with lamps and shadows, whose frames take about as long as before.

## On a phone

Measured with `scripts/ios/bench.sh` on an iPhone 17 with HEVC HLG from its own camera, 1080 × 1920 at 30 fps, the version before and the one after in turn. The phone was warm to hot (thermal state fair or serious) throughout, and hot it lets jobs rest a third of the time, so a cool one is quicker.

| | Before | After | Processor time |
|---|---|---|---|
| Export, 20 s, SDR | 7.4, 8.8 s | 5.0, 5.0 s | 24 and 30 s to 7 and 8 s |
| Export, 10 s, HDR | 7.3, 10.2 s | 2.6, 3.7 s | 26 and 38 s to 5 and 9 s |
| Eye contact, 20 s of video | 18.7, 19.3, 20.0 s | 9.0, 9.1, 10.1 s | 30 to 31 s to 23 to 25 s |
| Cutting a person out, 10 s of video | 83.9, 92.4, 94.8 s | 40.8, 43.4, 44.8 s | 221 to 250 s to 86 to 95 s |

Cutting the person out took a third of the energy, 71 to 75 J instead of 209 to 236. The exports differ from before by a PSNR of 51 dB (SDR) and 53 dB (HDR) on average and 48 dB at worst.

- **The phone's video chip decodes what an export, the looks for eyes and a person, following an object and measuring the camera's motion read** (`media.rs`). A Mac's did so in an export already and now does for the rest too, where outlines and eyes come out byte for byte the same and exports picture for picture. On Android the pictures are compared with the software decoder's every 10 s of a file. Where the chip fails, or does nothing for 5 s on Android, reading goes on in software from the next frame.
- **The graphics chip converts colours** (`coded.rs`, `planes.rs`): the decoder's pictures go to it as they are, and it hands frames back in the planes the encoder takes. Clips something else looks at, such as those with eye contact or a cut-out, clips played backwards and chips without compute shaders stay with the processor.
- **The next frame of an export is drawn while the last is encoded**, unless drawing is held because the user left the app (`hold.rs`).
- **Core ML runs the person's outline and the face detector on an iPhone's graphics chip** (`crates/vision/src/nets.rs`), once 12 pictures of a size came, as getting it ready takes seconds. The outlines differ by at most 1 of 255 levels.
- **A phone's recogniser of people and chairs looks at every fourth frame instead of every second** (`matte.rs`), while the outline is drawn. Over 300 frames the outlines differ by 0.16 of 255 levels on average, and at worst 0.5 % of a frame's pixels by more than a quarter.

What stays on the processor was slower or failed on the chip: that recogniser took 204 instead of 166 ms, the look for what a person holds (about 5 s, once for every 6 s of video) ran out of the memory iOS gives an app, and Core ML refuses the face landmarks model or runs it three times slower. Following an object was not tried there. Timing words during recognition, as a Mac does, left captions of 145 s of speech as slow (49.9 and 56.9 s without, 52.6 and 55.2 s with it) for a third more processor time. Reading and blending outlines on more cores did not shorten the cut-out either.

An 85 s video with the person in 19 graphics needs 64 s of their outline, which takes 5.6 minutes once, with what they hold; 30 s of it then export in about 20 s.

On Android only an emulator was used, which has no hardware decoders to time. Exports come out right there, also when a decoder gets stuck or stops before the end of the file, one that starts to decode wrongly is noticed at the next check, and 10-bit pictures from MediaCodec equal the software decoder's sample by sample (60 frames of AV1). The models run on the processor.

## Not changed

- x264 at `veryfast` would take about a third off an export by the shares above, but changes the file.
- Seeking, scrubbing, playing and zooming already show their frame within one to four refreshes of the display.

## Hardware encoding on Linux

AMD and Intel graphics encode through VA-API. **Run** on 1 January 2027 on a Radeon RX 6800 XT and a Ryzen 7 5800X3D, Mesa 26.3 and FFmpeg 9.1, a debug build, whose engine is optimised.

36 s of 1080 × 1920 at 30 frames a second, two talking heads and a reel, at Balanced. Three exports each in turns, the fastest and the slowest, as other work kept the processor busy:

| | Time | Processor time | File |
|---|---|---|---|
| H.264, software | 10.1 to 18.6 s | 68 to 74 s | 6.2 MB |
| H.264, the card | 7.0 to 12.4 s | 21 to 25 s | 7.0 MB |
| HEVC, software | 17.8 to 35.8 s | 123 to 132 s | 3.9 MB |
| HEVC, the card | 7.5 to 18.2 s | 21 to 27 s | 4.0 MB |

8 s of HDR took 13 to 15 s both ways, as drawing it takes longer than encoding it, but 31 instead of 62 s of the processor.

**The picture.** Four clips of 4 s exported by Nuzky, measured with VMAF against the same export in ProRes 422 HQ; size in kB and VMAF:

| | close head | talking head | head far away | nearly still |
|---|---|---|---|---|
| H.264 Balanced, software | 1901, 94.4 | 1708, 94.4 | 494, 95.6 | 327, 96.4 |
| H.264 Balanced, the card | 1684, 95.4 | 1852, 96.8 | 695, 97.0 | 218, 95.4 |
| H.264 at 4 Mbps, software | 1830, 94.1 | 1804, 94.2 | 1642, 96.8 | 845, 96.8 |
| H.264 at 4 Mbps, the card | 1463, 94.4 | 1507, 95.8 | 1065, 97.0 | 1023, 95.5 |
| HEVC Balanced, software | 756, 93.1 | 661, 94.0 | 319, 95.5 | 174, 95.4 |
| HEVC Balanced, the card | 978, 92.6 | 1054, 94.3 | 398, 95.2 | 104, 92.8 |
| HEVC at 4 Mbps, software | 1875, 95.6 | 1847, 96.2 | 1666, 97.3 | 894, 96.3 |
| HEVC at 4 Mbps, the card | 2092, 95.5 | 2127, 96.4 | 1542, 97.2 | 718, 95.6 |

So the card's H.264 keeps the picture of x264 at `medium` in a file of about the same size, and its HEVC takes up to 1.6 times the file of x265 at Balanced, but is as good at the same 4 Mbps. That took two changes from how the other hardware encoders are run (`encoder.rs`):

- **A quality instead of a bit rate.** Given an average and a peak, AMD's encoder stops at a quality of its own: asked for 4 Mbps of H.264 it wrote 0.3 to 2.2 and lost up to 5 VMAF to x264. Now it keeps one quantizer, 18, 20 and 25 for the three qualities in H.264 and 22, 26 and 29 in HEVC, and a finer one for the keyframes, which still shots show for seconds: that is worth 1.2 VMAF there and 3 to 8 % of the file elsewhere.
- **A constant bit rate where the user sets one**, without the empty data the encoder fills it up with, half of the file for a still picture.

Intel graphics were not measured.

## The preview under stacked looks

Stabilization, Enhance, a chroma key, a cut out object, masks and effects are drawn on the graphics card for every frame, and people put several on one clip. This part records what they cost in the preview, how it keeps up on a weak card, and how to measure it again:

```sh
cargo run --release -p nuzky-preview --example preview_stacks
```

It takes about four minutes, needs FFmpeg with x265 on the `PATH` and writes `bench.json` beside its media in `tmp-test/preview-stacks-<hash>/`. With names after `--`, such as `-- heart everything`, it measures only the scenarios whose name holds one of them. Run it while nothing else uses the computer.

**What it draws.** Two clips of 5 s as a phone records them, stored sideways, shaken by hand, with grain: 1080p HEVC 8 bit SDR at 12 Mbit/s and 4K HEVC 10 bit HLG at 40 Mbit/s. They play from their preview copies, as they do once those are made, on a 1080 × 1920 canvas in the largest preview, 720 × 1280. Stand-ins for the models make the outlines and the enhanced copy, so nothing is downloaded. For each scenario it reports the time to draw a whole frame while playing and the part of it on the GPU; for the stacks it also runs the preview itself: frames that came in time, how high they were drawn, how fast the sound went, how long the picture took after Pause, and how many pictures followed 60 edits sent in a second, as a dragged slider sends them.

**A weaker card.** `GPU ÷ 4` and `GPU ÷ 16` draw every frame 4 and 16 times on this computer's GPU before it is read back, so arithmetic, texture reads and memory traffic all grow by as much. By the makers' figures the M4 Pro's 16 cores compute about 6.5 TFLOPS and read 273 GB/s. An Intel Iris Xe with 96 units has 1.7 to 2.3 TFLOPS, about 4 times less. An Intel UHD 620, common in older office laptops, has 0.4 TFLOPS, about 16 times less, and shares about 38 GB/s with the processor, 7 times less. What this does not show: another driver and its shader compiler, a slow processor, a laptop that slows down when hot, and the way to a card with its own memory. **Nothing was measured on a real Windows laptop yet.** In a debug build of the app `NUZKY_TEST_SLOW_GPU=16` does the same to its preview.

### What a frame costs

The part of a frame on the GPU, in ms, drawn whole. MacBook Pro with an Apple M4 Pro, macOS 27.2.1, December 2026. Rows with a range are the median of five runs of each version, alternating, with the lowest and highest; the others changed only within the noise and are one run of the new version. Other work ran on the computer at times, which is why the ranges are wide; the versions ran in turns so it reached both.

| 4K clip | GPU ÷ 1 before | GPU ÷ 1 after | GPU ÷ 16 before | GPU ÷ 16 after |
|---|---|---|---|---|
| Plain, stabilized, adjusted with a LUT, enhanced (1080p), chroma key, object cut out, 8 circle masks | | 2 to 3 | | 3 to 14 |
| Background blurred behind the person | | 4 | | 12 |
| One heart mask | 5.0 (3 to 8) | 2.9 (3 to 5) | 27 (26 to 48) | 9 (7 to 13) |
| One drawn mask, 64 corners | 4.0 (3 to 6) | 2.2 (2 to 3) | 28 (26 to 49) | 8 (7 to 16) |
| Eight heart masks | 12.2 (12 to 15) | 3.0 (3 to 8) | 190 (166 to 227) | 22 (22 to 45) |
| Eight drawn masks | 14.5 (12 to 15) | 3.4 (3 to 6) | 208 (166 to 234) | 30 (29 to 58) |
| Effect: Film grain, Old film, VHS | | 3 to 4 | | 9 to 36 |
| Effect: Blur, Glow | | 3 to 6 | | 29 to 71 |
| Glow on a clip scaled to 110 % | 14.3 (8 to 16) | 7.4 (7 to 14) | 193 (109 to 234) | 99 (92 to 187) |
| Glow on a clip scaled to 200 % (three runs) | 10.5 (10 to 13) | 6.2 (5 to 8) | 121 (120 to 123) | 34 (34 to 35) |
| Object cut out over a blurred background, 2 hearts, adjusted, caption | 7.8 (5 to 9) | 4.7 (3 to 5) | 52 (52 to 92) | 11 (11 to 14) |
| Glow, Film grain and Light leak at 110 %, an adjustment layer with VHS, caption | 11.4 (11 to 21) | 11.1 (11 to 14) | 189 (154 to 278) | 164 (152 to 217) |
| Everything: stabilized, keyed, adjusted, 8 hearts, 3 effects, a layer with 2 more, a second clip | 25.0 (25 to 35) | 15.0 (15 to 15) | 393 (362 to 450) | 219 (214 to 245) |

The 1080p clip took the same within the noise, as both play from a copy of the same size, but for effects on its own picture: 21 to 53 ms of Glow on GPU ÷ 16 against 29 to 68 ms.

Two things cost most. A **mask drawn by corners** measured every pixel against each of its 64 sides. **Effects** draw at the size of the canvas, not of the preview, so they look as in the export, and at twice that each way on a clip scaled up at all: 8 million pixels an effect for a preview of 0.9 million. The rest, video included, is cheap even on the weakest card here.

### What plays

The stacks above in the preview itself, 4K, median of five runs of each version, alternating:

| | Frames a second in time, of 30 | | Pictures for 60 edits in a second | | First picture, then the whole one after Pause | |
|---|---|---|---|---|---|---|
| | before | after | before | after | before | after |
| Object cut out, 2 hearts: ÷ 4 | 30 | 30 | 56 | 59 | 91 ms | 75 ms |
| ÷ 16 | **0** | **30** | 18 | 58 | 154 ms | 98 ms |
| 3 effects and a layer: ÷ 4 | **0** | **30** | 23 | 58 | 135 ms | 90, 302 ms |
| ÷ 16 | **0** | **30** | 5 | 56 | 310 ms | 124, 447 ms |
| Everything: ÷ 1 | 30 | 30 | 37 | 58 | 135 ms | 102, 104 ms |
| ÷ 4 | **0** | **30** | 9 | 47 | 183 ms | 123, 354 ms |
| ÷ 16 | **0** | **30** (28.7 to 30.7) | 2 | 23 | 623 ms | 124, 501 ms |

A stabilized talk with a blurred background and a green screen with Glow played 30 frames in time on all three before and after. The sound kept its speed (1.00x) in every run of both versions, as it has its own thread. The frames after were drawn 720 × 1280 with coarser effects, only everything at ÷ 16 smaller, 448 to 896 high. About 70 ms of every pause is closing the sound output, which did not change. The whole picture comes later than before where a simpler one is shown first, because it waits 150 ms for the next edit.

### Changes

**Masks look only at the sides near each pixel, in the preview** (`crates/engine/src/gpu.rs`). The mask is cut into 64 bands, and the processor notes for each which sides a point in it could be near enough to for its edge to show; the shader measures only those, two to eight instead of 64. The export keeps measuring all of them: the shader compiler rounds the shorter way differently, which moved a few pixels in a frame by one level of 255. The preview shows that difference, the export has none.

**Effects are not drawn where the picture ends**, in the preview and the export. The last effect of a clip, and shrinking its picture, skip what lies outside the canvas. A clip that reaches far past it, as a wide video filling a vertical canvas does, gains the most. Every pixel stays the same.

**The preview draws simpler frames when it cannot keep up** (`crates/preview/src/pace.rs`). It times each frame on the GPU. When two in a row, or one by far, take more than four fifths of the time to the next frame, less what preparing the frame took but never less than half of it, the following ones are drawn with effects at the size they show at, then at half of it, then the whole picture at 70, 50 and 35 % of its size; how far it goes is worked out from what the frame draws. After half a second in time it tries one step more detail, and less and less often while that fails. Paused, a picture that took longer than 50 ms is drawn simply first, and whole after 150 ms without a change. Video keeps being read at full size throughout, as another size would start its decoder over. There is no setting. The same code runs on the phone.

**The export is unchanged.** Nine exports of the scenarios above, SDR, 1 s each, came out of both versions as the same files, byte for byte; so did 392 single frames in SDR and HDR with the clip in place, scaled, turned and far outside the canvas. A test draws effects with and without what the canvas leaves out and compares every pixel, in both ranges.

### Not changed

- A whole frame of heavy effects still takes 0.1 to 0.3 s on GPU ÷ 16. An edit made exactly then waits for it once; a frame on the GPU cannot be interrupted without giving up the device.
- Before the preview copies are made, video plays from the recorded file. This computer decodes both clips in time, so what a slow processor does with them was not measured.
