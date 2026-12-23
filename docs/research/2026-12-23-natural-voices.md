# Voices that sound natural (23 Dec 2026)

Research by Claude Opus 5.6 after the maintainer listened to [the English](2026-12-23-read-aloud.md), [the Czech](2026-12-23-czech-voices.md) and [the cloned](2026-12-23-own-voice.md) voices and found them robotic. Naturalness comes first here, before size and speed. **Run** marks what was measured here, **Read** what comes from elsewhere. An agent cannot hear, and UTMOS had called the robotic voices natural, so nothing here says that a voice sounds natural: the maintainer decides that from samples. No voice in Nuzky has changed.

## Why today's voices sound robotic

**Run**, one comment of 19 s with a question, an emphasis and a pause, read by Nuzky and by the authors' own program with full weights.

**English (Kokoro, Heart).** Nuzky makes the voice flatter than its authors' program does. How much the pitch moves is the standard deviation in semitones:

| | Pitch moves |
|---|---|
| The authors' program | 3.37 |
| Their weights, eSpeak's phonemes instead of Misaki's | 3.20 |
| Nuzky's smaller weights, Misaki's phonemes | 3.02 |
| Their weights, the text cut into Nuzky's pieces | 2.80 |
| Nuzky | 2.65 |

- All three steps take something away, a fifth together. This is one text and one voice, so the order of the three may differ elsewhere.
- Whisper does not hear the "I" of "I cut the first ten seconds" from Nuzky's Heart and Michael. It does from the authors' program. The phonemes are why: eSpeak writes that "I" without the light stress Misaki gives it, and even the authors' weights then lose it.
- The model has a low ceiling even so. **Read**, blind votes of listeners on [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard): Kokoro 1060, Eleven v4 1345, the best open model whose licence allows everything (Ming 3.0) 1175.

**Czech (ZONOS3 Mini, Klára).** The authors' program in full precision with the full decoder and Klára's numbers makes the same mistakes ("video trvalo" runs together) and moves the pitch about as much. So Nuzky's port and the smaller weights are not the cause. What is left is the model, 100 million active parameters, and the voice, which was blended from artificial ones. With a voice of the authors' the same model gets those words right.

## Models

**Read** on the model cards and licence files; sizes are of the files run here.

| Model | Languages | Clones | Licence of weights and code | Size | |
|---|---|---|---|---|---|
| Ming 3.0 tiny (7.9B, 1.3B active) | English and 6 more, no Czech | yes | MIT | 10.6 GB, 6.7 GB in 4 bits | sample |
| VoxCPM2 (2B) | 30, no Czech | yes | Apache-2.0 | 3.2 GB | sample |
| MOSS-TTS Local 1.5 (4.5B) | 31 with Czech | yes | Apache-2.0 | 9.1 GB with its decoder | sample |
| MOSS-TTS 1.5 (8.5B) | 31 with Czech | yes | Apache-2.0 | 16.2 GB with its decoder | sample |
| Caramel-2 (1.1B) | English | no | Apache-2.0 | 2.4 GB | run; Apple Silicon only |
| Qwen3-TTS (1.7B) | 10, no Czech | yes | Apache-2.0 | 3.1 GB | run; listeners put it below Kokoro (929) |
| Pokka (0.4B) | 25 with Czech | yes | Apache-2.0 | 0.5 GB | run; its Czech voice is an audiobook reader who did not agree to be cloned |
| ZONOS3 Small (61B) | 100 with Czech | yes | Apache-2.0 | 35 GB and more | too large for a person's computer |
| Fish Drama 3 | with Czech | yes | not open: paid from USD 500,000 a year, and none for a text-to-speech feature | | no |
| Higgs TTS 3, Breeze TTS 2, OmniVoice, IndexTTS 2.5 | | | non-commercial or not for a product | | no |

Apache-2.0 and MIT may be used with a GPL-3.0-or-later program, and neither asks anything of the speech, so it may be sold.

## Samples

**Run** on an M4 Pro with 24 GB, while other work kept the computer busy (load about 20), so an idle one is faster. Words wrong are Whisper's, spelling such as "10" for "ten" included.

| | Speech | Made in | Memory | Words wrong |
|---|---|---|---|---|
| Ming 3.0, English | 17.4 s | 14.7 s | 11 GB | 4 % |
| VoxCPM2, English | 19.8 s | 11.8 s | 9 GB | 2 % |
| MOSS 4.5B, Czech | 19.0 s | 10.9 s | 11 GB | 5 % |
| MOSS 8.5B, Czech | 19.1 s | 11.7 s | 18 GB | 5 % |
| Today's Klára, the same text | 21.3 s | 29.9 s | | 10 % |

MOSS draws another voice with every seed. Of eight Czech takes of the 4.5B four paused for 11 to 20 s in all, against 3 to 5 s of the other voices, so a take has to be checked, and a voice kept by giving the model a clip it made itself. Its decoder in 32 bits needs 4 GB more memory than in 16.

## Clones

**Run**, from 10 s of two people of Kyutai's [voice donations](https://huggingface.co/kyutai/tts-voices) (CC0), who both say on the recording that they agree to be cloned: 3973, and dce6, noisier and with more of the room, as from a laptop. Likeness is ECAPA's cosine with the recording; the two people have 0.16 with each other.

| | 3973 | dce6 |
|---|---|---|
| Ming 3.0 | 0.90 | 0.74 |
| Qwen3-TTS | 0.90 | 0.75 |
| VoxCPM2 | 0.89 | 0.72 |
| MOSS 4.5B | 0.87 | 0.75 |
| MOSS 4.5B, reading Czech | 0.64 | 0.70 |
| MOSS 8.5B, reading Czech | 0.68 | |

ZONOS3 Mini had 0.67 at the most in English and 0.57 in Czech from a person recorded in English. No Czech speaker who gave their voice for cloning was found, so a Czech clone of a Czech recording is untested.

## ElevenLabs

Its v4 was used as a bar to listen to, never as a source. **Read**, [Prohibited Use Policy](https://elevenlabs.io/use-policy) of 9 October 2026: its output may not be used "to develop, train, fine-tune, or improve any AI model or service" nor "to research or develop products or services that compete with ours", and the [ElevenCreative Terms](https://elevenlabs.io/creative-terms) of 18 December 2026 forbid giving it away as isolated audio files or samples. So no voice of Nuzky's may be made from it, and none was cloned from it.

## Running them in Nuzky

The samples were made with `mlx-audio` 0.6.13, which runs on Apple Silicon only. [audio.cpp](https://github.com/0xShug0/audio.cpp) (Apache-2.0) lists MOSS 4.5B, MOSS 8.5B and VoxCPM2 and the smaller Ming 0.5B for CUDA, Vulkan, Metal and the processor. It is built on ggml, of which Nuzky already links whisper.cpp's version, so it would run as a program of its own. **It was not tried here**, nor was any Windows or Linux computer.
