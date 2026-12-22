## Motion graphics

Graphics that belong to this video and no other. You write each as a **scene**, plain JSON that Nuzky lays out, animates and draws over the footage, the same in the preview and the export. First decide what this video needs:

- **It explains or tells something to the camera**, an idea, a number, a story: one 3D scene that shows it carries the video. One place, the speaker in it, and a thing that stands for the claim, which arrives, grows, turns or breaks on its words and is there again, changed, when the thought comes back; not a card for each sentence. A number is things to count or compare, to scale, with its figure on them.
- **The footage itself shows the main thing**, hands at work, a product, a place, a screen: keep what they do in view, nothing over it, and add the picture it cannot give: what the hand hides, the inside, the path, the amount, built in 3D from the footage's own materials and light and doing on its word what the hand does. On 9:16 wide footage takes the lower 58 % and that picture the room above (the steps under Examples); elsewhere it stands in a calm corner. One set for all steps, with one cue and one change to the thing in it for each: the state the step ends in, never the hand's every move, nor a card with a number. When the user asked for neither graphics nor steps, show it only at the two or three moments the footage does not explain.
- **The user, their style or a brand wants it calm or plain**, or it is only a name, a source or an end card: a flat graphic, below. A calm talk on a few ideas, or a wish for colour fields: read colour-fields.

A 3D scene is an `addGraphic` with `three` in place of `root`; read graphics-3d before you write one.

### Workflow

1. Read get_transcript. A graphic belongs to a moment: the words it supports, their `start_us`.
2. `inspect_frames` where it goes, on the video's canvas: where faces, hands and what a screen recording shows are, and how bright the background is.
   For a screenshot as evidence, find with `inspect_image` where in it the sentence they read out sits.
3. Inside a run, `apply_edits` `{"type":"addGraphic","startUs":…,"durationUs":…,"scene":{…},"cues":[{"name":"price","timeUs":<start_us of the word>}]}`. The result names the new clip in `select` and lists its `findings` in `graphics` (below). A scene Nuzky cannot draw is refused with `GRAPHIC_BROKEN` and the node's path; fix it and send it again.
4. `inspect_frames` with `clip_id` of the graphic, and `safe_area: true` on a vertical video: a contact sheet over its footage, or at your `times_us`, with findings, contrast and motion (below). Judge spacing, alignment, what it covers and whether its text reads. Stills hide easing, so read the motion numbers too. On a vertical video, also run `analyze(kind: "covered_faces")`, as the reframe topic says.
5. Fix every finding, sending only what changes: `{"type":"updateGraphic","clipId":…,"set":{"theme.accent":"#C8553D"}}`, then inspect it again. `get_state` lists in `graphic_issues` a graphic that draws nothing, a text cut short because it does not fit and a cue whose word was cut.

The user may later change its inputs, trim it, cut words under it or switch the video between 16:9 and 9:16; cues follow their words. Make it survive a name twice as long and a number with three more digits.

### Units, canvas, safe area

- Sizes are in **u**: 1/1080 of the canvas's shorter side on 16:9 and square videos. On vertical videos a graphic is drawn 1.25 times larger, so it reads on a phone: a u there is 1.25/1080 of the width.
- The graphic stays in the **safe area**. On 16:9 that is 5% in from every edge (x 96 to 1824 u, y 54 to 1026 u). On 9:16 it leaves room for the Reels and TikTok interface: x 48 to 720 u, y 200 to 1136 u, 672 u wide.
- Keep gaps and paddings on an 8 u grid (8, 16, 24, 32, 48). Text sizes come from roles.

### Scene

```json
{
  "name": "Lower third",
  "inputs": { "name": "nameNode" },
  "theme": { "text": "#F3EDE2", "accent": "#C8553D", "plate": "#22302CE6" },
  "artboard": { "anchor": "bottomLeft", "w": 800, "offset": [0, -16] },
  "root": { "type": "plate", "children": [ … ] }
}
```

- `name` shows on the timeline. `inputs` maps an input name to the id of a text or number node; the user changes them later without you in the inspector, which labels each field with its input's name, so name inputs as a person reads them (`name`, `role`, `count`, not `t1`), and `values` in addGraphic or updateGraphic sets them (`{"name": "Jana Nováková"}`). Make the name, the title, the numbers and the list items inputs.
- Times are seconds from the graphic's start. Anywhere a time goes you can write a number, a cue's name, `"price+0.3"`, `"price-0.2"`, `"end-0.5"` or `"start+1"`. A **cue** is a word of the speech: give `timeUs`, the word's `start_us` from get_transcript, and Nuzky ties the cue to that moment of the recording, so it stays on the word after later cuts.
- `theme` (all optional): `font` (bundled only: Inter, Montserrat, Oswald, Bebas Neue, Anton, Lexend, Poppins, Roboto; default Inter), colours `text`, `muted`, `accent`, `plate`, `ink` (#0C0C0E, text on accent or light plates), `radius` (14 u, a plate's corners), `shadow` (true: a soft shadow under text that is not on a plate), `separator` ("," between thousands). Always set `text`, `muted`, `accent` and `plate`: the creator's, when their style or the captions they made have some, else read them off the frames, 3 to 5 for the whole video: a wall, clothes, a tool, and one that stands out from them. What you leave out is white, yellow and black.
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

**Image** `{"type": "image", "id": "shot", "assetId": "<id of a picture of the project>", "w": 760}`: a picture the project has. Give `w` or `h` in u, or `"w": "fill"`, and the other side follows the picture; with both, it fills the box and cuts off what does not fit, from the middle. To let lines of text in it be read, never zoom until their ends are cut off: give `parts`, a list of pieces `[left, top, right, bottom]` as shares of the whole picture, each a run of whole words on one line and tight around it. They run on like words in a paragraph, `h` u tall (56), in rows as wide as `w`; `mark` `{"at": cue, "dur": 0.5, "color": "#FFE45C", "parts": [0, 1]}` runs a marker over them, or over those it names. `crop` `[left, top, right, bottom]` cuts those shares off the picture first, as a clip's crop does, to show one part of a tall screenshot. `radius`, `stroke` and `strokeWidth` as a box. A video is refused: put it over the footage with `addPictureInPicture` or `addOverlay`. An image is an `on` target: a path drawn on it has 0 to 100 of the part of the picture it shows. Those are the shares `inspect_image` shows, times 100, unless a crop, or `w` and `h` together, moves them.

**Path** `{"type": "path", "d": "M0 50 L100 50", "stroke": "accent", "strokeWidth": 6}` (SVG path data; optional `fill`, `cap` `round` or `butt`, `dash`):
- with `w` and `h`, `d` is in 0 to 100 on both axes of that box,
- with `"on": "id"` or `"on": "id#2"`, `d` is in 0 to 100 of that node's box, or of span 2 of that text (spans count from 0): y 0 is the cap height and y 100 the baseline, so an underline is at y 115 to 130. `pad` (u) grows the box. It takes no space in the layout; put it in the same container as its target or above it,
- otherwise `d` is in u.
`trim` (0 to 1, animatable) draws part of the stroke; `trimStart` cuts its start.

`"blend": "multiply"` on a box, ellipse or path mixes it with what the graphic, never the footage, drew under it, so a highlighter in the container of a screenshot leaves its text readable; `"screen"` lightens.

**Containers**, each with `children`:
- `stack`: top to bottom. `gap` (u), `align` (`start`, `center`, `end`: across), `justify` (`start`, `center`, `end`, `between`: along, with a fixed `h`), `padding` (u, `[v, h]` or `[t, r, b, l]`).
- `row`: left to right, the same options; `align: "end"` lines up the baselines of one-line texts.
- `group`: on top of each other, each child placed by its `place` (`topLeft` … `bottomRight`).
- `plate`: a stack on a rounded background (`fill` the theme's `plate`, `radius` the theme's); its padding and gap come from its first text unless set. Text on a plate gets no shadow.
- Any container takes `fill`, `stroke`, `strokeWidth`, `radius`, `w`, `h` and `clip: true`, which hides what moves outside it, so text can rise from behind an edge.
- `"w": "fill"` or `"h": "fill"` stretches a child to its container.
- `"grow": true` makes a container's size, and so its fill, follow the children that have come in. Room opens as a child enters and closes after its own `exit`; the others move and the anchored edge stays. Put `grow` on each container whose items come in one by one. With a fill it hides what moves outside it unless `clip: false`; a box, ellipse or path that fills it stretches with it, a text or container that fills it keeps it at full size on that side while it shows. A side set with `w` or `h` stays as set.

### Motion

Every node animates `x`, `y` (offsets in u from its place in the layout), `scale`, `scaleX`, `scaleY`, `rotation` (degrees) and `opacity` around its `pivot` (`center`, `left`, `bottomLeft` … or [fx, fy] of its box). Sizes come from the layout and do not animate: grow a bar with `scaleX` and a pivot.

Depth, on any node and what it holds: `tiltX` (degrees; positive tips its top edge away) and `tiltY` (positive its right edge), drawn in perspective around its pivot, and `blur` (u, 0 to 200).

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
- Calm is still designed: a drawing made for this moment, depth from a shadow or a tilt, a colour or a material of the footage, motion that follows what happens there. A measure or a name is a thin line drawn on its word from the thing to its label.
- Draw things, with `path` or in a 3D scene; an emoji is a sign from a chat, not a drawing.
- Choose the look from the creator's style and the footage, not from habit. Over sky, a wall, a desk or an empty corner, start without a plate; then read each text's `contrast` against its size (4.5, or 3 for title sizes and up) and add a darker colour, a shadow or a plate where it falls short. Ten graphics on the same dark plate read as a template.
- Plan for longer inputs: give `maxLines: 1` only to a name that must stay on one line. Others keep two or more lines, so a longer value wraps. Text beside a face gets an artboard `w` that ends before the face.
- Plan for the other orientation: a graphic beside a face on 16:9 lands on it on 9:16. Give it a `portrait` artboard, and root when it needs another layout, with the same ids for its inputs.
- Centre a graphic on centred captions. On 9:16 the safe area's middle is 48 u left of the frame's, so with captions at `x` 0 `top`, `center` and `bottom` need `"offset": [48, …]` and at most 576 u of width. Inside it, align everything to one edge or the centre; let a plate's padding come from its text.
- Never over a head, or what the viewer is meant to see. A lower third goes bottom left, or bottom right when the person is on the left.
- Enter on or just before the word (`"price-0.1"`), leave when the idea is over. A figure never shows its value before it is said: it comes in and counts from its word. Entrances 300 to 600 ms with ease-out or a gentle spring, exits 200 to 400 ms with ease-in, 80 to 120 ms between items, never linear for a move. Hold it for its `reading_time` (below).
- A plate enters with its content, never empty before it.
- Depth sparingly. A card may `flip` or `focus` in; at rest it is flat or tilted 8° at most, so its text reads. Blur only in motion, never on a text that is there to be read.
- A screenshot as evidence is a card, not a sticker: rounded corners, a slow push in on the part that matters, and a highlighter drawn over the one sentence on the word that says it.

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
| `largely_empty` | a plate, or any container with a fill, shown whole for more than a second while what has come in fills less than two thirds of the room its content takes; `"grow": true` sizes it to what has come in. |
| `overlap` | two texts over each other |
| `covers_captions` | a text or plate over the captions |
| `past_edge` | a text or number past the edge of its row, stack, plate or group, or of a container with a fill, stroke or `clip` around it; not what moves through a clipped window |
| `text_blurred` | a text blurred by 1 u or more while it stands still and shows |

`inspect_frames` with `clip_id` adds:
- `contrast` of each text against what is behind it, at `time_us` in the middle of the longest time it shows whole, as a WCAG ratio: `contrast`, the median over what is behind it, and `lowest`, for its worst tenth. Aim for 4.5, 3 for title sizes and up; a shadow is not counted.
- `motion` of each node that moves: `enter` and `settle` in scene seconds, `overshoot` in percent of the move (`outBack` about 10, `spring` about 7), `peak_speed` in u/s, `peak_scale` in percent a second, `peak_turn` and `peak_tilt` in degrees a second; and at each frame `trim` [start, end] of a path, `reveal` of words or a wipe and `value` of a number.

### Examples

A lower third, its name and role rising from behind a clipped edge:

```json
{"name": "Lower third", "inputs": {"name": "name", "role": "role"}, "theme": {"text": "#F3EDE2", "muted": "#F3EDE2B8", "accent": "#C8553D", "plate": "#22302CE6"}, "artboard": {"anchor": "bottomLeft"},
 "root": {"type": "plate", "enter": {"preset": "wipe", "dur": 0.6}, "exit": {"preset": "wipe", "from": "right"}, "children": [
   {"type": "row", "gap": 20, "children": [
     {"type": "box", "w": 6, "h": "fill", "fill": "accent", "radius": 3, "enter": {"preset": "grow", "from": "top", "at": 0.2, "dur": 0.5}},
     {"type": "stack", "gap": 12, "clip": true, "enter": {"preset": "rise", "at": 0.25, "stagger": 0.08}, "children": [
       {"type": "text", "id": "name", "role": "title", "text": "Jana Nováková", "maxLines": 1},
       {"type": "text", "id": "role", "role": "label", "text": "Founder", "color": "muted"}]}]}]}}
```

A number that counts on the word that says it, with what it counts under it:

```json
{"name": "Customers", "inputs": {"count": "count", "label": "label"}, "theme": {"text": "#1D2A3A", "muted": "#1D2A3AB8", "accent": "#1F6F78", "plate": "#E9EEF0F2"}, "artboard": {"anchor": "center"},
 "root": {"type": "plate", "enter": {"preset": "rise", "at": "twelve-0.3"}, "children": [
   {"type": "number", "id": "count", "value": 12400, "color": "accent", "enter": {"preset": "count", "at": "twelve"}},
   {"type": "text", "id": "label", "role": "label", "text": "customers in a year", "color": "muted"}]}}
```

with `"cues": [{"name": "twelve", "timeUs": <start_us of "twelve">}]` in addGraphic.

Three steps above hands at work on a vertical video, in one scene: a cut through what the hands do, one cue and one change a step. The footage under it, its keyframes cleared, has `transform` `y` 0.21 and a `scale` that fills the lower 58 % and cuts only edges nobody needs. Words keep to the safe area here too, though no finding checks it in 3D.

```json
{"name":"Steps","inputs":{"step 1":"s1","step 2":"s2","step 3":"s3"},"three":{"view":[0,0,1,0.42],"background":"#1F4A4D","wall":{"at":-3.5,"color":"#1F4A4D"},"floor":{"at":-2.4,"color":"#5B3A2A","roughness":0.5},
 "camera":{"position":["0.5*sin(t*0.5)",2.2,"18.7-1.2*inOut(0,end)"],"target":[0,0.6,0]},
 "lights":[{"type":"directional","position":[-5,7,7],"color":"#FFEBD6","soft":1.5},{"type":"directional","position":[6,1,-3],"color":"#9DB8FF","intensity":0.9}],
 "objects":[
  {"type":"group","scale":1.35,"position":[-2.6,0,0],"rotation":[0,"-28+4*sin(t*0.8)",0],"children":[
   {"type":"box","count":2,"size":[3.4,0.8,1.6],"radius":0.06,"position":[0,"-0.5-i*0.84+(i<1?0.5*(1-inOut(press,0.5)):0)",-0.1],"color":"#B98252","vary":0.3,"roughness":0.8,"grain":0.5,"grainSize":0.12},
   {"type":"cylinder","if":"t>drill","radius":0.12,"height":3,"position":[0,"7-6.2*inOut(drill,0.8)+6.2*inOut(drive-1.2,0.6)",0.72],"color":"#8FA0B5","metalness":1,"roughness":0.25},
   {"type":"group","if":"t>drive-0.6","position":[0,"7-5.1*inOut(drive-0.6,0.6)-1.75*inOut(drive,1.5)",0.72],"rotation":[0,"-1440*inOut(drive,1.5)",0],"children":[
    {"type":"cylinder","radius":0.42,"height":0.2,"bevel":0.05,"color":"#D9C08A","metalness":1,"roughness":0.25},
    {"type":"cone","radius":0.2,"height":1.7,"position":[0,-0.9,0],"rotation":[180,0,0],"color":"#D9C08A","metalness":1,"roughness":0.3},
    {"type":"torus","count":8,"radius":"0.21-i*0.018","tube":0.035,"position":[0,"-0.25-i*0.17",0],"rotation":[82,0,0],"color":"#F0DCB0","metalness":1,"roughness":0.2}]}]},
  {"type":"box","size":[6,0.25,1.4],"radius":0.05,"position":[3.4,2.2,-2.6],"color":"#8A5A38","grain":0.4},
  {"type":"cylinder","count":3,"radius":0.55,"height":"1.1-i*0.2","stand":true,"position":["1.7+i*1.4",2.33,-2.6],"colors":["#D8572A","#E9DCC3","#3E7C8C"],"roughness":0.35},
  {"type":"torus","radius":0.75,"tube":0.16,"position":[4.4,1.1,-2.6],"color":"#C9A24E","roughness":0.6},
  {"type":"cone","count":7,"radius":0.13,"height":0.9,"position":["0.6+i*0.55+rnd(1)*0.2",-2.27,"0.6+rnd(2)*1.6"],"rotation":[0,"rnd(3)*360",90],"color":"#D9C08A","metalness":1,"roughness":0.3},
  {"type":"text","id":"s1","text":"1 Press them","font":"Montserrat","weight":800,"width":3.2,"depth":0.2,"position":[2.2,-0.4,0.4],"scale":"out(press,0.3)*(1-in(drill-0.3,0.2))","color":"#F6EFE3","sideColor":"#6E5530"},
  {"type":"text","id":"s2","text":"2 Drill first","font":"Montserrat","weight":800,"width":3.2,"depth":0.2,"position":[2.2,-0.4,0.4],"scale":"out(drill,0.3)*(1-in(drive-0.3,0.2))","color":"#F6EFE3","sideColor":"#6E5530"},
  {"type":"text","id":"s3","text":"3 Drive it","font":"Montserrat","weight":800,"width":3.2,"depth":0.2,"position":[2.2,-0.4,0.4],"scale":"out(drive,0.3)","color":"#F6EFE3","sideColor":"#6E5530"}]}}
```

with `cues` `press`, `drill` and `drive`, each where its step begins. Build your own, never the screw.

A screenshot of a headline as a card that pushes in slowly while a highlighter runs over the sentence on its word. `inspect_image` showed the sentence at 6 to 70% of the width and 21% of the height; with the bottom 30% cut off, that is 30% of the part shown.

```json
{"name": "Headline", "artboard": {"anchor": "right", "w": 760},
 "root": {"type": "group", "clip": true, "fill": "#FFFFFF", "radius": 24, "enter": {"preset": "rise", "dur": 0.6}, "children": [
   {"type": "group", "pivot": [0.38, 0.3], "scale": [{"at": 0.4, "value": 1}, {"at": "end", "value": 1.3, "ease": "inOut"}], "children": [
     {"type": "image", "id": "shot", "assetId": "headline", "w": 760, "crop": [0, 0, 0, 0.3]},
     {"type": "path", "on": "shot", "d": "M6 30 L70 30", "stroke": "#FFE14D", "strokeWidth": 34, "cap": "butt", "blend": "multiply",
       "enter": {"preset": "draw", "at": "said", "dur": 0.5}}]}]}}
```

with `"cues": [{"name": "said", "timeUs": <start_us of the word>}]` in addGraphic, and the screenshot's asset id for `assetId`.
