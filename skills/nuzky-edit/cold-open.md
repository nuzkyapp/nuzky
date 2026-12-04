## A hook from later in the video

A hook, or cold open, plays a moment from later in the video first, so the viewer knows within seconds why to stay. Make one when the user asks for a hook or a cold open, or the creator's style opens on one. Which moment opens the video is the user's call.

### A good one

- It works with no setup and promises what the video delivers without giving its payoff away: a surprising result, a bold claim, a question, the moment something works or breaks.
- It is a sentence or two, a few seconds, from a sentence's first word to the end of one. When it needs its picture to land, such as a result on screen, that picture is in it too.

### Suggest it

Offer the best one or two as choices (A decision that is the user's), each with its words, where it is and in a sentence why it pulls a viewer in, and no hook as the last choice. Put nothing in front before they pick; when they name a moment themselves, use that one. The moment stays in its place later in the video as well; move it only when the user asks. Add no title, music or effect to the hook unless asked.

### Make it

After the cuts and before `build_captions`, inside a run:

1. Find the quiet place before the moment's first word and after its last with `quiet_point`. Check with `get_state(range: …)` around each point that only the main-track clip, its detached sound, captions and music kept in place play across it; where B-roll, a title or a sticker does, move that point to where it starts or ends when that is quiet too, else offer another moment.
2. `splitClip` the main-track clip and its detached sound at both points unless a cut already is there, the later point first.
3. Copy the pieces between, without captions and music kept in place, to the start with `pasteClips` at `atUs` 0 (Repeat, restyle and replace clips).
4. When the video has captions already, caption the hook with `build_captions(clip_ids: [its main-track clips])`, then give them the look of the captions after them with `pasteAttributes`, as in step 7 of Cut slips and pauses.

### Check it

Hear both joins with get_waveform as in Cut slips and pauses, and compare `inspect_frames` of the hook with the same moment later: the picture, overlays and captions must look the same.
