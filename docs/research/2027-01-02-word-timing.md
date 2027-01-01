# Exact word times and hesitation sounds in more languages (1 and 2 Jan 2027)

Measured by Claude Opus 5.6 for the languages Nuzky captions. Until now only Czech and English words were measured in the sound; in the other languages a cut went by Whisper's estimate.

## Decision

- **One more word timing model, for every language but Czech and English:** Meta's Omnilingual ASR, `omniASR-CTC-300M-v2`, in 8 bits (360 MB, [GGUF](https://huggingface.co/cstr/omniASR-CTC-300M-v2-GGUF)). Its [code and models are Apache-2.0](https://github.com/facebookresearch/omnilingual-asr), which allows commercial use. It is a wav2vec2 network like the two before, so Nuzky runs it with the same code.
- **One model per language is not worth it.** The best open ones, 220 to 373 MB each, are no more exact, and somebody who films in two languages would download both.
- **Czech and English keep their own models**, which are as exact and which people have already.
- **Each language has its own hesitation sounds**, cut as Czech and English ones are. Words that may mean something are only pointed at.

## Word times

How far the start of a word is from where it is said. "Over 100 ms" is the share of words further off than a tenth of a second, where a cut can clip a syllable.

| Language | Words | Estimate: median | over 100 ms | New model: median | over 100 ms | A model of its own: over 100 ms |
|---|---|---|---|---|---|---|
| German | 1291 | 100 ms | 50.3 % | 20 ms | 5.0 % | 6.6 % |
| Polish | 961 | 85 ms | 42.4 % | 20 ms | 3.5 % | |
| Spanish | 1452 | 85 ms | 44.6 % | 20 ms | 1.9 % | |
| French | 1391 | 85 ms | 44.2 % | 20 ms | 2.4 % | |
| Italian | 1513 | 105 ms | 52.7 % | 30 ms | 11.5 % | 10.0 % |
| Ukrainian | 1044 | 123 ms | 55.6 % | 20 ms | 5.7 % | |
| Portuguese | 1322 | 80 ms | 42.0 % | 30 ms | 3.8 % | |
| Russian | 1112 | 70 ms | 37.9 % | 20 ms | 5.1 % | |
| Bulgarian | 1125 | 90 ms | 46.5 % | 20 ms | 5.2 % | |
| Turkish | 978 | 100 ms | 49.5 % | 20 ms | 5.1 % | |
| Swedish | 1029 | 100 ms | 48.9 % | 30 ms | 7.3 % | |
| Croatian | 1065 | 95 ms | 48.4 % | 30 ms | 17.2 % | |
| Bosnian, by the Croatian reference | 1037 | 115 ms | 53.5 % | 30 ms | 16.6 % | |
| Czech | 1010 | 95 ms | 48.7 % | 30 ms | 5.0 % | 5.5 %, which the app uses |
| English | 1230 | 65 ms | 37.6 % | 20 ms | 4.9 % | 4.6 %, which the app uses |
| Slovak | 1167 | 95 ms | 47.0 % | 5 ms | 0.2 % | the yardstick here, see below |

- The recordings are those of the [caption models](2026-12-23-caption-models.md): the first 60 test recordings of each language in FLEURS, read aloud by several people. The words are what Most accurate recognised, so its mistakes are in them; a word counts when it is the same as in the text.
- The reference is the [Montreal Forced Aligner](https://montreal-forced-aligner.readthedocs.io) 3 with its own models, a tool phoneticians measure with, given the exact text. It shares nothing with the models measured. Its model for Italian is an older and weaker one, and there the model made for Italian comes out the same, so what is left is likely the reference's.
- It has no Slovak. There the reference is a wav2vec2 model trained on Slovak alone ([comodoro/wav2vec2-xls-r-300m-sk-cv8](https://huggingface.co/comodoro/wav2vec2-xls-r-300m-sk-cv8)), run by the same code, so the two agree more easily. The same comparison in Czech gives 47.5 and 0.4 %.
- "Estimate" is what the app did: Whisper's times moved into the nearest pause.
- Read speech has clearer words than talk. The numbers compare the ways of measuring rather than predict one video.
- **Without a reference to trust** are Dutch, Greek and Romanian, whose reference models are old and start 1 to 9 % of the words in silence, and Arabic, Catalan, Finnish, Galician, Indonesian, Malay, Norwegian and Serbian, which have none. There the sound itself is the yardstick: a word that starts where nobody speaks for the next 60 ms is misplaced.

  | Words that start in silence | nl | el | ro | ar | ca | fi | gl | id | ms | no | sr |
  |---|---|---|---|---|---|---|---|---|---|---|---|
  | Estimate | 3.7 % | 1.6 % | 0.1 % | 4.0 % | 7.5 % | 13.6 % | 5.7 % | 0.4 % | 0.2 % | 2.9 % | 6.0 % |
  | New model | 0.5 % | 1.0 % | 0.0 % | 2.9 % | 0.6 % | 2.4 % | 0.1 % | 0.0 % | 0.6 % | 0.9 % | 5.9 % |

  It finds only some mistakes, so it says that the model is no worse, not how exact it is. In German it gives 4.5 % before and 2.8 % after.
- **Korean keeps the estimate.** The model knows its syllables as thousands of letters, and keeping the chance of each for every 20 ms of speech would take hundreds of MB.
- It costs as much as the Czech model: 12 minutes of Czech on an M4 Pro took 43 s and at most 1.65 GB, with the Czech model 35 s and 1.55 GB, with other work on the computer.

## Hesitation sounds

**In live speech nothing goes that belongs there either.** 47 minutes each of Slovak, German, Polish, Spanish, French and Italian from the European Parliament ([VoxPopuli](https://github.com/facebookresearch/voxpopuli), CC0; it has no Ukrainian), 33,592 words, recognised by Most accurate and measured by the new model. Remove retakes and pauses would take three unfinished attempts, all of them given up by the speaker ("qui est... qui est incroyable", "Troppi... troppi tentennamenti", "c'è il... Il problema è"), and six words are only pointed at, such as "Señor comisario, bueno, quiero" and "En fait, 2015".

**Whisper rarely writes the sounds themselves.** It wrote none in those 33,592 words, though people hesitate there. Such a sound is then a pause that a voice fills: with exact word times Nuzky finds it in the sound in every language, as it does in Czech and English, and shows it as Hesitation. The lists matter where Whisper does write it, and for transcripts made with ElevenLabs, which Nuzky asks to write them.

**Not every voice between words is a hesitation.** The same recordings had 344 such voices, and in at least 45 of them the text has words that Whisper left out, which Remove retakes and pauses would have cut as hesitations, in Czech and English too. Now Nuzky hears again the places where the word timing model hears more than the text says, which it did only in Latin letters before, and then asks that model about every voice left: one in which it hears letters other than a drawn-out vowel, as in "ähm", is words and no hesitation. Nor does cutting or speeding up a longer pause take them, unless the words on both sides go too. Checked on the voices with what is said around them, cut out and recognised again: in six languages 15 of the 43 places with missing words still have a voice that is cut. The model hears no letters in 14 of them and "emi" in one; what is there is the hesitation beside the words.

**In ordinary sentences nothing goes.** Every different sentence of FLEURS, about 1950 and 32,000 to 49,000 words a language, went through what Remove retakes and pauses cuts: none of the 286,000 words in Slovak, German, Polish, Spanish, French, Italian and Ukrainian was taken, and six were pointed at. The first measurement left no room between words, so a sound could not be cut at all; measured again with 120 ms, the "Eee" of the laptop ASUS Eee PC went in five of them, and since then a sound written with a capital inside a sentence is a name.

**Nineteen more languages.** In 725,000 words of such sentences nine places would go: two that the text really says twice, one misspelt word, and six phrases that come again with another ending, such as the Romanian "fie de câteva ore, fie de câteva zile" ("a few hours or a few days"). Czech and English sentences like these are cut the same way. 33 words are pointed at. In 21,401 words of live Dutch, Finnish, Romanian and Croatian three beginnings given up by the speaker would go and nothing else. The other languages have no live speech in VoxPopuli, so there only the written sentences are checked.

## Reels without an AI

German, Polish, Spanish, French, Italian, Ukrainian and Portuguese got the lists of words by which Czech and English reels open well (`crates/analysis/src/moment_words.rs`), and Slovak its own in place of the Czech ones. In the live speech above, six languages with twelve reels each, 20 of the 72 opened with words that lean on what was said before ("Ma per questo", "Cela rappelait", "Dann haben wir"). With the lists it is five, and questions still open a reel. Ukrainian and Portuguese have no such recording, so their lists are written by the same rules and not tried.

## Again

```sh
cargo build --release -p nuzky-analysis
scripts/speech-models-bench.py fetch tmp-test/bench/audio
scripts/speech-models-bench.py words tmp-test/bench/audio <models folder>     # keeps each transcript beside the sound
scripts/word-timing-bench.py split tmp-test/bench/audio tmp-test/bench/ref     # sentences for the aligner
mfa align tmp-test/bench/ref/de german_mfa german_mfa tmp-test/bench/ref/de-aligned --output_format csv
target/release/nuzky-analyze tmp-test/bench/audio/de.wav words --lang de --transcript tmp-test/bench/audio/de-large-v3-turbo-q5_0.json --timing-model <model.gguf> > times.json
scripts/word-timing-bench.py score tmp-test/bench/audio tmp-test/bench/ref times.json de
```
