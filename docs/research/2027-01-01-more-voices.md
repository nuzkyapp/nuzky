# Natural voices in ten more languages (1 Jan 2027)

Which languages MOSS-TTS Local 1.5, the model of [the natural voices](2026-12-24-voices-in-the-app.md), reads well enough to be offered. Work by Claude Opus 5.6, everything **run** on an M4 Pro with 24 GB. An agent cannot hear: Whisper large-v3-turbo wrote down the words, ECAPA-TDNN said whether a voice stays itself (1 is the same). **Nobody who speaks these languages has listened**, so the app marks them Experimental.

## What is offered

A woman and a man each. Words wrong are of the words read, in sentences of FLEURS; in the second group also in six sentences each such as people say in videos. The last column is how many of 100 words the same Whisper gets wrong when people read FLEURS ([here](2026-12-23-caption-models.md) and [here](2027-01-03-more-languages.md)). So few sentences tell a bad voice from a good one, not two good ones apart.

| | Woman | Man | People |
|---|---|---|---|
| German | 0 of 46 | 1 of 46 | 5.9 |
| French | 3 of 57 | 0 of 57 | 7.3 |
| Spanish | 1 of 59 | 2 of 59 | 4.1 |
| Italian | 1 of 58 | 4 of 58 | 3.2 |
| Dutch | 0 of 60 | 2 of 60 | 7.2 |
| Polish | 4 of 119 | 3 of 119 | 7.8 |
| Portuguese | 3 of 138 | 6 of 138 | 5.3 |
| Romanian | 6 of 142 | 10 of 142 | 14.2 |
| Russian | 5 of 112 | 4 of 112 | 6.0 |
| Turkish | 3 of 105 | 8 of 105 | 7.7 |

- Each voice was made up by the model without a recording to follow, several a language, and read after its own clip. Where the voices of a language read it worse, one made up in another language reads it: the Spanish, Dutch, Polish and Turkish women, and both Romanian voices.
- The voices of the last five languages stay themselves, 0.54 to 0.86 in each sentence, the Polish man 0.43 to 0.78. The two voices of a language are less alike than that.
- In the app every reading is heard by the word timing model, and a sentence with a lost word is said again, as in Czech. In these languages that model writes numbers and units as 24 and km, so it missed the words said for them and a German sentence with a date and a price was refused. Such words now count as said where the voice speaks for at least 0.02 s a letter; those it did say took 0.024 s or more.
- So where a number is missing, only the silence tells. In 21 more texts with prices, times, shares and scores Whisper found none missing. One end of a sentence was: Nuzky itself cut off what follows the last written word it knew, such as "dreißig" after "18:30 Uhr". Now every spoken word belongs to a written one.
- A sentence with a date, a time and a price was read in the app by one voice of each language, and by the other on the command line.

## What is not

- **Swedish**: of five voices only one woman said most words; the best man turned "bröd utan att knåda" into other words.
- **Greek**: one sentence of the man and words in both samples came out as others, and Whisper gets 14 of 100 words wrong when Greeks read, so it cannot tell whether that is the voice.
- **Finnish**: most voices say a word wrong.
- **Arabic**: endings of words are swallowed.
- **Malay**: noise under the voice, and no woman.
- **Japanese, Chinese, Korean**: no check here that every word was said.
- The model does not speak the other languages Nuzky captions.

## Numbers and sentences

Dates, times, amounts, percents and units go through the same rules as in Czech (zyphra-textnorm), tried in every language offered. Those rules take the shape 16:9 and the score 3:1 for times and 24/7 for a fraction, so Nuzky says them as two numbers, in German with "zu" between them, and leaves only Polish and Romanian scores to the rules. It reads German times, "Min.", 4K and 8K itself. A sentence no longer ends after "24." in "24. Dezember" or after titles such as "Dr." and "M.".
