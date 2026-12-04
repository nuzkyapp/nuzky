## Frame a screen recording on what matters

A screen recording on a vertical canvas, or with small text, cannot be read on a phone. Frame it on the window or the part being used, and move the framing when the work moves. When the whole screen matters, such as a layout overview, show it whole with `reframe` layout `fade` instead (Wide footage for a reel).

### Where the framing changes

Read the transcript and look at the frames (`frame_sheet` of the clip): the framing follows what the speaker talks about and works in, and changes on a cut between sentences, never inside one. A part that stays on screen for a while keeps one framing.

### In Nuzky

Inside a run, `splitClip` the main-track clip where the framing changes, at a `quiet_point`. For each piece, find the box of the part in use: `track_object` with a few English words ("terminal window", "code editor") gives it where the scene model is installed, else read it off a frame. Then `follow_object(run_id, clip_id, at_us, box)` on the piece: on a vertical canvas the picture fills the frame and keeps that part in view. On a canvas the shape of the recording it answers NO_ROOM: zoom in first with `updateClip` `transform.scale`, as far as the text stays sharp.

### Check it

`inspect_frames(times_us, safe_area: true)` in every piece: the text being talked about is whole, readable and inside the safe area. follow_object fills the frame and centres the box, so a part wider than the frame shows at that size is cut: show that piece whole instead: `setKeyframes` with no keyframes and an `updateClip` transform of scale 1, which fits the whole picture inside the frame.
