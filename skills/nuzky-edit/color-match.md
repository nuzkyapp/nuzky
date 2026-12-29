## Match colour across clips

Clips from different cameras, rooms or times of day should look like one video. Matching evens out differences; it is not a new look nobody asked for. Adjust and LUTs are set as in Split screen and one look over several clips, log footage as in Log footage and LUTs.

### What to match

- The reference is the main camera's best-exposed clip, or the look the user or the creator's style names.
- Log footage gets its log profile first; a wrong profile looks too dark, too bright or tinted.
- Then exposure, then white balance (`temperature`, `tint`), then contrast and saturation, judged on skin and on things that are white or grey.

### How

- Look at the clips side by side: `frame_sheet` of each, or `inspect_frames` at one time in each.
- Change each clip's `adjust` with `updateClip`, starting from its own values, in small steps, then look again. `pasteAttributes` would also copy crop, shape and motion, so use it only between clips of the same camera that should look the same in every way.
- A LUT the user chose stays; only its strength may change.

### A mood, when they ask for one

A look comes after the matching, never in place of it: first the exposure and white of each clip, then the same mood on all of them. Change two or three values by 0.1 to 0.3, such as `temperature` up and `highlights` down for a warm evening, `temperature` and `saturation` down for a cold one, `contrast` up and a little `vignette` for a dark one. Skin stays the colour of skin and dark parts keep their detail; else take half of it. A LUT or a style the user has goes before values of yours.

### Check it

`inspect_frames` on both sides of every cut between clips of different sources: skin and whites must read alike.
