## Match colour across clips

Clips from different cameras, rooms or times of day should look like one video. Matching evens out differences; it is not a new look nobody asked for. Adjust and LUTs are set as in Split screen and one look over several clips, log footage as in Log footage and what is behind a person.

### What to match

- The reference is the main camera's best-exposed clip, or the look the user or the creator's style names.
- Log footage gets its log profile first; a wrong profile looks too dark, too bright or tinted.
- Then exposure, then white balance (`temperature`, `tint`), then contrast and saturation, judged on skin and on things that are white or grey.

### How

- Look at the clips side by side: `frame_sheet` of each, or `inspect_frames` at one time in each.
- Change each clip's `adjust` with `updateClip`, starting from its own values, since `adjust` replaces all of them, in small steps, then look again. `pasteAttributes` would also copy crop, shape and motion, so use it only between clips of the same camera that should look the same in every way.
- A LUT the user chose stays; only its strength may change.

### Check it

`inspect_frames` on both sides of every cut between clips of different sources: skin and whites must read alike.
