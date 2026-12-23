# Voices that read text aloud (23 Dec 2026)

Research by Claude Opus 5.6 for `crates/vision/src/speak`. **Run** marks what was measured here, **Read** what comes from elsewhere. An agent cannot hear. What stands in for a listener is Whisper large-v3-turbo writing down what a voice said and UTMOS, a model that predicts how natural people would rate a voice, from 1 to 5.

## Decision

- **Three English voices of Kokoro v1.0** (82 million parameters, Apache-2.0): Heart, Emma and Michael. It runs on the ONNX Runtime Nuzky already carries.
- **No voice of another language than English yet.** Czech followed the same day with other models and a listener's yes ([Czech voices](2026-12-23-czech-voices.md)). The maintainer listened to the best Czech voice that could be used, Piper's Jirka, and found it unnatural and unusable, although it had passed the first bar (UTMOS from 3.3, at most 7 % wrong words). So the bar was too low, and every voice near Jirka went with it.
- **A text in another language is refused, not read as English.** See Which language a text is in.
- **The times of the words come from the voice.** Kokoro decides how long every phoneme takes before it makes its sound, and its export answers the lengths, so captions need no recognition.
- **Phonemes from eSpeak NG's rules** in the Rust port `espeak-ng` 0.3.0, so no C library has to be built for five platforms.
- **No copying of a person's voice.** Kokoro has fixed voices.

## Which voices

The bar is a mean UTMOS of **at least 4.0, "good" on the scale people rate voices with, measured on what Nuzky itself makes**. The first measurement was on 12 short sentences made with the models' own Python code and flattered most voices.

**Run**: 16 sentences of Tatoeba of 45 to 110 characters in each language, read by `nuzky read-aloud`. ± is the standard error of the mean. **Read**: the grade Kokoro's authors give each voice for the quality and amount of its recordings ([VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md)).

| Language | Voice | UTMOS in Nuzky | Its authors' grade | |
|---|---|---|---|---|
| English (US) | Heart | 4.38 ± 0.02 | A | offered |
| English (UK) | Emma | 4.27 ± 0.02 | B- | offered |
| English (US) | Michael | 4.08 ± 0.03 | C+ | offered |
| English (UK) | George | 3.88 ± 0.03 | C | below the bar |
| Italian | Sara, Nicola | 3.79 ± 0.05, 3.73 ± 0.05 | C, C | below the bar |
| Portuguese (Brazil) | Dora, Alex | 3.46 ± 0.06, 3.21 ± 0.06 | none | below the bar |
| French | Siwis | 3.42 ± 0.06 | B- | below the bar |
| Spanish | Dora, Alex | 3.31 ± 0.05, 3.17 ± 0.05 | none | below the bar |
| **Czech** | **Jirka** (Piper) | **3.29 ± 0.04** | | **listened to: unusable** |

The other Piper voices were rated only in the first measurement, where Jirka had 3.55 and none reached 4.0: Dutch 3.70 and 3.69, German 3.63 and 3.37, Polish 3.61 and 3.58, Norwegian 3.61, Finnish 3.57, Romanian 3.45, Ukrainian 3.12, Slovak 2.33 and Hungarian 3.98, of whose words Whisper got 15 % wrong.

UTMOS was trained mostly on English, so it may be unfair to other languages; a language comes back when someone who speaks it has listened to a voice and likes it, not on a number alone. Two other measures were tried and not used: NISQA-TTS rated Jirka 4.2, above Heart, against what a listener said, and how much the pitch moves put Emma beside Jirka.

**Run**, the words of the three voices as Whisper wrote them down from 40 sentences: 2.8 % wrong for Heart, 0.8 % for Emma and 2.8 % for Michael, Whisper's own mistakes and differently written numbers included.

## Which language a text is in

`speak::unspoken` puts the detector `whatlang` 0.18 together with how many of the words are common English or Czech ones, how many have an accent, and the script. **Run** on 3,000 texts a language made of Tatoeba sentences, one, two and four together, the share refused:

| Language | 1 sentence | 2 | 4 |
|---|---|---|---|
| English, refused by mistake | 0.4 % | 0.8 % | 0.1 % |
| Czech | 88 % | 97 % | 100 % |
| Czech typed without accents | 30 % | 50 % | 98 % |
| Slovak | 74 % | 90 % | 99 % |
| Polish | 91 % | 99 % | 100 % |
| German | 83 % | 99 % | 100 % |
| Spanish | 58 % | 89 % | 100 % |
| French | 74 % | 95 % | 100 % |
| Russian | 100 % | 100 % | 100 % |

What gets through is short. The language is named only when it is likely enough: 1 % of two Czech sentences are called by another name.

## Licences

**Read**, on the model cards and licence files.

| Model | Licence | |
|---|---|---|
| Kokoro v1.0 | Apache-2.0, trained on permissive and public domain audio | used |
| Piper voices | recordings CC0, their bases CC0 or CC BY 4.0 where documented | not natural enough |
| Supertonic 3 | OpenRAIL-M: commercial use is allowed, but every user has to accept a list of forbidden uses and to say of everything published that a machine made it; the repository is archived | a Czech voice, see [Czech voices](2026-12-23-czech-voices.md) |
| MOSS-TTS-Nano, ZONOS3-Mini | Apache-2.0, but they speak with a voice copied from a recording and need 650 MB and more | ZONOS3 Mini is a Czech voice, see [Czech voices](2026-12-23-czech-voices.md) |

Concat (AGPL-3.0) gave the idea of reading text aloud on the computer; its code was not read.

## Speed and size

**Run** on an M4 Pro. Kokoro reads 4 to 8 times faster than the speech plays. ONNX Runtime 1.28 packs the 8-bit convolutions of its smallest exports on one core: the 92 MB one ran at 3.4 times, the 114 MB one with 8 and 16-bit weights at 9.2 times and with the same scores, so that is the one used.

## Word times

**Run**: against Nuzky's own word timing model, which measures words in the sound, English words start 55 ms and end 25 ms apart in the median (90 % within 90 and 310 ms, 77 words).

## Phonemes

**Run**: the Rust port against eSpeak NG 1.52 in C on 400 English sentences: 1.7 % of the words got other phonemes, mostly a stress more or less. Texts of random letters, emoji, links and marks made it fail in none.
