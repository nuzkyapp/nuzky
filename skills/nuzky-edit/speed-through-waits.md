## Speed through waits in a screen recording

A wait where nobody speaks while the screen shows work going on, such as a build log scrolling, an install, a progress bar or a page loading, plays fast instead of being cut, so the viewer sees time pass and the result arrive.

### Which waits

- Find them among the long `pauses` of get_transcript and in the time before the first word and after the last, before `edit_transcript`, which would shorten that silence like any pause. A recording without speech has no words: its frames alone give where the work starts and where the result appears, and nothing after the speed-up works with the transcript. In a rough cut they come first, in the run the cut then uses, and get_transcript is read again after them.
- Judge each by its frames, with `frame_sheet` or `inspect_frames(times_us)` spread over it, since `activity` barely moves when only text changes. Lines scrolling, a bar growing or a page filling in is work on screen. A screen that stays the same is better cut: leave it to edit_transcript.
- Speed one up only when `get_state(range: …)` over it shows one main-track clip that plays its own sound or none, with nothing over it but text and music kept in place. Under detached sound, a voice-over, a webcam overlay or a sound effect, leave it to edit_transcript and tell the user which of those waits its dry run's ranges shorten and which stay, and why none plays fast.

### How fast

- About 3 to 5 s on screen whatever its length, at most 10x. From a wait that 10x still leaves much longer, cut a stretch out of its middle, where the screen changes least, with `splitClip` at both its ends and `deleteClips`.
- Never speed up speech. The result plays at normal speed and stays on screen until the speaker talks.
- Muted: keyboard clatter and fans played fast only distract.

### In Nuzky

Inside a run, before `edit_transcript`:

1. `splitClip` the main-track clip at the points of these three that the wait has, the latest first, as the left piece keeps the clip's id: just before the speaker talks again, just before the result appears, and after the last word before the wait, or where the work starts in a recording without speech. The wait and the result are then pieces of their own without words, which edit_transcript leaves as they are.
2. One `updateClip` of the wait with `speed` and `volume` 0 (Freeze, speed, slow motion and reverse).
3. With speech, read get_transcript again and go on with the cut in the same run.

### Check it

`inspect_frames` in the fast wait and on the result, and get_waveform over the joins with speech.
