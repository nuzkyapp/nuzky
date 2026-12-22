## Motion graphics

A graphic makes the viewer see what is being said: the thing itself, who feels what, how much, what against what. Nuzky draws, letters, animates and lays out designed graphics from a few values, for wide and vertical videos at once, and keeps them clear of the speaker by moving the video aside. Your work is the idea, the few words and the timing.

What the user asks for now comes first, then their style, then your own eye. A brand's colours and font, "calm", "crazy", "only numbers": all of it can be said below, and what cannot is a scene of your own (the graphic-scenes topic).

Inside a run: `{"type":"addGraphic","startUs":…,"scene":{"kind":"list","title":"Na co šetříš?","color":"#F2B632","items":[{"text":"Nový mobil","icon":"device-mobile","at":<start_us of its word>}, …]}}`. Leave `durationUs` out: it stays until it has been read, or give it to end with the thought.

| kind | shows | fields |
|---|---|---|
| `scene` | an idea as a picture: people and things together | `items` with `icon`, a word or two of `text` where needed; `layout` `around` (the first in the middle), `row`, `crowd` (the first in front, only it with words) |
| `list` | items, each large with its picture as it is said | `items` with `text`, `icon`; `"no": true` crosses one out |
| `number` | one figure | `value`, `unit`, `decimals`, `title`, `note`, `icon` |
| `compare` | bars of true length | `items` with `text`, `value`, `icon`; `unit` |
| `share` | so many of so many people | `value`, `of` (100), `note` |
| `title` | a claim, a hook, a new part, the end | `title`, `note`, `icon` |
| `quote` | someone's words | `title`, `note` (who), `icon` |
| `proof` | a picture of the project, with the part that matters marked | `assetId`, `crop`, `mark` `[left, top, right, bottom]` in shares of the picture, `title`, `note` |

- `at`: the timeline time of the word it comes in on, on an item or on the whole graphic (its number, its mark). Give one to everything that is said. Start the graphic 0.6 to 1 s before its first `at`.
- `icon`: what it shows, in English, one or two words: `piggy-bank`, `house`, `hourglass`, `airplane`. People are `person`, `man` or `woman` with a mood and where they look: `person happy`, `person worried left`, `woman asleep`, `man surprised up`.
- `*Words*` between asterisks in `title` are marked as with a highlighter. Keep a title under 40 characters and an item under 20.
- `color`: the ground, `#RRGGBB`. Take it from the footage or the subject, bold enough to stand against the picture: the plant, the jacket, the lamp, the brand. `accent`: what pictures are filled with. `font`: a bundled family, for a brand.
- `look`: `poster` (a field of colour, thick printed pictures), `shot` (large, straight in the picture; `color` is then the letters', so pick one that stands out from the footage), `clean` (quiet, for a company), `paper` (a printed sheet).
- `side`: `left` or `right`, away from what the shot shows. `"size"`: `full` covers the picture, for an idea or the end; `set` puts the speaker, cut out, into the graphic, the pictures of a `scene` around them, for the one or two strongest moments: `inspect_frames` then names a job to wait for.

`color`, `accent`, `font` and `look` hold for the whole video: give them once, the next graphics take them over.

Think of the picture first. "Everyone is watching you" is a `set` with an `eye` in each of four items, coming one after another around the speaker, not a list of words. Vary what comes after each other: the kind, the side, one full picture among those at the side. A graphic for every point worth seeing, and the speaker alone in between. Do not show what the captions already say.

`apply_edits` lists `findings` for each graphic: fix them. Then look at all of them in one `inspect_frames(times_us)`, one moment each, about 0.5 s after its last `at`. Change one by sending only what changes: `{"type":"updateGraphic","clipId":…,"scene":{"side":"right"}}`. The user can change the words and numbers later in the inspector.
