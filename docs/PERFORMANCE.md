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

The flow imports them, waits for the preview copies, transcribes the talk with the most accurate model, removes retakes and pauses, makes captions, and puts 12 b-roll clips and pictures, 3 titles and a song with its beats on top: 8:56 long, 48 pieces of talk, 41 captions and 105 clips on 5 tracks. Then it measures:

| Key | What a person waits for |
|---|---|
| `preview_copies_s` | Import until the three phone videos have their lighter preview copies |
| `transcribe_s`, `transcribe_phases` | Transcribe until the words show, and when each step of the job started |
| `open_ms` | Opening the project from another one: `shown` until the timeline draws its clips, `first` until the preview paints, `strips` until every video has its filmstrip. 4 opens |
| `seek_ms` | A jump to a random time until its frame is painted, and the longest display frame meanwhile. 24 seeks |
| `scrub` | Dragging the playhead along the ruler for 3 s, 6 s of video a second, with the preview copies (H.264) ready: seeks the drag makes a second, frames of different times painted a second, how long each takes to show after the drag first asked for its time, and how long the last one takes after letting go. 3 drags |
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
| Transcription of 10 min | 53.4 s: recognition 50.3 s, then word times 2.6 s |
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

- **Transcription**: recognition is 2/3 of the job. 89 % of its samples wait for the GPU in Whisper's encoder (`whisper_encode_internal`), while the CPU is nearly idle. Nuzky recognises each stretch of speech the voice detector finds on its own, so the words of one stretch never drift into the next, and Whisper's encoder works on a full 30 s window each time: the talk has 68 stretches, many under a second, so the encoder runs more than three times as often as 10 minutes of speech would need. Measuring word times with the wav2vec2 model on the CPU is the other third: its matrix products kept about 8 cores busy, with threads waiting between them.
- **Export** keeps about 9.5 of the 12 cores busy. x264 at `medium` takes about half of that: alone it encodes this 1080×1920 video at about 300 frames a second, while the whole export makes about 160. Decoding the phone's HEVC in software takes about 15 % (31 s of CPU for 2 minutes of video; on the GPU 3 s), converting colours and rendering the rest. Nuzky's own code takes under 1 %.
- **Preview copies** decode on the GPU of a Mac and encode with x264 at `veryfast`, two parts at once (#152), each encoder on two threads before the change below.
- The debug build took three times as long to transcribe: measure with `NUZKY_REPRO_RELEASE=1`.

## Changes

**Flash attention for recognition on a Mac** (`crates/analysis/src/speech.rs`). whisper.cpp uses flash attention by default since 1.8, but whisper-rs turns it off unless asked, and Nuzky did not ask. On the Mac's GPU it is now on; other systems keep what they were tested with. Recognition of the 10 minute talk with `nuzky-analyze words --lang en`, run six times each, alternating:

| | Runs (s) | Median |
|---|---|---|
| Before | 56.6, 54.3, 54.7, 49.4, 61.0, 65.9 | 55.7 s |
| Flash attention | 44.5, 52.1, 49.6, 44.6, 46.3, 52.4 | 48.0 s |

Each run with flash attention was faster than the run next to it, 14 % at the median; the load of the computer changed during the runs, so the spread is wide. Each version gave the same 1656 words in all six of its runs. With flash attention 6 of them differ: five in a comma, a full stop or a capital letter, and "reals" became "Reels", as said. In the app, word times are then measured again for languages with a word timing model, so cuts land where the words are heard. Export and preview are untouched. The test take of `tests/e2e/names.py` now hears espeak's "Claude Code" right without the user's names, where it heard "Cloud Code" before; the flow now corrects "Nuzky", which recognition hears as "husky" with or without flash attention, and the user's saved "Nůžky" fixes in the next transcript.

**Word times heard while recognising** (`crates/analysis/src/align.rs`, `restarts.rs`, `crates/mcp/src/transcript.rs`). The word timing model hears each span of words, with its own sound, independently of the others. While Whisper recognises a stretch on a Mac's GPU, the model now hears the spans Whisper has finished, and after recognition it hears the rest four spans at a time, each still on all cores. Other systems, where Whisper may run on the CPU, and phones, which would hold a second model in memory, keep measuring after recognition, and phones one span after another as before. A span that follows the one before without a pause, where a long run of speech is split, is heard only once the span before is placed, as where it starts depends on that. The model hears with while recognising only once its file passes the same check as when it is loaded for measuring. Measuring the finished transcript takes a span already heard only when its sound is exactly the same, so the words come out the same, byte for byte, in every run below. Measuring word times of the talk alone, nine runs each, alternating:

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

## Not changed

- Recognising several short stretches of speech in one encoder window would save most of the encoder's work, but it changes what Whisper hears together, and so the transcript.
- Export keeps its output exactly as it is. Decoding the phone video on the GPU for export, with its frames laid out as the software decoder's, gave the same frames, byte for byte, but 2 minutes took 27.0 and 34.5 s instead of 22.5 and 23.9 s: FFmpeg hands the GPU's decoder one frame at a time. x264 at `veryfast` would take about a third off by the shares above, but changes the file.
- Seeking, scrubbing, playing and zooming already show their frame within one to four refreshes of the display.
