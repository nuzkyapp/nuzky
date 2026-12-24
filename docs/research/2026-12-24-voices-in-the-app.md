# The natural voices and a voice of one's own in the app (24 Dec 2026)

What was measured while MOSS-TTS Local 1.5 and Ming 3.0 went into Nuzky, after the maintainer listened to [the candidates](2026-12-23-natural-voices.md): MOSS 4.5B for reading and Ming for the voice of a person. Work by Claude Opus 5.6 for `crates/vision/src/speak/natural.rs` and `person.rs`. Everything here was **run** on an M4 Pro with 24 GB unless it says **read**. An agent cannot hear; Whisper large-v3-turbo wrote down the words, and ECAPA-TDNN (SpeechBrain) or the model's own 192 numbers said how alike two voices are, 1 at the most.

## Both models made smaller

| | Download | Memory while it reads |
|---|---|---|
| MOSS 4.5B, as the maintainer heard it (mlx-audio) | 9.1 GB | 11 GB |
| MOSS 4.5B in 8 bits, audio.cpp as it is, following a recording | 7.5 GB | 15 GB |
| **The same with Nuzky's patch, following kept codes** | 7.5 GB | 7 GB |
| MOSS 4.5B in 4 bits, made from that file at each start | 7.5 GB | not measured, as it took two minutes to start |
| Ming 3.0 tiny (7.9B), as the maintainer heard it (mlx-audio) | 10.6 GB | 11 GB |
| **Ming 3.0 0.5B in 8 bits, audio.cpp** | 1.7 GB | 2.2 GB |

- Nobody publishes MOSS in 4 bits for audio.cpp. Nuzky would have to host its own file of about 4 GB, which is the maintainer's decision.
- audio.cpp does not run the Ming the maintainer heard. The smaller one speaks from the same recordings with a likeness of 0.80 and 0.69 instead of 0.90 and 0.74.

## MOSS reads as one person

A voice is the codes of a few seconds the model said by itself, so it belongs to nobody. Each piece of a text follows those codes: read as a minute of speech with dates and prices, the eight voices stayed 0.63 to 0.85 like their own clip, and Whisper found practically no wrong word. 2 to 3 of about 55 pieces had a word missing or added, which the word timing model heard, and were said again. "Dobrou chuť!" alone was lost four times of four, so a short text is said after a sentence that is cut off. Reading takes about as long as the speech on a quiet computer, with 8 s to load, and longer while something else uses the graphics card.

## What to keep of a person

The recording must not be kept. Tried on six donors of Kyutai's [voice donations](https://huggingface.co/kyutai/tts-voices) (CC0), who say on the recording that they agree to be cloned, two texts each; ECAPA's likeness to the recording:

| What the model goes on from | Mean of six | |
|---|---|---|
| The recording and its text | 0.63 | 0.69 to 0.85, but one donor lost altogether |
| The 192 numbers of the voice alone | 0.49 | |
| One clip the model said in the voice | 0.39 | two donors lost |
| One clip, the most alike of four, with the numbers | 0.54 | one donor lost |

The clips that sound most like the person are not the ones it reads best from. So each of five clips is tried: the model says a sentence from it, and the one whose sentence is most like the person stays. A sentence read later that is under 0.35 lost the voice and is said again: sentences of one to three seconds were 0.42 to 0.64 alike, and four tries of the same one differed by 0.1 at the most, so a higher bar would only take time. On four of the donors, with the two that were lost before among them:

| | From the recording | From the clip chosen this way |
|---|---|---|
| 3973 | 0.84 | 0.78 |
| dce6 | 0.71 | 0.58 |
| Lammy | 0.76 | 0.69 |
| temp-007 | lost | 0.68 |
| Mean | 0.56 | 0.68 |

Making a voice takes 45 to 60 s, and nearly two minutes on a busy computer. Nuzky keeps the 192 numbers and that clip.

## One sentence at a time

Ming hurries when it gets more than a sentence at once, leaves out the pauses, and a hum grows under the voice. The same 46 words, two donors:

| Given at once | Words a second | Quiet inside the pieces | Loudness of the quietest moments, of the loudest |
|---|---|---|---|
| All 230 characters | 3.65 and 3.48 | 0.4 and 0.5 s | 0.147 and 0.029 |
| Two sentences | 3.29 and 3.24 | 0.6 and 1.1 s | 0.038 and 0.012 |
| **One sentence** | 3.03 and 3.09 | 1.8 and 3.0 s | 0.000 |

In the app, reading that way made the two donors more alike themselves as well, 0.83 and 0.68 by ECAPA instead of 0.75 and 0.57, on a slightly shorter text. So it reads sentence by sentence, unlike MOSS, which gets up to 260 characters.

## Is it one person

The sentence that agrees and the rest must be of one person. The first six seconds and the rest of recordings of 224 donors, by Ming's own numbers: 0.82 alike in the middle for one person and 0.24 for two.

| At least | One person refused | Two people let through |
|---|---|---|
| 0.50 | 0.4 % | 2.2 % |
| **0.60** | 0.9 % | 0.3 % |
| 0.70 | 7.1 % | 0.1 % |

Some donors gave more than one voice, so the last column is a little too high. How the consent is heard was measured [for the first version](2026-12-23-own-voice.md) and is the same.

## Not known

- Windows and Linux: **read**, audio.cpp has Vulkan, CUDA and the processor for both models. Nobody has tried them there, so Nuzky does not offer them.
- A Czech clone: Ming speaks no Czech. MOSS can, from a recording, and waits for the maintainer to listen.
- Real people at a laptop's microphone: the donations are recordings of volunteers in many rooms, but nobody read Nuzky's own text for this page.
