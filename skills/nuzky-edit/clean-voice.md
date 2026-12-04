## Clean up and even out a voice

Make a voice clear and steady without the processing being heard. The settings and their numbers are in How a voice and music sound; this says which ones a recording needs.

### Find what is wrong first

- Hum or a whine: `audio_spectrum(clip_id)`; tell the user what it found.
- Background noise or harsh s sounds the user mentions, or a phone recording in a noisy place: Clean voice.
- A ringing room: when the user says it echoes, or the frames show a bare room with the speaker far from the phone.
- Takes that differ in loudness: the `integrated_lufs` of `analyze(kind: "loudness", asset_id)` differs by 3 LU or more between the files.
- A speaker who drifts within a take, turning away or leaning in: its loudness windows move between passages of speech.
- One ear only: get_state gives the file `soundOnlyIn`.

### Apply the least that fixes it

- One problem, one setting. A clean, close recording stays as it is: echo reduction on dry speech only thins the voice.
- The same settings on every clip of a take, so its pieces sound alike, and only on speech, never on music or sound effects.
- Leave the loudness of the whole video to the export presets, which level it themselves.

### Tell the user

You cannot hear the result. Say which settings you set on which takes and why, so they can listen to one passage before and after.
