## Motion graphics

A small animated graphic that belongs to this video: a name, a number that counts, a list that ticks, a chart, a quote, a word underlined as it is said. You write it as a **scene**, plain JSON that Nuzky lays out, animates and draws over the footage, the same in the preview and the export. You never place pixels: layout, type roles, the theme and the motion presets decide spacing, hierarchy and timing; your work is the content, the structure and the timing against the speech. It has to look like a motion designer made it for this video. Look at it, fix it, look again.

### First, the one scene

Before any graphic, ask which one scene would explain what this video is about, and how it changes as the speech goes on: what stands there at first, what arrives, what turns, breaks or goes dark, on which words. Build that scene with the graphics-3d topic and let it carry the idea: one place that develops over its sentences, not a new picture for each. When the user, their style or the video's owner wants it calm or flat, make it a flat scene as below, by the same question.

### Data has designs of its own

A real number, a comparison, a list or a quote needs no scene from you: in place of `scene` send what it says, `{"type":"addGraphic","startUs":…,"scene":{"kind":"compare","title":"Rain in May","unit":"mm","color":"#24435C","accent":"#F08A4B","items":[{"text":"Coast","value":84,"at":<start_us of its word>},{"text":"Hills","value":131,"at":…}]}}`, without `durationUs` and `cues`. Nuzky lays it out for wide and vertical, times it, moves the speaker and the captions aside and keeps it off the face.

- `number`: `value`, `unit`, `decimals`, `title`, `note`, `icon`, `at`. `compare`: `items` with `value`, drawn to scale; `unit`. `list`: `items` with `text`, `icon`, `"no": true` to cross one out. `quote`: the words in `title`, whose they are in `note`.
- A title under 40 characters, an item under 20. `icon` is a thing in English, such as `tent`.
- `look`: `studio`, a built 3D set with the speaker in it, or `clean`, a quiet page beside them. `color` is its ground and `accent` what stands out: those of your scene. `side`: `left` or `right`. They hold for the video's next ones.
- Change one by sending what changes: `{"type":"updateGraphic","clipId":…,"scene":{"side":"right"}}`.

An idea, a feeling or a metaphor is not data: that is the scene above.

### Workflow

1. Read get_transcript. A graphic belongs to a moment: the words it supports, their `start_us`.
2. `inspect_frames` where it goes, on the video's canvas: where faces, hands and what a screen recording shows are, and how bright the background is.
   For a screenshot as evidence, `inspect_image` it at its full size first: find where the sentence the speaker reads out sits, as shares of the picture's width and height, to aim the zoom and the highlighter at it.
3. Inside a run, `apply_edits` `{"type":"addGraphic","startUs":…,"durationUs":…,"scene":{…},"cues":[{"name":"price","timeUs":<start_us of the word>}]}`. The result names the new clip in `select` and lists its `findings` in `graphics` (below). A scene Nuzky cannot draw is refused with `GRAPHIC_BROKEN` and the node's path; fix it and send it again.
4. `inspect_frames` with `clip_id` of the graphic, and `safe_area: true` on a vertical video: a contact sheet across the whole graphic over its footage, or at your `times_us`, with its findings, the contrast of each text and how each node moves (below). Judge it as a person would publish it: spacing, alignment, what it covers, whether its text reads over the footage. Stills hide easing, so read the motion numbers too. On a vertical video, also run `analyze(kind: "covered_faces")`: it finds a graphic over the speaker's eyes or mouth (`kind` `graphic`, `label` the scene's name) and suggests a place clear of the face; move it there only after the user agrees, as the reframe topic says.
5. Fix every finding and change it with `{"type":"updateGraphic","clipId":…,"scene":{…}}` until it is right, then inspect it again. `get_state` lists in `graphic_issues` a graphic that draws nothing, a text cut short because it does not fit and a cue whose word was cut.

The user may later change the graphic's inputs, trim it, split it, cut words under it or switch the video between 16:9 and 9:16. Trimming keeps its entrance and exit, a split carries its motion on, a cut under it keeps it one clip, and cues follow their words. Make it survive a name twice as long and a number with three more digits.

### Units, canvas, safe area

- Sizes are in **u**: 1/1080 of the canvas's shorter side on 16:9 and square videos. On vertical videos a graphic is drawn 1.25 times larger, so it reads on a phone: a u there is 1.25/1080 of the width.
- The graphic stays in the **safe area**. On 16:9 that is 5% in from every edge (x 96 to 1824 u, y 54 to 1026 u). On 9:16 it leaves room for the Reels and TikTok interface: x 48 to 720 u, y 200 to 1136 u, 672 u wide.
- Keep gaps and paddings on an 8 u grid (8, 16, 24, 32, 48). Text sizes come from roles.

### Scene

```json
{
  "name": "Lower third",
  "inputs": { "name": "nameNode" },
  "theme": { "accent": "#FFD400" },
  "artboard": { "anchor": "bottomLeft", "w": 800, "offset": [0, -16] },
  "root": { "type": "plate", "children": [ … ] }
}
```

- `name` shows on the timeline. `inputs` maps an input name to the id of a text or number node; the user changes them later without you in the inspector, which labels each field with its input's name, so name inputs as a person reads them (`name`, `role`, `count`, not `t1`), and `values` in addGraphic or updateGraphic sets them (`{"name": "Jana Nováková"}`). Make the name, the title, the numbers and the list items inputs.
- Times are seconds from the graphic's start. Anywhere a time goes you can write a number, a cue's name, `"price+0.3"`, `"price-0.2"`, `"end-0.5"` or `"start+1"`. A **cue** is a word of the speech: give `timeUs`, the word's `start_us` from get_transcript, and Nuzky ties the cue to that moment of the recording, so it stays on the word after later cuts.
- `theme` (all optional): `font` (bundled only: Inter, Montserrat, Oswald, Bebas Neue, Anton, Lexend, Poppins, Roboto; default Inter), colours `text` (#FFFFFF), `muted` (#FFFFFFB8), `accent` (#FFD400), `plate` (#0C0C0EE0), `ink` (#0C0C0E, text on accent or light plates), `radius` (14 u, a plate's corners), `shadow` (true: a soft shadow under text that is not on a plate), `separator` ("," between thousands). Take the creator's colours and font from their style or their captions when there are any.
- `artboard`: `anchor` is a corner, edge or the centre of the safe area (`topLeft`, `top`, `topRight`, `left`, `center`, `right`, `bottomLeft`, `bottom`, `bottomRight`). `w` and `h` (u) are optional; without them it hugs its content. It is never larger than the safe area: when its content does not fit even with every text at its role's minimum, such as boxes wider than the safe area, the whole graphic is drawn smaller, and `text_small` names the texts that end up under their minimum. `offset` [x, y] nudges it in u. The clip's transform moves it from there.
- `portrait` (optional) `{ "artboard": {…}, "root": {…} }` replaces either on vertical videos, when the graphic needs another layout there.
- Colours: a theme name (`text`, `muted`, `accent`, `plate`, `ink`, `white`, `black`, `transparent`) or `#RGB`, `#RRGGBB`, `#RRGGBBAA`.

### Nodes

Every node has `type` and optionally `id` (for inputs, `on` targets and sizes). Unknown fields are errors.

**Text** `{"type": "text", "text": "Hello"}` or `"spans": ["Cut ", {"text": "silences", "color": "accent", "weight": 800}, " fast"]`. A changed input keeps each span's look on its words while they are still there.
- `role` picks from the type scale; pick by role, not by size:

  | role | size | weight | minimum | lines | |
  |---|---|---|---|---|---|
  | `display` | 112 | 800 | 64 | 2 | big numbers, one-word statements |
  | `title` | 56 | 700 | 36 | 2 | names, headlines |
  | `body` | 36 | 500 | 28 | 3 | supporting lines, list items |
  | `label` | 24 | 650 | 20 | 1 | a small kicker or unit, uppercase and tracked |

- Optional: `color` (default `text`), `size` (u, near the role's), `weight` (100 to 900; a font without it draws its nearest one), `font`, `case` (`upper`, `none`), `tracking` (em), `lineHeight`, `textAlign` (`left`, `center`, `right`), `maxLines`, `shadow`. Text wraps up to its lines, then shrinks to its role's minimum, then ends in an ellipsis; `maxLines: 1` keeps a name on one line. Lines are balanced. Texts and numbers of one role and size that read as one list share one size, the smallest any of them needs: the children of one stack, row or plate, and the texts at the same place in each of its children, as the text in each row of a dot and a text. A row too narrow for its items shares its width: an item that needs less than an equal share keeps its width and the others split the rest. A number shrinks to its role's minimum but is never cut.
- A text's box runs from the cap height of its first line to the baseline of its last, so gaps between texts are optical.

**Number** `{"type": "number", "value": 12400, "prefix": "$", "suffix": "%", "decimals": 1, "separator": " "}`: tabular figures, its width reserved for its widest value, so digits do not jump while counting. Role `display` by default. Animate it with the `count` preset or `value` keyframes; an input sets its final value.

**Box** `{"type": "box", "w": 200, "h": 8, "fill": "accent", "radius": 4}`, optional `stroke`, `strokeWidth`, `dash` [on, off] in u. **Ellipse** the same with `w` and `h`.

**Shadow**: a box, ellipse, image, plate or any container with a `fill` takes `"shadow": true`, a soft shadow below it (`blur` 36, `y` 14, black at 42 %), or `"shadow": {"color": "#00000080", "blur": 24, "x": 0, "y": 12}` (u; `blur` 0 to 200, `x` and `y` -200 to 200). It follows the outline, rounded corners and ellipses included, and the node's moves, scale, tilt and opacity. A text's `shadow` stays `true` or `false`.

A size may be a share of numbers, so a chart keeps true proportions when the user changes a value: `"w": {"value": "p2", "of": ["p1", "p2", "p3"], "max": 600}` is 600 u for the largest of the three number nodes and less for the others.

**Image** `{"type": "image", "id": "shot", "assetId": "<id of a picture of the project>", "w": 760}`: a picture the project has, such as a screenshot of a tweet, a headline or a chart, upright as the file says, transparency kept. Give `w` or `h` in u, or `"w": "fill"`, and the other side follows the picture; with both, it fills the box and cuts off what does not fit, from the middle. To let lines of text in it be read, never zoom until their ends are cut off: give `parts`, a list of pieces `[left, top, right, bottom]` as shares of the whole picture, each a run of whole words on one line and tight around it. They stand one after another like words in a paragraph, `h` u tall (56), in rows as wide as `w`, on whatever plate you put them on; `mark` `{"at": cue, "dur": 0.5, "color": "#FFE45C", "parts": [0, 1]}` runs a marker over them, or over those it names. `crop` `[left, top, right, bottom]` cuts those shares off the picture first, as a clip's crop does, to show one part of a tall screenshot. `radius`, `stroke` and `strokeWidth` as a box. A video is refused: put it over the footage with `addPictureInPicture` or `addOverlay`. Nuzky draws it from the file's own pixels, so a zoom to three times its size stays sharp as far as the file allows. An image is an `on` target: a path drawn on it has 0 to 100 of the part of the picture it shows. With `w` or `h` alone and no crop that is the whole picture, so where something is in the picture `inspect_image` shows, as a share of its width and height times 100, are its coordinates; a crop, or `w` and `h` together, moves them.

**Path** `{"type": "path", "d": "M0 50 L100 50", "stroke": "accent", "strokeWidth": 6}` (SVG path data; optional `fill`, `cap` `round` or `butt`, `dash`):
- with `w` and `h`, `d` is in 0 to 100 on both axes of that box,
- with `"on": "id"` or `"on": "id#2"`, `d` is in 0 to 100 of that node's box, or of span 2 of that text (spans count from 0): y 0 is the cap height and y 100 the baseline, so an underline is at y 115 to 130. `pad` (u) grows the box. It takes no space in the layout; put it in the same container as its target or above it,
- otherwise `d` is in u.
`trim` (0 to 1, animatable) draws part of the stroke; `trimStart` cuts its start.

`"blend": "multiply"` on a box, ellipse or path mixes its fill and stroke with what the graphic drew under it, so a yellow highlighter over a screenshot leaves the text dark and readable; `"screen"` lightens instead. It mixes only with the graphic itself, never with the footage, so put the highlighter in the same container as the image.

**Containers**, each with `children`:
- `stack`: top to bottom. `gap` (u), `align` (`start`, `center`, `end`: across), `justify` (`start`, `center`, `end`, `between`: along, with a fixed `h`), `padding` (u, `[v, h]` or `[t, r, b, l]`).
- `row`: left to right, the same options; `align: "end"` lines up the baselines of one-line texts.
- `group`: on top of each other, each child placed by its `place` (`topLeft` … `bottomRight`).
- `plate`: a stack on a rounded background (`fill` the theme's `plate`, `radius` the theme's); its padding and gap come from its first text unless set. Text on a plate gets no shadow.
- Any container takes `fill`, `stroke`, `strokeWidth`, `radius`, `w`, `h` and `clip: true`, which hides what moves outside it, so text can rise from behind an edge.
- `"w": "fill"` or `"h": "fill"` stretches a child to its container.
- `"grow": true` makes a container's size, and so its fill, follow the children that have come in. Room for a child opens from just before its `enter` to the middle of that entrance, so it lands inside, and closes after it leaves on its own `exit`; a container's room opens with the first of its items and closes after the last; the children after it move to make room, and the container keeps the edge its container or the artboard's anchor lines it up to. A container inside it counts at the size it has at that moment only when it grows too, so put `grow` on each container whose items come in one by one. A growing container with a fill hides what moves outside it unless `clip: false`; a box, ellipse or path that fills it stretches with it, and a text or container that fills it keeps it at full size on that side while it shows. A side set with `w` or `h` stays as set.

### Motion

Every node animates `x`, `y` (offsets in u from its place in the layout), `scale`, `scaleX`, `scaleY`, `rotation` (degrees) and `opacity` around its `pivot` (`center`, `left`, `bottomLeft` … or [fx, fy] of its box). Sizes come from the layout and do not animate: grow a bar with `scaleX` and a pivot.

Depth, on any node and what it holds:

| property | what |
|---|---|
| `tiltX` | degrees about its horizontal axis through its pivot: positive tips its top edge away, as a card hinged at its bottom |
| `tiltY` | degrees about its vertical axis through its pivot: positive tips its right edge away |
| `blur` | u of blur over it and everything inside it, 0 to 200 |

A tilt is drawn in perspective, the viewer 1400 u away, so the far edge gets smaller.

A property is a constant or keyframes: `"y": [{"at": 0, "value": 40}, {"at": 0.6, "value": 0, "ease": "outQuint"}]`; the `ease` on a keyframe shapes the move into it. Eases: `out`, `in`, `inOut` (default), `outQuint`, `outExpo`, `outBack` (10% overshoot), `spring` (about 7%), `linear`, `hold`.

**Presets** are tuned by a designer; prefer them to keyframes. `"enter": "rise"` or `"enter": {"preset": "rise", "at": "price", "dur": 0.6, "distance": 24, "from": "left", "ease": "outQuint"}`:

| enter | what | default |
|---|---|---|
| `fade` | opacity 0 to 1 | 400 ms |
| `rise` / `drop` | moves up / down by `distance` (24 u) into place while fading in | 600 ms outQuint |
| `slide` | from `from` (left, right, top, bottom) by 40 u while fading in | 600 ms outQuint |
| `pop` | scales up from 0.6 with a spring while fading in | 550 ms |
| `grow` | scales from 0 along one axis from `from` (bottom by default) | 700 ms outQuint |
| `wipe` | revealed from `from` (left by default) by a moving edge | 600 ms outQuint |
| `draw` | a path's stroke draws itself; other nodes wipe | 700 ms inOut |
| `words` | text: words rise and fade in one after another (`stagger` 0.09 s) | 500 ms a word |
| `count` | number: counts from `fromValue` (0) to its value | 1.4 s outExpo |
| `flip` | tipped away by `fromValue` (75°) from its `from` edge (bottom by default), it swings up into the picture while fading in | 700 ms outQuint |
| `focus` | sharpens from a blur of `fromValue` (16 u) while it fades in and settles from 104 % | 600 ms outQuint |

`exit` presets end at the scene's end unless given `at`: `fade` (300 ms), `sink`, `lift`, `slide`, `pop`, `shrink`, `wipe`, `flip` (400 ms, tips away toward its `from` edge), `focus` (blurs out), `none`. The root fades out unless it has an exit, and fades in when nothing enters.

**Stagger**: an `enter` or `exit` with `"stagger": 0.1` on a container plays on each child in turn; a plate behind them fades on its own. A child's own `enter` wins.

### What looks designed

- One idea per graphic, supporting what is said then. Short words and a real hierarchy: one big thing, one small thing, at most three roles.
- One accent colour, for the one thing that matters: the number, the key word, the tick.
- Choose the look from the creator's style and the footage, not from habit: a plate, text with an outline or shadow straight on calm footage, a block of colour, type set large over an empty part of the frame. A plate is for text over busy or bright footage; ten graphics on the same dark plate read as a template. Over sky, a wall, a desk or an empty corner, start without a plate (the third example); then read each text's `contrast` against its size (4.5, or 3 for title sizes and up) and add a darker colour, a shadow or a plate where it falls short.
- Plan for longer inputs: give `maxLines: 1` only to a name that must stay on one line. List items, stops, buttons and quotes keep two or more lines, so a longer value wraps instead of shrinking into an ellipsis. Text straight on the footage beside a face gets an artboard `w` that ends before the face, so a longer value wraps instead of running over it.
- Plan for the other orientation: a graphic beside a face on 16:9 lands on the face on 9:16, and a wide row is too wide for it. Give such a graphic a `portrait` artboard, and root when it needs another layout, for vertical videos, with the same ids for its inputs in both, so the user's values reach both layouts.
- Align everything to one edge or the centre; keep inner spacing on the 8 u grid; let a plate's padding come from its text.
- Never over a face, eyes or mouth, or what a screen recording shows. A lower third goes bottom left, or bottom right when the person is on the left.
- Enter on or just before the word (`"price-0.1"`), leave when the idea is over. Entrances 300 to 600 ms with ease-out or a gentle spring, exits 200 to 400 ms with ease-in, 80 to 120 ms between items, never linear for a move. Hold long enough to read: 0.4 s plus a second for every 17 characters, at least a second.
- Two or three kinds of motion per graphic: a plate wipes in, its text rises after it, a tick draws on its word. A plate enters with its content, never empty before it.
- Depth sparingly. A card may `flip` or `focus` in; at rest it is flat or tilted 8° at most, so its text reads. Blur only in motion, never on a text that is there to be read. Over calm footage, a light card with `"shadow": true` lifts off the picture better than a dark plate laid on it.
- Lists and charts come in item by item on the words that name them.
- A screenshot as evidence is a card, not a sticker: rounded corners, a slow push in on the part that matters, and a highlighter drawn over the one sentence on the word that says it. Zoom a container that holds the image and its highlighter, inside a clipped window, so the mark stays on its words and the card keeps its edges.

### Findings and motion numbers

`apply_edits` answers every graphic it adds or changes in `graphics: [{clip_id, findings}]`. A finding has `kind`, `node` (its id, else its path such as `root.children[1]`), `at` (scene seconds) and `message`. Nuzky checks the scene at its keyframes and every 250 ms, at most 64 moments:

| kind | what is wrong |
|---|---|
| `outside_safe_area` | text past the safe area, even for a moment, as when a `pop` overshoots at the edge |
| `text_small` | text drawn under its role's minimum, through `size` or `scale` |
| `text_cut` | text that does not fit its lines and ends in an ellipsis |
| `fast_move` | under 150 ms: a move of 8 u or more (5° turning, 10 % scaling), a fade, wipe or draw over half its range, or a word coming in |
| `speed_jump` | a move that starts or stops faster than 120 u/s (60° a second turning, 50 % a second scaling) while it shows: a linear move, or an `in` ease that stops in view |
| `reading_time` | text shown whole for less than 0.4 s plus a second for every 17 characters, at least a second |
| `empty_plate` | a plate, or any container with a fill, shown whole for more than 0.1 s before anything inside it shows, or a 3D scene that shows only its backdrop for so long |
| `largely_empty` | a plate, or any container with a fill, shown whole for more than a second while what has come in fills less than two thirds of the room its content takes; `"grow": true` sizes it to what has come in. A strip moving through a clipped window fills the window while it shows |
| `overlap` | two texts over each other |
| `covers_captions` | a text or plate over the captions |
| `past_edge` | a text or number past the edge of its row, stack, plate or group, or of a container with a fill, stroke or `clip` around it; not what moves through a clipped window, as a ticker's strip does |
| `text_blurred` | a text blurred by 1 u or more while it stands still and shows |

A tilted node counts where its perspective draws it, and a shadow counts where it darkens the captions.

`inspect_frames` with `clip_id` adds:
- `contrast` of each text against what is behind it, at `time_us` in the middle of the longest time it shows whole, as a WCAG ratio: `contrast`, the median over the pixels behind it, and `lowest`, the ratio the tenth of them that contrast least stay under. Aim for 4.5 or more, 3 for title sizes and up; its shadow is not counted, so a shadowed text over busy footage may read better than its number.
- `motion` of each node that moves: `enter` and `settle`, the scene seconds its first move starts and comes to rest; `overshoot`, how far past rest it goes in percent of the move (`outBack` about 10, `spring` about 7); `peak_speed` in u/s, `peak_scale` in percent a second, `peak_turn` in degrees a second and `peak_tilt`, the fastest of `tiltX` and `tiltY`, in degrees a second; and at each frame of the sheet `trim` [start, end] of a path, `reveal`, the share of its words or its wipe shown, and `value` of a number.

### Examples

A lower third: the plate wipes in, an accent bar grows, the name and role rise from behind the clipped edge one after the other, the plate wipes out.

```json
{"name": "Lower third", "inputs": {"name": "name", "role": "role"}, "artboard": {"anchor": "bottomLeft"},
 "root": {"type": "plate", "enter": {"preset": "wipe", "dur": 0.6}, "exit": {"preset": "wipe", "from": "right"}, "children": [
   {"type": "row", "gap": 20, "children": [
     {"type": "box", "w": 6, "h": "fill", "fill": "accent", "radius": 3, "enter": {"preset": "grow", "from": "top", "at": 0.2, "dur": 0.5}},
     {"type": "stack", "gap": 12, "clip": true, "enter": {"preset": "rise", "at": 0.25, "stagger": 0.08}, "children": [
       {"type": "text", "id": "name", "role": "title", "text": "Jana Nováková", "maxLines": 1},
       {"type": "text", "id": "role", "role": "label", "text": "Founder", "color": "muted"}]}]}]}}
```

A number that counts on the word that says it, with what it counts under it:

```json
{"name": "Customers", "inputs": {"count": "count", "label": "label"}, "artboard": {"anchor": "center"},
 "root": {"type": "plate", "enter": {"preset": "rise", "at": "twelve-0.3"}, "children": [
   {"type": "number", "id": "count", "value": 12400, "color": "accent", "enter": {"preset": "count", "at": "twelve"}},
   {"type": "text", "id": "label", "role": "label", "text": "customers in a year", "color": "muted"}]}}
```

with `"cues": [{"name": "twelve", "timeUs": <start_us of "twelve">}]` in addGraphic.

Type set large over calm footage, such as sky or a wall, with no plate: the theme's shadow keeps it readable, and the number counts while its label rises under it.

```json
{"name": "Distance", "inputs": {"distance": "distance", "label": "label"}, "artboard": {"anchor": "topLeft"},
 "root": {"type": "stack", "gap": 12, "enter": {"preset": "rise", "at": "six-0.2", "stagger": 0.12}, "children": [
   {"type": "number", "id": "distance", "value": 6.4, "decimals": 1, "suffix": " km", "enter": {"preset": "count", "at": "six"}},
   {"type": "text", "id": "label", "role": "label", "text": "along the coast"}]}}
```

with `"cues": [{"name": "six", "timeUs": <start_us of "six">}]` in addGraphic.

A ticker that runs past: the strip has a `w` as long as its names and moves at an even speed through a clipped window. It starts past the window's right edge and ends past its left edge, so its start and stop are never seen. When the names get longer, make `w` longer and its last `x` at least as far left as `-w`, and give the clip the time to read them: a `text_cut` finding says the strip is too short.

```json
{"name": "Works with", "inputs": {"tool1": "t1", "tool2": "t2", "tool3": "t3"}, "artboard": {"anchor": "bottom", "w": 672},
 "root": {"type": "plate", "w": "fill", "gap": 16, "children": [
   {"type": "text", "role": "label", "text": "Works with", "color": "accent"},
   {"type": "group", "w": "fill", "h": 48, "clip": true, "children": [
     {"type": "row", "w": 640, "gap": 48, "place": "left", "x": [{"at": 0, "value": 680}, {"at": "end", "value": -650, "ease": "linear"}], "children": [
       {"type": "text", "id": "t1", "role": "body", "text": "Figma", "maxLines": 1},
       {"type": "text", "id": "t2", "role": "body", "text": "Notion", "maxLines": 1},
       {"type": "text", "id": "t3", "role": "body", "text": "Linear", "maxLines": 1}]}]}]}}
```

A screenshot of a headline as a card: it rises in, pushes in slowly on the headline inside its rounded window, and a highlighter draws itself over the sentence on the word that says it. `inspect_image` showed the sentence at 6 to 70% of the width and 21% of the height; with the bottom 30% cut off, that is 30% of the part shown.

```json
{"name": "Headline", "artboard": {"anchor": "right", "w": 760},
 "root": {"type": "group", "clip": true, "fill": "#FFFFFF", "radius": 24, "enter": {"preset": "rise", "dur": 0.6}, "children": [
   {"type": "group", "pivot": [0.38, 0.3], "scale": [{"at": 0.4, "value": 1}, {"at": "end", "value": 1.3, "ease": "inOut"}], "children": [
     {"type": "image", "id": "shot", "assetId": "headline", "w": 760, "crop": [0, 0, 0, 0.3]},
     {"type": "path", "on": "shot", "d": "M6 30 L70 30", "stroke": "#FFE14D", "strokeWidth": 34, "cap": "butt", "blend": "multiply",
       "enter": {"preset": "draw", "at": "said", "dur": 0.5}}]}]}}
```

with `"cues": [{"name": "said", "timeUs": <start_us of the word>}]` in addGraphic, and the screenshot's asset id for `assetId`.

A card that swings up into the picture on its word, lifted off the footage by its shadow, with its label sharpening in after it:

```json
{"name": "Tip", "inputs": {"tip": "tip", "kicker": "kicker"}, "artboard": {"anchor": "bottomLeft", "w": 800},
 "root": {"type": "stack", "fill": "#F4F1EA", "radius": 20, "padding": [32, 40], "gap": 12, "shadow": true,
   "enter": {"preset": "flip", "at": "tip-0.2"}, "exit": "fade", "children": [
     {"type": "text", "id": "kicker", "role": "label", "text": "Pro tip", "color": "#B4232A", "enter": {"preset": "focus", "at": "tip+0.3"}},
     {"type": "text", "id": "tip", "role": "title", "text": "Shoot towards the window", "color": "ink"}]}}
```

with `"cues": [{"name": "tip", "timeUs": <start_us of "tip">}]` in addGraphic.
