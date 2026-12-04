## Music under speech

Music sits under the voice so every word is clear, and comes up where nobody speaks. Finding and placing a song is in Music and sound effects; ducking is in How a voice and music sound.

### How

- Duck the music clip with `duckDb` instead of lowering its volume by hand: it dips while speech is heard and comes back in the pauses. Start from the default and go stronger for a loud or busy song, gentler for a quiet one.
- Under speech, prefer a song without singing, which fights the voice: search with words such as "instrumental".
- Music kept in place does not move with cuts, so after the last cut end it with the video (`trimClip`) and fade it out with the music clip's `fadeOutUs` instead of cutting it off.

### Where it stays out

When the user wants a passage bare, such as a serious moment, leave the music out there with a cut and a fade rather than ducking it further.

### Check it

`activity(range_us)` gives the loudness of the whole mix, music and ducking included: over speech the music must sit clearly under the voice, and in the pauses it comes back up. get_waveform shows only speech, so it cannot show the music.
