# Captions in more languages (3 Jan 2027)

Measured by Claude Opus 5.6 in every language that both Whisper and FLEURS have, with Nuzky's own recognition and the files Nuzky downloads.

## Decision

- **19 more languages are offered, marked Experimental**, because nobody who speaks them has tried Nuzky in them.
- **Japanese and Chinese are good enough too, but not offered yet.** They put no spaces between words, and correcting a word in the transcript has to find it in a caption without them, which gets a change of its own.
- **A language is offered when Most accurate gets fewer than 15 of 100 words wrong in it**, or 10 of 100 characters in Korean, Japanese and Chinese. That is the line of "good in" ([caption models](2026-12-23-caption-models.md)): more, and somebody would rewrite much of the captions.
- **A language is offered only where its letters can be drawn**: by a font of Nuzky's or of the device.

## Good enough

Out of 100 words said, how many the model wrote otherwise, left out or added:

| Language | Words | Balanced in 8 bits | Balanced | Most accurate |
|---|---|---|---|---|
| Arabic | 1094 | 29.9 | 29.7 | 11.6 |
| Bosnian | 1240 | 43.1 | 43.3 | 13.3 |
| Bulgarian | 1329 | 43.2 | 43.6 | 11.9 |
| Catalan | 1496 | 19.5 | 19.5 | 6.1 |
| Chinese | 2039 characters | 17.8 | 15.3 | 9.7 |
| Croatian | 1228 | 38.1 | 38.4 | 11.4 |
| Dutch | 1378 | 20.3 | 20.3 | 7.2 |
| Finnish | 984 | 35.4 | 32.7 | 10.7 |
| Galician | 1355 | 33.8 | 33.7 | 12.0 |
| Greek | 1526 | 35.8 | 35.7 | 14.0 |
| Indonesian | 1177 | 20.0 | 20.2 | 7.9 |
| Japanese | 3009 characters | 15.7 | 15.6 | 6.0 |
| Korean | 2698 characters | 9.5 | 9.2 | 4.3 |
| Malay | 1248 | 23.2 | 23.4 | 7.8 |
| Norwegian | 1275 | 26.8 | 27.0 | 11.1 |
| Portuguese | 1463 | 9.7 | 9.7 | 5.3 |
| Romanian | 1426 | 36.5 | 36.5 | 14.2 |
| Russian | 1219 | 11.7 | 11.8 | 6.0 |
| Serbian | 1168 | 37.6 | 38.4 | 13.7 |
| Swedish | 1163 | 27.8 | 27.9 | 9.6 |
| Turkish | 1085 | 18.5 | 18.0 | 7.7 |

- The recordings and the method are those of the caption models: the first 60 test recordings of each language in [FLEURS](https://huggingface.co/datasets/google/fleurs) (CC BY 4.0), read aloud by several people.
- Korean is compared by characters, as people put its spaces differently: by words Most accurate gets 16.9 wrong.
- Whisper writes Serbian in the Latin alphabet, which the Cyrillic of FLEURS is turned into before comparing.
- Whisper wrote some Chinese sentences in traditional characters. Nuzky turns them into simplified ones; before, 22.1 of 100 were wrong.
- Whisper writes who made the subtitles it learned from where nobody speaks: once in the Arabic, once in the Greek and in the first Chinese video tried in the app. Nuzky leaves out the known ones, which nobody says (`CREDITS` in `crates/analysis/src/speech.rs`); the numbers above still have them.
- Japanese was 31.6 until Nuzky's check for a sentence said again, which dropped true ones, compared phrases rather than words between spaces.

## Not offered

Most accurate gets this many words wrong:

- **Just above the line:** Macedonian 16.2, Filipino 16.3, Danish 16.5, Vietnamese 16.7, Hungarian 17.9, Estonian 19.3, and Thai 17.2 of its characters.
- **20 to 35:** Latvian 20.9, Azerbaijani 21.9, Urdu 22.9, Persian 24.2, Slovenian 24.5, Kazakh 25.9, Lithuanian 27.8, Hebrew 28.7, Cantonese 32.9 of its characters, Afrikaans 34.1, Hindi 34.6.
- **Over 35:** Swahili 36.5, Welsh 37.7, Armenian 45.8, Belarusian 53.2, Javanese 63.1, Tamil 72.8, Kannada 75.0, Gujarati 79.4, Marathi 84.8, Telugu 85.3, Bengali 93.9, Malayalam 98.9, Georgian 99.8, Nepali 101.6, Punjabi 110.5 and Khmer 112.5 of its characters.
- **Not measured, so not offered:** Amharic, Burmese, Hausa, Lao, Lingala, Luxembourgish, Maltese, Maori, Mongolian, Occitan, Pashto, Shona, Sindhi, Somali, Tajik, Uzbek and Yoruba, and the languages FLEURS does not have.

## Drawing them

| Writing | Drawn in | Checked |
|---|---|---|
| Latin | the font picked | each language's letters, macOS |
| Greek, Cyrillic | the font picked, else Inter or Oswald, whichever is closer | macOS |
| Arabic | SF Arabic, Geeza Pro, Segoe UI, Noto | macOS |
| Japanese | Hiragino Sans, Yu Gothic, Noto Sans CJK | macOS |
| Korean | Apple SD Gothic Neo, Malgun Gothic, Noto Sans CJK | macOS |
| Chinese | PingFang, Hiragino Sans GB, Microsoft YaHei, Noto Sans CJK | macOS |

**Not on an iPhone in Chinese.** Its only font with simplified characters keeps them in a format of Apple's own, which Nuzky's renderer draws as nothing. Somebody who adds a font with them, such as Noto Sans SC, gets Chinese there too.

Phrases in Chinese and Japanese end where the models of [BudouX](https://github.com/google/budoux) say; the characters are those of [OpenCC](https://github.com/BYVoid/OpenCC). Both are Apache-2.0.

## Again

```sh
cargo build --release -p nuzky-analysis
scripts/speech-models-bench.py fetch tmp-test/bench/audio
scripts/speech-models-bench.py words tmp-test/bench/audio <models folder> pt ja ar
```
