# Caption models: how accurate and how quick (23 Dec 2026)

Measured by Claude Opus 5.6 for the list in Settings › Models, `list_speech_models` and `nuzky speech-models` (`crates/mcp/src/speech_models.rs`). Until now the app showed what OpenAI published for the full models. It now shows what Nuzky's own recognition does with the files Nuzky downloads.

## Decision

- **The recommendation stays as it was.** Most accurate on a graphics card with enough memory. On the processor Fast in English and Spanish, Balanced elsewhere.
- **A model is "good in" a language with fewer than 15 % of words wrong.** That is English and Spanish for Fast, English, German, Spanish and Italian for Balanced, and every language offered for Most accurate.
- **No new models.**

The other languages Nuzky offers are in [Captions in more languages](2027-01-03-more-languages.md).

**Changed on 1 January 2027: Fast is gone.** It got 75 of 100 words wrong in Czech, 69 in Slovak and 53 in French. Nuzky offers Balanced and Most accurate, and never recommends a model with a third of the words or more wrong in the language nor uses it there by itself, so a computer without a strong graphics card gets Most accurate in Czech and Slovak too. A phone with less than 5 GB of memory gets Balanced in 8 bits ([why](2027-01-01-phone-memory.md)). The numbers of Fast stay below as they were measured.

## Words wrong

Measured again on 1 January 2027, after recognition had changed twice, on the same recordings. These are the numbers the app shows:

| Language | Words | Balanced in 5 bits (`small-q5_1`) | Balanced in 8 bits (`small-q8_0`) | Balanced (`small`) | Most accurate (`large-v3-turbo-q5_0`) |
|---|---|---|---|---|---|
| Czech | 1170 | 46.5 | 45.4 | 46.4 | 13.0 |
| Slovak | 1167 | 42.8 | 42.9 | 42.9 | 11.9 |
| English | 1322 | 6.5 | 6.2 | 6.4 | 4.8 |
| German | 1383 | 11.5 | 11.2 | 11.3 | 5.9 |
| Polish | 1064 | 21.2 | 20.6 | 20.4 | 7.8 |
| Spanish | 1525 | 6.9 | 6.8 | 6.8 | 4.1 |
| French | 1628 | 15.7 | 15.1 | 15.3 | 7.3 |
| Italian | 1650 | 7.5 | 6.7 | 6.8 | 3.2 |
| Ukrainian | 1145 | 20.3 | 19.4 | 19.7 | 8.0 |

Fewer bits cost Balanced nothing that shows here. The table of 23 December:

Out of 100 words said, how many the model wrote otherwise, left out or added:

| Language | Words | Fast (`base`) | Balanced (`small`) | Most accurate (`large-v3-turbo-q5_0`) |
|---|---|---|---|---|
| Czech | 1170 | 74.9 | 46.4 | 14.5 |
| Slovak | 1167 | 68.6 | 42.9 | 12.1 |
| English | 1322 | 8.8 | 6.4 | 5.1 |
| German | 1383 | 25.2 | 11.3 | 5.9 |
| Polish | 1064 | 38.8 | 20.4 | 8.6 |
| Spanish | 1525 | 12.9 | 6.8 | 3.3 |
| French | 1628 | 52.6 | 15.3 | 6.8 |
| Italian | 1650 | 18.2 | 6.8 | 2.2 |
| Ukrainian | 1145 | 44.3 | 19.7 | 7.9 |

- The recordings are the first 60 test recordings of each language in [FLEURS](https://huggingface.co/datasets/google/fleurs) (CC BY 4.0), 9 to 16 minutes a language: sentences from an encyclopedia and the news read aloud by several people. They are joined with a second of silence between them and recognised as one file by `nuzky-analyze words` with the language given, so the voice detector and the recognition of each stretch on its own count too. Everyday speech has easier words and worse sound, so the numbers compare the models rather than predict one video.
- Both sides are compared in lower case without punctuation. A number written in digits on one side and in words on the other counts as wrong.
- The sample of a language is small: a difference of two or three points between languages means little. The models are far further apart than that.
- **Fast repeats itself in French.** It wrote 2041 words where 1628 were said, "de la tour" 71 times in a row. Whisper falls into such loops, and a small model more often, so its French number depends much on whether one happens.
- **Loudness had to be evened out.** Half of the English recordings of FLEURS are quieter than -61 dBFS. The voice detector hears nobody there, so in the first run every model missed the same sentences and all three had about 71 % wrong in English. Each recording is now brought to -20 dBFS first. The published numbers for Czech are 66, 38 and 11 %; Nuzky's are somewhat worse in every model, as it decodes greedily and hears each stretch of speech without the one before.

## Speed

How many times quicker than Most accurate a model recognises, with loading it. In the app Czech and English words are then measured in the sound too, which takes as long with every model, so there the whole wait differs a little less:

| | Fast | Balanced | Most accurate takes |
|---|---|---|---|
| Graphics card (Metal), Czech, 112 s of speech | 5.6× | 2.8× | 11.7 s (11.7 to 13.8) |
| Graphics card, English, 78 s | 7.1× | 3.0× | 7.7 s (7.7 to 10.3) |
| Graphics card, German, 111 s | 5.7× | 2.9× | 9.2 s (8.7 to 12.8) |
| Processor, Czech, 112 s | 12.6× (10.5×) | 4.2× (4.0×) | 59 s (43 to 115) |
| Processor, English, 78 s | 9.2× (10.8×) | 3.8× (4.1×) | 62 s (34 to 78) |
| Processor, German, 111 s | 10.3× (10.1×) | 4.9× (3.8×) | 75 s (52 to 86) |

- The app said 6× and 3× on a graphics card, 10× and 4× on the processor. Since 24 December recognition is quicker, the most accurate model by more than the others ([performance](../PERFORMANCE.md)), and the app says 3× and 2×, and 6× and 3×. Medians on the same three recordings and computer, at rest, five runs on the graphics card and three on the processor:

  | | Fast | Balanced | Most accurate takes |
  |---|---|---|---|
  | Graphics card: Czech, English, German | 3.2×, 3.3×, 4.1× | 1.6×, 1.4×, 2.1× | 6.7, 3.6, 6.7 s |
  | Processor: Czech, English, German | 5.8×, 3.4×, 8.9× | 3.0×, 2.3×, 4.0× | 18.4, 7.2, 18.9 s |
- **English without Fast, on a computer without a strong graphics card** (1 January 2027): on the processor alone Balanced recognised 78 s of English in 18.5 s and Fast in 22.0 s, the quickest of several runs while other work kept every core of the M4 Pro busy, so the difference between them says nothing. The slowest run of Balanced took 39 s, still half as long as the speech. In Czech, where such a computer now gets Most accurate, 112 s took 89.5 s with it and 41 s with Balanced. At rest all of them are several times quicker, as the table above shows.
- The first table: on an Apple M4 Pro, release build, four processor threads. Medians of five runs with the models taking turns, after one run that is not counted. All 90 runs finished.
- Other work ran on the computer meanwhile. The graphics card hardly noticed; the processor runs of one model spread from 1.7 to five times, so the ratio of the quickest runs, the ones least disturbed, stands in brackets. It is nearly the same in all three languages, and the app's numbers for the processor came from it until 24 December.
- The processor build is the same code told not to use Metal. Other graphics cards and processors were not measured, so on them the numbers say which model is quicker rather than exactly by how much.

## Again

```sh
cargo build --release -p nuzky-analysis
scripts/speech-models-bench.py fetch tmp-test/bench/audio
scripts/speech-models-bench.py words tmp-test/bench/audio <models folder>
scripts/speech-models-bench.py speed tmp-test/bench/audio <models folder>
```
