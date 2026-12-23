# Voices that sound natural (23 Dec 2026)

Research by Claude Opus 5.6 after the maintainer listened to [the English](2026-12-23-read-aloud.md), [the Czech](2026-12-23-czech-voices.md) and [the cloned](2026-12-23-own-voice.md) voices and found them robotic. Naturalness comes first here, before size and speed. **Run** marks what was measured here, **Read** what comes from elsewhere. An agent cannot hear, and UTMOS had called the robotic voices natural, so nothing here says that a voice sounds natural: the maintainer decides that from samples. No voice in Nuzky has changed.

## Why today's voices sound robotic

**Run**, one comment of 19 s with a question, an emphasis and a pause, read by Nuzky and by the authors' own program with full weights.

**English (Kokoro, Heart).** Nuzky makes the voice a little flatter than its authors' program does. How much the pitch moves is the standard deviation in semitones, measured on the saved files:

| | Whole text at once | Cut into Nuzky's pieces |
|---|---|---|
| The authors' weights, Misaki's phonemes | 3.01 (the authors' program) | 2.80 |
| The authors' weights, eSpeak's phonemes | 2.92 | |
| The smaller weights, Misaki's phonemes | 3.02 | |
| The smaller weights, eSpeak's phonemes | 3.06 | 2.73 |
| Nuzky itself | | 2.65 |

- Nuzky has 12 % less, and cutting the text into pieces takes most of it. The smaller weights take nothing. This is one text and one voice, and how much a pitch moves is no proof of a natural voice: [it once put Emma beside the unusable Jirka](2026-12-23-read-aloud.md).
- Whisper does not hear the "I" of "I cut the first ten seconds" from Nuzky's Heart and Michael. It does from the authors' program. The phonemes are why: eSpeak writes that "I" without the light stress Misaki gives it, and even the authors' weights then lose it.
- The model itself is rated low too. How much of the robotic sound is Nuzky's and how much the model's was not measured; comparing the two by ear would tell. **Read**, blind votes of listeners on [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard): Kokoro 1060, Eleven v4 1345, the best open model whose licence allows everything 1175. That one is Ming 3.0 with 0.5 billion parameters, the smaller sibling of the one tried here, which is not rated there.

**Czech (ZONOS3 Mini, Klára).** The authors' program in full precision with the full decoder and Klára's numbers makes the same mistakes ("video trvalo" runs together) and moves the pitch about as much. So Nuzky's port and the smaller weights are not the cause. What is left is the model, 100 million active parameters, and the voice, which was blended from artificial ones. Of two of the authors' own voices one, Imogen, said those words right and the other, Wyatt, did not, on this one text and one start of the draw, so a better voice may help and does not have to.

## Models

**Read** on the model cards and licence files; sizes are of the files run here.

| Model | Languages | Clones | Licence of weights and code | Size | |
|---|---|---|---|---|---|
| Ming 3.0 tiny (7.9B, 1.3B active) | English and 6 more, no Czech | yes | MIT | 10.6 GB, 6.7 GB in 4 bits | sample |
| VoxCPM2 (2B) | 30, no Czech | yes | Apache-2.0 | 3.2 GB | sample |
| MOSS-TTS Local 1.5 (4.5B) | 31 with Czech | yes | Apache-2.0 | 9.1 GB with its decoder | sample |
| MOSS-TTS 1.5 (8.5B) | 31 with Czech | yes | Apache-2.0 | 16.2 GB with its decoder | sample |
| Caramel-2 (1.1B) | English | no | Apache-2.0 | 2.4 GB | run; Apple Silicon only |
| Qwen3-TTS (1.7B) | 10, no Czech | yes | Apache-2.0 | 3.1 GB | run; listeners put the paid Qwen3 TTS below Kokoro (929), these weights are not rated |
| Pokka (0.4B) | 25 with Czech | yes | Apache-2.0, with Kyutai's Mimi under CC BY 4.0 | 0.5 GB | run; its Czech voice is an audiobook reader, and no consent to being cloned was found |
| ZONOS3 Small (61B) | 100 with Czech | yes | Apache-2.0 | 36 GB in 4 bits | too large for a person's computer |
| Fish Drama 3 | with Czech | yes | not open: paid from USD 500,000 a year, and none for a text-to-speech feature | | no |
| Higgs TTS 3, Breeze TTS 2, OmniVoice, IndexTTS 2.5 | | | non-commercial or not for a product | | no |

Apache-2.0 and MIT may be used with a GPL-3.0-or-later program, and neither asks anything of the speech, so it may be sold.

## Samples

**Run** on an M4 Pro with 24 GB, while other work kept the computer busy (load about 20). The time is the best run and, in brackets, the slowest, so the numbers say what is possible, not what to expect. Words wrong are Whisper's, spelling such as "10" for "ten" included.

| | Speech | Made in | Memory | Words wrong |
|---|---|---|---|---|
| Ming 3.0 tiny, English | 17.4 s | 14.7 s (99.5 s), 4 runs | 11 GB | 4 % |
| VoxCPM2, English | 19.8 s | 11.8 s, 1 run | 9 GB | 2 % |
| MOSS 4.5B, Czech | 19.0 s | 10.9 s, 1 run | 11 GB | 5 % |
| MOSS 8.5B, Czech | 22.1 s | 139 s, 1 run; the best other take 11.7 s for 19.1 s | 18 GB | 5 % |

Klára reads the same text with 10 % of the words wrong. [Her page](2026-12-23-czech-voices.md) gives 6 to 7 times faster than the speech plays. Under the load of this table one run took 29.9 s for 21.3 s, so the speeds cannot be compared until all are run on a quiet computer.

MOSS draws another voice with every seed, and its takes differ. Of eight Czech takes of the 4.5B four pause for 6 to 9 s in all and four for 11 to 20 s; Klára and Marek pause for 3 to 4 s. The sample is the take with the shortest pauses. So a take has to be checked, and a voice kept by giving the model a clip it made itself.

## Clones

**Run**, from 10 s of two people of Kyutai's [voice donations](https://huggingface.co/kyutai/tts-voices) (CC0), who both say on the recording that they agree to be cloned: 3973, and dce6, noisier and with more of the room, as from a laptop. Likeness is ECAPA's cosine with the recording; the two people have 0.16 with each other.

| | 3973 | dce6 |
|---|---|---|
| Ming 3.0 | 0.90 | 0.74 |
| Qwen3-TTS | 0.90 | 0.75 |
| VoxCPM2 | 0.89 | 0.72 |
| MOSS 4.5B | 0.87 | 0.75 |
| MOSS 4.5B, reading Czech | 0.64 (5 % of words wrong) | 0.70 (17 %) |
| MOSS 8.5B, reading Czech | 0.68 (5 %) | |

ZONOS3 Mini had 0.67 in English and 0.57 in Czech from a person recorded in English, but with another person, other texts and a longer recording, so the two cannot be compared directly. No Czech speaker who gave their voice for cloning was found, so a Czech clone of a Czech recording is untested.

## ElevenLabs

Its v4 was used as a bar to listen to, never as a source. **Read**, [Prohibited Use Policy](https://elevenlabs.io/use-policy) of 9 October 2026: its output may not be used "to develop, train, fine-tune, or improve any AI model or service" nor "to research or develop products or services that compete with ours". Even listening to it as a bar may fall under the second, which is for the maintainer to judge. So no voice of Nuzky's may be made from it, and none was cloned from it.

## Running them in Nuzky

The samples were made with `mlx-audio` 0.6.13, which runs on Apple Silicon only. [audio.cpp](https://github.com/0xShug0/audio.cpp) (Apache-2.0) could run some of them elsewhere. **Read** in its documentation: MOSS 4.5B passes the language on; MOSS 8.5B is listed for English and Chinese only, and its page gives speeds only for an NVIDIA card (0.7 to 0.8 times the length of the speech, 14 to 18 GB when cloning) and a processor (about 16 times); other cards are not mentioned there. VoxCPM2 is supported. Ming is there as the 0.5B, for CUDA, Vulkan and the processor, and as Ming 3.0 Audio Tiny; the Ming 3.0 TTS tiny tried here is not listed. It is built on ggml, of which Nuzky already links whisper.cpp's version, so it would run as a program of its own. **It was not tried here**, nor was any Windows or Linux computer.
