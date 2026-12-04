## Place a sponsor segment

A sponsor read recorded apart, often after the outro, goes where it interrupts the video least. When the user or the deal names a place, use it.

### Where

- Where one topic ends and the next begins, in the first half of the video, after the opening has made its promise; never inside a sentence, a story or an argument.
- The segment starts with its lead-in line and ends with its last word, so the video before it leads into it and the video after it picks up its own topic again.

### Make it

After the cuts and before `build_captions`, inside a run:

1. Find the quiet place before the segment's first word, after its last word and at the chosen break with `quiet_point`. Check with `get_state(range: …)` around each point that only the main-track clip, its detached sound and music kept in place play across it; where a caption, B-roll, a title or a sticker does, move that point to where it starts or ends when that is quiet too, else ask the user.
2. `splitClip` the main-track clip and its detached sound at each point unless a cut already is there, the latest point first.
3. In one `apply_edits` batch, `pasteClips` the segment's pieces with what starts over them, its captions and their translations included but not music kept in place, at the break, then `deleteClips` the original pieces, which takes their time out of every track that follows the main track. The captions keep the user's own edits.

### Check it

Hear the joins at both ends of the segment and where it was with get_waveform, and read the sentences around them with get_transcript. Where it was, the pauses before and after it now meet: tell the user when they play as one long pause. Tell the user where it went and the next best place.
