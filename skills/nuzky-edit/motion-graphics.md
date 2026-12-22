## Motion graphics

A graphic makes the viewer see the sentence: who is there, what happens to what, what changes on which word. You invent the scene and say it in a few values; Nuzky builds, lights, letters, animates and lays it out for wide and vertical videos, keeps it clear of the speaker and the captions, and carries the look through the video.

What the user asks for now comes first, then their style, then your own eye. When they say nothing of the look, take it from the video: a playful or personal one gets a rich scene, a company's a calm one with as much thought in it.

### First the scene, then the graphic

For each moment worth seeing, write one line before you build: the sentence, the scene that shows it, and what changes on which word. Look for the event in it, not for its nouns: "the bridge gave way" is a bridge that is cut in two on its word, not the word BRIDGE by a picture of one; "we carried it all uphill" is someone small under a load that grows. Things that are listed each do something of their own. Drop a moment whose best scene is an icon over its caption.

Then, inside a run, all of them in one `apply_edits`: `{"type":"addGraphic","startUs":…,"scene":{"kind":"list","title":"What the trip took","look":"paper","color":"#7A3B2E","items":[{"text":"Two tents","icon":"tent","act":"hit","with":"cloud-lightning","at":<start_us of its word>}, …]}}`. Start 0.6 to 1 s before the first `at`. Leave `durationUs` out: it stays until it has been seen and read.

| kind | shows | fields |
|---|---|---|
| `scene` | things and people together, few words or none | `items`; `layout` `around` (the first in the middle), `row`, `crowd` (the first in front) |
| `list` | things one after another, each on its word | `items`; `"no": true` crosses one out |
| `number` | a figure and what it is about | `value`, `unit`, `decimals`, `note`, `icon`, `act` |
| `compare` | who has how much, true to scale | `items` with `value`; `unit` |
| `share` | so many of so many people | `value`, `of` (100), `note` |
| `title` | a claim, a hook, the end | `note`, `icon`, `act` |
| `quote`, `proof` | someone's words; a picture of the project with its sentence marked | `note` (who); `assetId`, `crop`, `mark` `[left, top, right, bottom]` in shares |

- Every kind takes `title`, under 40 characters; `*words*` in it are marked. An item has `text` (under 20), `icon`, `act`, `with`, `at`.
- `icon`: the thing, in English: `tent`, `bridge`, `anchor`. People are `person`, `man` or `woman` with a mood and where they look: `man worried left`, `woman asleep`.
- `act`: what happens to it, with the thing in `with`: `fill` (they fall in), `spill` (they fly out), `pile`, `rain`, `hit`, `cut`, `fly` (one flies past), `grow`, `shrink`, `shine`.
- `at`: the timeline time of the word it happens on, for each item, or for the whole graphic's figure, title or mark.
- `look`: `studio` (a built set in 3D with the speaker standing in it; only while they are on screen), `poster` (a printed landscape the camera travels), `paper` (cut-outs on a sheet), `shot` (straight in the picture; `color` is the letters'), `clean` (precise and quiet, for a company).
- `color`: the ground, `#RRGGBB`, from the footage or the subject and bold against it; `accent`: what stands out on it; `font`: a bundled family, for a brand.
- `side`: `left` or `right`, where the shot is empty. `size`: `full` covers a wide picture; `set` puts the speaker into the graphic, as `studio` always does. Finding the person takes a minute or two and starts as soon as the graphic is in (`preparing` in the answer): add the captions, sounds and music meanwhile and look at the frames last.

`look`, `color`, `accent` and `font` hold for the whole video: give them once. Vary what follows: the kind, the act, the side, one strong moment among lighter ones, the speaker alone in between. Never show what the captions already say.

`apply_edits` lists `findings`: fix them. Look at all graphics in one `inspect_frames(times_us)`, one moment each, about 1 s after its last `at`. Change one by sending only what changes: `{"type":"updateGraphic","clipId":…,"scene":{"side":"right"}}`; do not build it again by hand. What no kind can show is a scene of your own: the graphic-scenes topic, only then.
