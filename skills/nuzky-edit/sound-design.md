## Silence and layers of sound

Sound the viewer does not notice but would miss. Only when the user asks for sound, for one of these or for a more worked-on video, or the creator's style has it; `mix_sound` for the music, levels and effects comes first (Music and sound effects).

### A silent beat

Everything goes quiet for about half a second right before the moment that matters, so that it lands.

- Once in a video, twice in a long one, before a real reveal, hit or punchline that comes with a sound of its own. Without a sound to come back with, it reads as a fault.
- The silence ends exactly on the frame of the moment. It lies in a pause between words, never on one; with no such pause, take only the music out.
- Make it once the music is chosen: a later `mix_sound` keeps the gap, but another song or `music_range_us` lays the music anew over it. `splitClip` every clip that sounds there, the main track's too, where the silence starts and ends, then `updateClip` the pieces between with `volume` 0; `deleteClips` the piece of music. No fades: the edges are hard.
- Check with `activity` over 2 s around it: `loudness_db` falls to -60 or lower and comes back on the frame of the moment.

### Layers

Silent or badly recorded footage of a place, of hands or of a product feels real with three layers. Never under a talking head, and not where the clip's own sound is good: keep that one.

1. The room: one quiet sound of the place (`search_sounds`, such as "office ambience" or "forest birds") under the whole scene, faded in and out, its `volume` so low that `activity` shows it 10 to 20 dB under the touches. It runs across the cuts, so it ties the shots together. Take a file under 20 s (`durationUs`) and repeat it with short fades under a longer scene: `mix_sound` takes a longer one without speech for music, so another song replaces it and a new music level makes it as loud.
2. The touch: what is seen to hit, click, close or be put down, each on the frame of the contact. Find that frame with `frame_sheet` over a `range_us`.
3. The movement: a soft whoosh, steps or cloth for what passes through the frame, quieter than the touch.

Watch the whole scene once, write down the two to five moments that need a sound, then search for them in one step, three or four searches in all with the room first. The online library refuses more in a minute (RATE_LIMITED): do not repeat a search, take the nearest built-in sound or leave the moment out, and say which it was.

Leave out what is not in the picture; two layers that fit beat three. Pass touches and movements to `mix_sound` as `effects`, which puts each one's hit on the picture, and the room to `add_sound`. Look at a frame at each of them, and ask the user to listen, as you cannot.
