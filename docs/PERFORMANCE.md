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
| `scrub` | Dragging the playhead along the ruler for 3 s: frames painted a second, how long a frame takes to show after the playhead reaches its time, and how long the last frame takes after letting go. 3 drags |
| `play` | 20 s of playing where b-roll, pictures and captions come and go: frames painted, skipped, shown twice, and display frames the page missed. 2 runs |
| `zoom` | Ctrl + wheel from the widest zoom to the closest and back, a notch a display frame: how long those frames took. 2 sweeps |
| `transcript_cut_ms`, `transcript_undo_ms` | Delete on a word of the transcript, and Undo, until the project has changed (`applied`) and the next display frame (`drawn`). 5 each |
| `export_s` | 1080p export of the whole project at Recommended quality |

The checks only say that the measured work happened, as every seek painting the frame asked for and the export being as long as the project. Times depend on the computer and what else it does, so they are reported, not checked.

## Results

MacBook Pro with an Apple M4 Pro (12 cores, 24 GB), macOS 27.2.1, December 2026. Other work kept its CPU and GPU busy during every run (load average 2 to 35 of 12 cores), so single numbers vary by a third between runs; the preview copies took 60 s in one run and 114 s in the next. Each column is one run.

| | Debug build | Optimised | Optimised, flash attention |
|---|---|---|---|
| Preview copies of 10 min HEVC | 61.5 s | 60.5 s | 113.8 s |
| Transcription of 10 min (recognition + word times) | 251 s | 78.8 s | 77.2 s (50.2 + 27.0) |
| Remove retakes and pauses, captions | 0.1 s | 0.1 s | 0.1 s |
| Open: clips drawn, first frame, filmstrips | 34, not measured, 562 ms | 38, 47, 513 ms | 52, 59, 510 ms |
| Seek: median, p95, worst | 24, 34, 90 ms | 17, 33, 38 ms | 41, 48, 63 ms |
| Scrub: frames a second, delay median, p95 | 55, 35, 85 ms | 52, 37, 85 ms | 51, 49, 85 ms |
| Play 2 × 20 s: frames skipped | 0 | 0 | 0 |
| Zoom: median, p95 frame | 17, 19.5 ms | 17, 19.5 ms | 17, 19 ms |
| Transcript Delete: applied, drawn | not measured | not measured | 9, 35 ms |
| Transcript Undo: applied, drawn | not measured | not measured | 3, 54 ms |
| Export 1080p of 8:56 | 102 s | 118 s | 101 s |

On this computer the long project keeps the promises of Response time: no frame was skipped while playing, zooming kept 95 % of frames within about one 60 Hz refresh (19.5 ms at most, the measured refresh was 17 ms), 95 % of seeks painted their frame within 48 ms, three refreshes, and in the optimised runs no display frame took longer than 19 ms while seeking. Cutting a word took two refreshes until the timeline and transcript showed it, Undo three. A slower computer was not measured.

## Where the time goes

What people wait for on a long project is the work in the background: transcription, export and the preview copies. Profiles were taken with macOS `sample` for 12 s during each job.

- **Transcription**: recognition is 2/3 of the job. 89 % of its samples wait for the GPU in Whisper's encoder (`whisper_encode_internal`), while the CPU is nearly idle. Nuzky recognises each stretch of speech the voice detector finds on its own, so the words of one stretch never drift into the next, and Whisper's encoder works on a full 30 s window each time: the talk has 68 stretches, many under a second, so the encoder runs more than three times as often as 10 minutes of speech would need. Measuring word times on the CPU is the other third.
- **Export**: 59 % of the busy CPU samples are in the x264 encoder, 18 % converting colours in swscale and 14 % in libavcodec. Nuzky's own code takes under 1 %. Export is as fast as x264 at its quality setting, so it can only become faster with settings that change what the file looks like.
- **Preview copies** decode on the GPU and encode with x264 at `veryfast`, two parts at once (#152); they were made 5 to 10 times faster than the video plays.
- The debug build took three times as long to transcribe: measure with `NUZKY_REPRO_RELEASE=1`.

## Changes

**Flash attention for recognition on a Mac** (`crates/analysis/src/speech.rs`). whisper.cpp uses flash attention by default since 1.8, but whisper-rs turns it off unless asked, and Nuzky did not ask. On the Mac's GPU it is now on; other systems keep what they were tested with. Recognition of the 10 minute talk with `nuzky-analyze words --lang en`, run six times each, alternating:

| | Runs (s) | Median |
|---|---|---|
| Before | 56.6, 54.3, 54.7, 49.4, 61.0, 65.9 | 55.7 s |
| Flash attention | 44.5, 52.1, 49.6, 44.6, 46.3, 52.4 | 48.0 s |

Each run with flash attention was faster than the run next to it, 14 % at the median; the load of the computer changed during the runs, so the spread is wide. Each version gave the same 1656 words in all six of its runs. With flash attention 6 of them differ: five in a comma, a full stop or a capital letter, and "reals" became "Reels", as said. In the app, word times are then measured again for languages with a word timing model, so cuts land where the words are heard. Export and preview are untouched.

## Not changed

- Recognising several short stretches of speech in one encoder window would save most of the encoder's work, but it changes what Whisper hears together, which this page has no way to check for accuracy yet.
- Converting colours for export on the GPU would take most of swscale's 18 %, at the cost of exported pixels that differ slightly from today's.
