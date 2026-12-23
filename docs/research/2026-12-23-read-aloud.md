# Voices that read text aloud (23 Dec 2026)

Research by Claude Opus 5.6 for `crates/vision/src/speak`. **Run** marks what was measured here, **Read** what comes from elsewhere. An agent cannot hear: nobody listened to the voices for this page. What stands in for a listener is Whisper large-v3-turbo writing down what a voice said and UTMOS, a model that predicts how natural people would rate a voice. Recordings of every voice are in the pull request, to be listened to.

## Decision

- **Kokoro v1.0** (82 million parameters, Apache-2.0) for English, French, Italian, Brazilian Portuguese and Spanish, and **Piper's voices** (VITS, 63 MB each) for Czech, Dutch, German, Polish and Romanian. Both run on the ONNX Runtime Nuzky already carries.
- **The times of the words come from the voice.** Both models decide how long every phoneme takes before they make its sound, so captions need no recognition. Kokoro's export answers the lengths. Piper's do not, but a protobuf message goes on in the bytes after it, so `piper::load` names the inner tensor as one more output of the untouched file.
- **Phonemes from eSpeak NG's rules** in the Rust port `espeak-ng` 0.3.0, so no C library has to be built for five platforms.
- **No copying of a person's voice.** Kokoro and Piper have fixed voices.

## Licences

**Read**, on the model cards and licence files.

| Model | Licence | |
|---|---|---|
| Kokoro v1.0 | Apache-2.0, trained on permissive and public domain audio | used |
| Piper voices on CC0 recordings, fine-tuned from rdh (CC0) or Hi-Fi TTS reader 92 (CC BY 4.0) | the whole chain allows commercial use | used |
| Piper voices that descend from lessac or ryan, or whose base is not documented (Kasandra, Czech) | research or non-commercial recordings, or unknown | left out |
| Supertonic 3 | OpenRAIL-M: commercial use is allowed, but every user has to accept a list of forbidden uses and to say of everything published that a machine made it; the repository is archived | left out |
| MOSS-TTS-Nano, ZONOS3-Mini | Apache-2.0, but they speak with a voice copied from a recording and need 650 MB and more | not tried |

Concat (AGPL-3.0) gave the idea of reading text aloud on the computer; its code was not read.

## Which voices

**Run**: 40 sentences of Tatoeba in each language, read by every voice and written down by Whisper; WER is the share of words that came back different, CER of characters, Whisper's own mistakes and differently written numbers included. UTMOS is the mean over 12 sentences, from 1 to 5; it was trained mostly on English, so it compares voices of one language better than languages. A voice is offered with a WER up to 7 % and a UTMOS from 3.3.

| Language | Voice | WER | CER | UTMOS | |
|---|---|---|---|---|---|
| English | Heart, Michael (US) | 2.8 %, 2.8 % | 1.1 %, 1.3 % | 4.45, 4.19 | offered |
| English | Emma, George (UK) | 0.8 %, 2.5 % | 0.4 %, 1.1 % | 4.28, 4.23 | offered |
| Spanish | Dora, Alex | 0.7 %, 0.7 % | 0.1 %, 0.1 % | 3.73, 3.48 | offered |
| Italian | Sara, Nicola | 0.9 %, 0.9 % | 0.5 %, 0.5 % | 4.05, 4.08 | offered |
| French | Siwis | 2.1 % | 0.7 % | 3.68 | offered |
| Portuguese (Brazil) | Dora, Alex | 2.2 %, 2.5 % | 0.4 %, 0.5 % | 3.79, 3.53 | offered |
| Polish | Gosia, Darkman | 1.4 %, 4.6 % | 0.5 %, 1.2 % | 3.61, 3.58 | offered |
| German | Kerstin, Thorsten | 5.5 %, 3.8 % | 1.7 %, 1.0 % | 3.63, 3.37 | offered |
| Dutch | Pim, Alex | 5.2 %, 5.8 % | 1.2 %, 2.4 % | 3.70, 3.69 | offered |
| **Czech** | **Jirka** | **6.3 %** | **1.8 %** | **3.55** | offered |
| Romanian | Mihai | 6.9 % | 2.0 % | 3.45 | offered |
| Ukrainian | Lada | 6.5 % | 2.0 % | 3.12 | sounds too synthetic |
| Norwegian | Talesyntese | 8.7 % | 2.7 % | 3.61 | left out |
| Finnish | Harri | 10.0 % | 2.6 % | 3.57 | left out |
| Hungarian | Anna | 15.0 % | 3.2 % | 3.98 | left out |
| Slovak | Lili | 31.9 % | 11.4 % | 2.33 | cannot be understood |
| Swedish | Nst | | | | not tried: 19 % of the words get other phonemes than from eSpeak NG in C |

Whisper itself mishears Finnish and Hungarian more than the others, so those two may be better than they look; a speaker of the language should judge.

**Run**, with the finished code on 30 other sentences: every offered voice came back with a WER of 1.8 to 7.3 %, Czech with 4.5 % (CER 0.8 %).

### Czech

Jirka is easy to understand and says dates, numbers and prepositions right, and its captions sit on the words. It is a plain voice, clearly below the English ones: made from about 550 recorded sentences, it has one calm tone for everything and little melody, so a lively video sounds flat with it. There is one voice, a man's. Supertonic 3 scored 4.15 and 4.09 in Czech, about as natural as the English voices, and would be the one to use if its licence were acceptable.

## Speed and size

**Run** on an M4 Pro. Piper reads 27 to 40 times faster than the speech plays, Kokoro 4 to 8 times. ONNX Runtime 1.28 packs the 8-bit convolutions of Kokoro's smallest exports on one core: the 92 MB one ran at 3.4 times, the 114 MB one with 8 and 16-bit weights at 9.2 times and with the same scores, so that is the one used.

## Word times

**Run**: against Nuzky's own word timing models, which measure words in the sound, Czech words start 29 ms and end 22 ms apart in the median (90 % within 114 and 103 ms, 82 words), English ones 55 and 25 ms (90 % within 90 and 310 ms, 77 words).

## Phonemes

**Run**: the Rust port against eSpeak NG 1.52 in C on 400 sentences a language. Words with other phonemes: Czech 0.2 %, Spanish and Italian under 0.1 %, Portuguese 0.1 %, Romanian 0.5 %, French 0.7 %, German 0.9 %, Dutch 1.0 %, English 1.7 %, Polish 2.6 %, mostly a stress more or less. 16,500 texts of random letters, emoji, links and marks in 11 languages made it fail in none.
