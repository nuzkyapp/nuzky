Scenes graphics were written as before the kinds of `kit`: they still have to lay out, check and draw as they did.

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
