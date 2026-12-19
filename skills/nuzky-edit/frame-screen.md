## Frame a screen recording on what matters

A screen recording on a vertical canvas, or with small text, cannot be read on a phone. Frame it on the window or the part being used, and move the framing when the work moves. When the whole screen matters, such as a layout overview, show it whole with `reframe` layout `fade` instead (Wide footage for a reel).

### Where the framing changes

Read the transcript and look at the frames (`frame_sheet` of the clip): the framing follows what the speaker talks about and works in, and changes on a cut between sentences, never inside one. A part that stays on screen for a while keeps one framing.

### A recording made in Nuzky

Record screen in the app keeps where the pointer was and where it clicked. `zoom_on_clicks(dry_run: true)` lists the clips of such recordings with their clicks and the zooms it would make; inside a run `zoom_on_clicks(run_id)`, or with `clip_id` for one clip, zooms in where the user clicked, pans between clicks close together and follows the pointer between zooms on a picture that fills the frame. A clip the user places zooms by itself; one you place with `addClip` does not, so call it. `reframe` to 9:16 does the same for such clips, so on a vertical video reframe first and only adjust the zooms after. Drop a zoom that shows nothing worth reading, such as a click on an empty desktop, by calling again with `at_us` of the clicks to keep. The steps below are for other recordings.

### In Nuzky

Inside a run, `splitClip` the main-track clip where the framing changes, at a `quiet_point`. For each piece, find the box of the part in use: `track_object` with a few English words ("terminal window", "code editor") gives it where the scene model is installed, else read it off a frame. Then `follow_object(run_id, clip_id, at_us, box)` on the piece: on a vertical canvas the picture fills the frame and keeps that part in view. On a canvas the shape of the recording it answers NO_ROOM: zoom in first with `updateClip` `transform.scale`, as far as the text stays sharp.

### Check it

`inspect_frames(times_us, safe_area: true)` in every piece: the text being talked about is whole, readable and inside the safe area. follow_object fills the frame and centres the box, so a part wider than the frame shows at that size is cut: show that piece whole instead: `setKeyframes` with no keyframes and an `updateClip` transform of scale 1, which fits the whole picture inside the frame.
