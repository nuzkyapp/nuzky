## Whether a cut needs a transition

A straight cut is the default, and most cuts stay straight: a transition tells the viewer that something changed. The kinds and how to set them are in Transitions, effects and keyframe curves. The creator's style (`get_style`) wins over this page: where it says how shots change, do that and nothing more.

### Where one earns its place

- Time passes or the place changes, such as the next scene or day of a vlog: `dissolve`.
- A real break, such as a new part: `fadeBlack`.
- Between parts of a fast, playful video, when the user or the creator's style wants that energy: one slide, whip, cross zoom or glitch kind for the whole video.

### Where the cut stays straight

- Every cut inside one person's talking head, as edit_transcript and retakes make them: a dissolve between two pieces of one shot looks like a morph, and a punch-in hides that jump better (punch-in).
- A cut inside a sentence, a cut on a beat, a punchline or a reveal, and a switch between the speaker and the screen they talk about.

### How long

0.5 s, at most 1 s. A transition plays up to half its length of what each side's cut left out, and at that length get_waveform's shade beside the cut shows all of it.

### Check it

No word may be in that shade. Beside a ramped or reversed clip get_waveform draws no shade, so leave such a cut straight. Look at the frames on both sides of the cut with `inspect_frames` for a blink or a false start.
