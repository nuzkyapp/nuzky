## Place a sponsor segment

A sponsor read recorded apart, often after the outro, goes where it interrupts the video least. When the user or the deal names a place, use it.

### Where

- Where one topic ends and the next begins, in the first half of the video, after the opening has made its promise; never inside a sentence, a story or an argument.
- The segment starts with its lead-in line and ends with its last word, so the video before it leads into it and the video after it picks up its own topic again.

### Make it

After the cuts and before `build_captions`, inside a run:

1. Find the quiet place before the segment's first word, after its last word and at the chosen break with `quiet_point`. As for a hook (cold-open), only the main-track clip, its detached sound, captions and music kept in place may play across these points; else choose other points.
2. `splitClip` the main-track clip and its detached sound at each point unless a cut already is there, the latest point first.
3. In one `apply_edits` batch, `pasteClips` the segment's pieces, without captions and music, at the break, then `deleteClips` the original pieces, which takes their time and their captions out of the video.
4. The move can leave two pauses meeting where the segment was: shorten them with `edit_transcript` without deletions.
5. When the video has captions already, caption the moved segment with `build_captions(clip_ids: [its main-track clips])` and give them the look of the others with `pasteAttributes`.

### Check it

Hear the joins at both ends of the segment and where it was with get_waveform, and read the sentences around them with get_transcript. Tell the user where it went and the next best place.
