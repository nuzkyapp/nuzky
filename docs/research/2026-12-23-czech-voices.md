# Czech voices for Read aloud (23 Dec 2026)

Research by Claude Opus 5.6 for `crates/vision/src/speak`, after [the English voices](2026-12-23-read-aloud.md). **Run** marks what was measured here, **Read** what comes from elsewhere. An agent cannot hear: Whisper large-v3-turbo writing down what a voice said and UTMOS, which predicts how natural people would rate a voice from 1 to 5, stand in for a listener, and the maintainer listened to samples and chose.

## Decision

- **Klára on ZONOS3 Mini and Marek on Supertonic 3.** The maintainer listened to a woman and a man from both: the woman is clearly better from Zonos, the man slightly better from Supertonic. Neither is perfect, which the app says beside them.
- **Optional.** Nothing is downloaded before a person picks a voice and says yes: 1.1 GB for Klára, 0.4 GB for Marek. Every voice, English ones too, has a sample that comes with Nuzky.
- **A Czech voice reads every text as Czech.** The detector lets 12 % of single Czech sentences pass as English; whoever picked a Czech voice has said what the text is.
- **Klára belongs to no person.** See Klára's voice.
- **Marek's terms are agreed to before the download.** See The licence of Supertonic 3.

## Klára's voice

ZONOS3 Mini speaks with the voice of a sample, as 192 numbers. The sample the maintainer heard was made with Supertonic, whose licence reaches what is made with it, so Klára's comes from elsewhere: from artificial voices alone. Four women's voices of Kokoro v1.0 (Heart, Aoede, Kore and Nova, Apache-2.0) spoke an English text, and the model turned each into its 192 numbers. Their blend spoke Czech six times, each of those was turned into numbers again, and `assets/voices/cs-klara.f32` is the mean of the six and twice the blend. Over 50 such candidates were measured: blends alone sound natural with more of an accent, the model's own Czech has less of it and sounds flatter.

**Run**, 31 Tatoeba sentences read by Nuzky itself, ± is the standard error of the mean:

| | UTMOS | Words Whisper wrote otherwise |
|---|---|---|
| The sample the maintainer heard | 4.22 ± 0.03 | 4.3 % |
| **Klára** | **4.18 ± 0.02** | 6.2 % |
| **Marek** | 3.97 ± 0.03 | 3.7 % |

Klára was chosen on these sentences, so she was measured on 23 others too, before the start of her draw was chosen: 4.19 ± 0.05 and 5.9 % against 4.24 ± 0.03 and 4.2 %. On the text the maintainer listened to she has 4.24 and the sample 3.99. Six starts of the random draw were compared on 37 texts; their means were 4.14 to 4.22, and the one whose worst text sounded best is used. About a third of the differences are spelling (7 for seven); the rest is mostly her slight accent, such as "vyráže jí" for "vyrážejí".

## The licence of Supertonic 3

**Read**, the [LICENSE](https://huggingface.co/Supertone/supertonic-3/blob/3cadd1ee6394adea1bd021217a0e650ede09a323/LICENSE) beside the model, BigScience Open RAIL-M of 18 August 2022:

- Commercial use is allowed, and Supertone claims no rights in what the model says (section 6); whoever makes the speech answers for it.
- Attachment A lists what neither the model nor its output may be used for, among it speech published without saying that a machine made it (e). Section 5 has whoever gives the model to others require them to keep to these restrictions, and section 6 holds what the model says to them too.
- Section 7 asks for reasonable efforts to use the latest version of the model.

How Nuzky meets it: it does not ship the model, a person downloads it from Supertone's own page on Hugging Face. Before that the app shows the duty and every forbidden use in plain words with a link to the licence, and Download waits for the box I agree to these terms; the command line prints the same and needs `--agree-to-terms`; an agent cannot agree for them. `nuzky_mcp::read_aloud::download` and the command line refuse the voice until the agreement to this version of the terms is kept in the data folder. Then the panel keeps the duty beside the voice, and the credits written beside an export say that a computer made the voice-over. The revision is pinned, as every model is; a new version means a new pin and a new agreement.

## Czech text

The models read letters, so numbers have to be words. `zyphra-textnorm` writes out numbers, dates, times, amounts, units and many abbreviations in the right case; `czech.rs` adds what it misses, such as s.r.o., v ul., 90 s, 2x and abbreviations without a vowel (ČR, DPH) by their letters. Captions show the text as it was written: each written word knows which spoken ones are its own.

## Short texts

Zonos goes on in no language after a text of a word or two: "Super." took 4 seconds, and other seeds did no better. So Nuzky has it say a text of under 40 letters after a sentence that is cut off in the quiet between them, and cuts a last word that takes longer than any word can. **Run**, 24 texts such as "Dobrou chuť!" and "Pět minut", with four such sentences: none went on any more, and Whisper wrote 15 down right and nine a letter or two off. A single letter still comes out odd. Supertonic does not do this.

## Word times

Both models look at the letters they are saying, and where they look says when: head 12 of layer 7 in Zonos, and three heads of the network that makes the codes in Supertonic (`follow.rs`).

**Run** against a Czech wav2vec2 aligner that measures words in the sound:

| | Words | Start, median | Start, 90 % within |
|---|---|---|---|
| Klára, 31 texts | 323 | 30 ms | 110 ms |
| Marek, the same | 323 | 20 ms | 80 ms |
| Klára, 16 sentences of numbers, dates, amounts and abbreviations | 117 | 40 ms | 124 ms |
| Marek, the same | 117 | 20 ms | 70 ms |

Words end 70 ms later than the aligner says in the median. Among the numbers the worst is °C, about 0.5 s late, as its words are shared out with those of the number before it.

## Speed

**Run** on an M4 Pro, how many times faster than the speech plays: Klára 6 to 7 times, Marek 4 to 5 times, with loading the model for every text.

Zonos runs in Nuzky's own code on three processor cores: its authors' program needs a newer ggml than the one whisper.cpp brings, and two versions of it cannot be linked into one binary. ONNX Runtime runs Supertonic on the processor too. Neither uses the graphics card, so a computer without one is as fast.
