# Editing style

Nuzky measured how these recordings became their finished cuts. An agent editing through Nuzky follows the rules and numbers here instead of the general defaults in nuzky://guide, and keeps the defaults for anything this file does not cover. Edit this file by hand to change the style; delete it to go back to the defaults.

| Recording | Language | Length | Finished cut | Length |
|---|---|---|---|---|
| Garden talk | en | 4:10.0 | Garden talk, as edited | 1:20.0 |
| Tomato test | en | 3:05.0 | Tomato test, as edited | 1:02.0 |

## Your rules

The creator's own instructions. They win over every rule below and over the guide.

- Cover for Northwind: the logo from northwind.example/logo.png at the top right, the title in #2FA36B, 160 px high.
- Captions always on one line, except in podcasts.
- Never cut my sign-off "Stay curious".

## Settings

| Setting | Value |
|---|---|
| edit_transcript shorten_pauses_us | 200000 |
| Cuts per minute | 18.0 |
| build_captions max_words | 3 |
| build_captions max_chars | 16 |
| build_captions style | {"bold":true,"color":"#ffffff","fontSize":90.0} |
| Base framing | scale 1.10, x 0.000, y -0.030 |
| Zoom in | to scale 1.25, 5.0 per minute |

## What gets cut

The finished cuts kept 610 of 980 recognised words (62%) and 2:22.0 of 7:15.0 recorded (33%). That share is what the rules below produced, not a goal: never cut a sentence only to get closer to it.

### Sentences said once

Of 40 sentences said only once, the creator kept 37 (93%). When unsure whether to cut a sentence said once, keep it.

- Garden talk 0:03.2 kept "Tomatoes want sun and patience."
- Garden talk 1:10.4 kept "Water them in the morning."
- Tomato test 0:42.0 kept "This one tastes like summer."

### Restarted sentences

An attempt at a sentence that the creator then said again: 9 cut, 21.0 s in total. The creator kept the latest attempt 9 of 9 times, 2 times even though an earlier attempt had more words. Cut every earlier attempt, including half sentences that trail off, and keep the latest one even when an earlier attempt is longer or more complete.

- Garden talk 0:18.9 cut "Put them somewhere", kept the retake "Put them somewhere warm and bright."
- Garden talk 2:01.0 cut "You can also use", kept the retake "You can also use coffee grounds."
- Tomato test 1:15.5 cut "The second one", kept the retake "The second one is too sour."

### Dropped passages

Whole sentences said only once and still cut, such as side remarks and points the video does not need: 3 cut, 9.0 s in total, typically 3.0 s each. Weigh every sentence against the point of the video; these examples show what this creator leaves out.

- Garden talk 1:36.8 cut "My neighbour is mowing again." (3.1 s)
- Garden talk 2:52.3 cut "Where did I put the shears." (2.8 s)
- Tomato test 2:20.6 cut "It is really hot today." (3.1 s)

## Pauses

Silences heard between speech. The cut leaves 20 a minute with a median of 170 ms and 90% at most 200 ms; the longest is 260 ms. The recording had 15 a minute with a median of 820 ms and the longest 4900 ms.

| Silence | In the recording | In the cut |
|---|---|---|
| 80 to 300 ms | 20 | 41 |
| 300 to 600 ms | 11 | 0 |
| 600 ms to 1 s | 9 | 0 |
| 1 s or more | 25 | 0 |

Shorten every pause longer than 200 ms to that length. Times in the examples are in the finished cut.

- Garden talk 0:12.4 "in the morning" | "and never at": 190 ms in the cut
- Garden talk 0:40.1 "warm and bright" | "that is all": 200 ms in the cut
- Tomato test 0:22.0 "like summer" | "the second one": 170 ms in the cut

## Cuts

42 cuts, 18.0 per minute of finished video. Pieces of the recording last a median of 2.9 s between cuts.

- Garden talk 0:04.7 "sun and patience" | "Water them in": 0.7 s of the recording left out
- Garden talk 1:24.6 "coffee grounds" | "Pick them when": 1.2 s of the recording left out
- Tomato test 1:02.1 "too sour" | "This one tastes": 4.9 s of the recording left out

## Captions

310 captions, 109 per minute. One word: 12%, two: 40%, three: 48%, more: 0%. 95% of captions have at most 16 characters. They sit with their middle at 65% of the frame height (transform y 0.15). They are drawn in the editor's default font bold, 90 pixels, #ffffff, on a frame 1080 pixels across its shorter side. Times in the examples are in the finished cut.

- Garden talk 0:00.0 "Tomatoes want sun" in the cut
- Garden talk 0:31.5 "in the morning" in the cut
- Tomato test 0:28.4 "like summer" in the cut

## Zoom

Nuzky transform: scale 1 fits the recording, x and y move it by fractions of the frame. Times in the examples are in the finished cut. Every clip of the recording is framed at scale 1.10, x 0.000, y -0.030 unless zoomed. The zoom changes 24 times, 10.0 per minute of finished video. Zoom even when the user does not ask for it.

- Garden talk 0:01.2 scale 1.10, x 0.000, y -0.030 on "Tomatoes want sun and patience"
- Garden talk 0:43.6 scale 1.10, x 0.000, y -0.030 on "You can also use coffee"
- Tomato test 0:11.8 scale 1.11, x 0.000, y -0.030 on "This one tastes like summer"

### Zoom ins

12 instant zoom ins to a median scale of 1.25, 100% of them at a cut. A zoom in lasts a median of 2.4 s before zooming back out. Split the clip where the sentence starts and set its scale.

- Garden talk 0:02.8 zoom in at a cut from 1.10 to 1.25 on "Water them in the morning"
- Garden talk 0:56.0 zoom in at a cut from 1.10 to 1.25 on "Pick them when they are"
- Tomato test 0:38.9 zoom in at a cut from 1.10 to 1.26 on "The second one is too"

## Spelling

Words speech recognition gets wrong, as the creator corrected them. After transcribing, correct them with correct_words wherever they are heard. Times in the examples are in the finished cut.

| Recognised | Should read | Times |
|---|---|---|
| northwint | Northwind | 4 |
| a | the | 1 |
| it | its | 1 |
| shares | shears | 1 |
| video | video | 1 |

- Garden talk 0:03.3 "northwint" corrected to "Northwind"
- Garden talk 0:12.8 "a" corrected to "the"
- Tomato test 0:41.2 "northwint" corrected to "Northwind"
