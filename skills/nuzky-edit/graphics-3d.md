## 3D scenes

A real scene with depth, light, shadow and materials, drawn over or behind the footage: the speaker standing in a set built for what they say, letters you could touch, an object the camera travels round. You build it from parts, as in three.js. It is what a video that explains or tells something to the camera gets, unless the user or their style says otherwise. A how-to done on camera gets one only when they ask for graphics or to show how it works. When someone calmly explains a few ideas or calmly presents or reviews a product, read the colour-fields topic instead; for anything else calm or corporate, and for footage that shows the main thing itself, the motion-graphics topic first. One scene that returns changed, or two of 4 to 15 s, beat many small graphics.

### Decide, write, look

1. The idea in one picture: what does the sentence claim, and what object, place or change shows it? "The bridge was never safe" is a bridge of matchsticks that sags under a toy lorry, not a warning sign. Give the scene a before and an after, and flip it on one word: the rope snaps, the tide goes out, a door shuts.
2. The world: one material family (enamel, clay, brushed metal, paper, glass), one light setup and 3 to 5 colours taken from the footage (clothes, room, an object) with one that stands out. Yellow with white is nobody's choice. The place comes from the topic, another for each video: a pier, a kitchen table, a pitch at night; never a tiled or brick wall by habit.
3. Three scales of detail: the big shape, the parts it is made of, and small things on them (screws, slots, seams, a cable, wear). Repeated parts differ in size, tilt, depth and shade. Put the work there, not in motion: a cue for each change the viewer sees, no more. What moves together is one `group` with one expression, never the same long one twice.
4. Do not work places out beforehand: put things roughly, then look. One `apply_edits` with `{"type":"addGraphic","startUs":…,"durationUs":…,"scene":{"name":"…","three":{…}},"cues":[{"name":"turn","timeUs":<start_us of the word>}]}` for all your scenes, and one `inspect_frames` of the moments that matter, up to 8 a sheet. `findings` name words past the edge, too small or under the captions and a speaker who ends in the air, `on_head` of `inspect_frames` words on the speaker's head. A refused batch says what is wrong where: answer it with `fix`, never with the edits again.
5. Fix all you saw in one step, only the parts that change, never the scene again: `{"type":"updateGraphic","clipId":…,"set":{"three.lights[1].haze":0.2,"#rope.position":[0,6,1],"three.objects[4]":null,"three.objects[+]":{…}}}`. Give an `id` to what you may tune. Look once more.

### The space

y is up, z comes towards the viewer, angles are degrees. With the default camera the shorter side of the frame spans 10 units at z 0: a vertical video shows x -5 to 5 and y -8.9 to 8.9, a wide one x -8.9 to 8.9 and y -5 to 5. Keep words off the captions, the app's buttons and the face.

`three` holds: `objects`, `lights`, `camera`, `env`, `floor`, `wall`, `background`, `dim` (0 to 1, darkens the footage), `glow` (0.35), `vignette` (0.35, darker corners of a scene with a `background`), `opacity`, `view` [left, top, width, height] as shares of the frame for a scene in a part of it, `front: "person"` (the speaker overlaps that part's edge). Under it goes `root`, the flat layer of the motion-graphics topic, when you need small labels; `theme` and `inputs` work for both (name text and number objects in `inputs` by their `id`).

**The speaker in the scene**: `{"type":"person"}` is whoever is in the main footage, cut out, at first exactly where they are. With an opaque `background` they stand in your set, its lamps light them (`light` 0 to 1, 0.7) and they throw a shadow on what is behind. Make room above with `scale` s and `position` y -8.9*(1-s) on a vertical video (-5*(1-s) on a wide one), which keeps the cut at the frame's bottom edge; s 0.7 to 0.85. What they hold and sit on comes with them: no desk or wall across their hands or lap. Put the set at z -0.5 and further back, and nothing between a face and the camera: no beam, body or letter. What the scene is about, signs included, stands beside or above them, never behind the head. When it needs the middle or the width, split the picture: the scene in the upper `view`, the footage below.

### Numbers that move

Any number of an object, lamp or camera is a constant, keyframes `[{"at":0,"value":1},{"at":"turn","value":3,"ease":"outBack"}]`, or an expression in quotes: `"4 + sin(t*2)*0.1"`; but `path`, `points`, `grain` and a text's `size`, `width`, `depth` and `bevel` take plain numbers only: move or scale the body. In expressions: `t` seconds, `end`, the cues by name, `i` of `n` (which copy or letter; parts of a copy share its `i`), `I` (the copy a counted part belongs to), `px py pz pw ph` (the copy's point and tile), `rnd(1)`, `rnd(2)` … (0 to 1, fixed for each copy), `noise(x)`, `mix clamp smoothstep sin cos abs floor mod min max`, `a ? b : c`. Eases go 0 to 1 from a moment on: `out(turn, 0.5)`, `spring(turn+i*0.04, 0.6)`, also `in inOut outQuint outExpo outBack linear hold`. `"3*spring(turn,0.3)*(1-inOut(back,0.2))"` jumps up at one word and falls at another. Bind what happens to cues, 0.05 to 0.1 s before the word; a sign, a figure or a thing a word names comes in on that word, not with the set. Stagger copies with `i` or `rnd`. Nothing freezes: the camera drifts slowly (`"0.6*sin(t*0.4)"`) and living parts keep a small motion. A change of mood is a beat of its own: 0.15 s to go, a breath of 0.3 to 0.6 s, then the new state arrives. The last change comes before the last word, and what it leaves stays a second after it.

### Objects

Every object: `type`, `position`, `rotation`, `scale` (one number or [x,y,z]), `lookAt` [x,y,z] (its front, +z, turns there), `children` (move with it), `count` (copies; use `i` and `rnd`), `if` (a copy shows where it is not 0), `stand: true` (its bottom, not its middle, is at `position`), `id`.

| type | fields |
|---|---|
| `box` | `size` [w,h,d], may use `pw ph i rnd`; `radius` corners, `bevel` edges |
| `text` | `text` or `value` (+ `countUp` 0 to 1, `decimals`, `prefix`, `suffix`), `font`, `weight`, `size` or `width` (fills it), `maxWidth`, `depth`, `sideColor` (darker than the face), `each: {position, rotation, scale}` moves every letter by its `i` |
| `sphere` `capsule` `cylinder` `cone` `torus` | `radius`, `height`, `radiusTop`, `tube` |
| `extrude` | `d` an SVG path, `size` its longer side, `depth`, `bevel`: any silhouette, logo or icon |
| `lathe` | `path` [[radius,y],…] from the top down: a bottle, vase, cup, bell |
| `tube` | `path` [[x,y,z],…], `radius`, `closed`: a cable, handle, arrow, graph line |
| `surface` | `surface` ["x","y","z"] of `u v` (0 to 1): a flag, wave, ribbon, terrain |
| `plane` `group` `person` | `size` |

`points` gives copies their places: `{"tiles":[w,h],"rows":12,"columns":4,"gap":0.1}` lays pieces of uneven width in rows, such as windows, paving or books on shelves (then `"position":["px","py","-1-rnd(1)*0.2"],"size":["pw","ph",0.8]`); `{"text":"42 %","size":4}` or `{"d":"…"}` with `count` scatters them inside a shape, so particles can fly together into it: `"mix(rnd(1)*14-7, px, inOut(word+rnd(3)*0.4, 0.8))"`.

Material: `color` (or `colors`, one per copy), `metalness`, `roughness` (0.1 polished, 0.45 the default enamel, 0.9 chalk), `clearcoat`, `glass` 0 to 1 (bends the footage behind it), `emissive` (0.5 a lit sign, 5 a bulb), `opacity`, `grain` and `grainSize` (relief), `map` (an image's asset id on its front, as on a poster), `vary` (how much shades differ between copies), `colorTo` with `colorMix` 0 to 1 (also on lights; `backgroundTo`, `backgroundMix`).

`shader` is your own material in WGSL, for what no setting gives, such as wood, water, rust, marble: `fn surface(s: Surface) -> Surface { var o = s; … return o; }`, with `position` in the object's units, `normal`, `view`, `uv`, `face` (0 front, 1 edge, 2 back), `color`, `roughness`, `metalness`, `emissive` (vec3), `opacity`, `time`, `index`, and `nuzky_noise3(p)`. No loops.

### Light and camera

Without `lights` one soft lamp shines from the upper left. A mood wants its own: `{"type":"directional|spot|point","position":[…],"target":[…],"color","intensity"}`; 1 lights white fully, a spot 2 to 4; `soft` is the lamp's size (small is a hard shadow), `angle` a spot's cone, `haze` 0.1 to 0.5 its visible beam. A beam needs its `emissive` source in the picture. In a dark set lower `env.intensity` (1) to 0.3 to 0.5 and add a coloured lamp from behind or the side, so shapes stand off the background. `env` also takes `top side bottom` colours, `footage` (0.45, how much materials mirror the video), `rim`. `floor` and `wall`: a number catches shadows on the footage there (`"wall": -1`), or `{"at":-3,"color":"…","roughness":0.4}` is a real one.

`camera`: `position` (default [0,0,18.7]), `target`, `fov` (30), `aperture` 0.1 to 0.4 blurs what is off `focus`. Push in 5 to 10 % through a scene.

### Before you call it done

Look at the frames as a stranger on a phone: is the idea clear without sound in a second? Is the frame filled, with one thing clearly the largest and brightest? Do words read against what is behind them, are captions free, and do no two signs overlap, not even by a corner, once all have come in? Does each body touch something or cast a shadow? If it could belong to any video, change the objects, not the colours. Between scenes, a small 3D object over the plain footage, its shadow on `wall`, beats a card. Words go beside or above the speaker, clear of the hair, never over the chin, neck or a hand that holds or shows something; where the speaker fills the frame, make them smaller as a `person` first. Prefer 5 to 12 well made objects with `count` and `children` to 40 plain ones; a scene is at most 64 KB and usually 2 to 4.

### Example

Weather that turns: a brass dial swings on a chain in front of the speaker's room, and on the word it goes cold and its number falls.

```json
{"name":"Cold front","inputs":{"degrees":"degrees"},"three":{
 "dim":"0.45*out(0,0.4)","wall":{"at":-2.2,"shadow":0.7},"camera":{"position":["1.4*sin(t*0.5)",0.4,"18.7-1.6*inOut(0,end)"]},
 "lights":[{"type":"directional","position":[-6,8,7],"color":"#FFE6CC","intensity":1.1,"soft":1.5},
  {"type":"directional","position":[7,2,-5],"color":"#5BC8FF","intensity":"0.4+1.6*out(cold,0.2)"}],
 "objects":[{"type":"group","position":[0,"5.2+7*(1-outBack(0.1,0.8))",0],"rotation":[0,"25*sin(t*1.4)","7*sin(t*2.1)*(1-0.6*out(1,2))"],"children":[
  {"type":"torus","count":9,"radius":0.16,"tube":0.05,"scale":[1,1.5,1],"position":[0,"0.35+i*0.4",0],"rotation":[0,"90*mod(i,2)",0],"color":"#8A7B66","metalness":1,"roughness":0.35},
  {"type":"cylinder","radius":2,"height":0.42,"position":[0,-2,0],"rotation":[90,0,0],"color":"#D98E4A","metalness":1,"roughness":0.28,"grain":0.12,"grainSize":0.02,"colorTo":"#3E6E8C","colorMix":"inOut(cold,0.3)"},
  {"type":"torus","radius":1.72,"tube":0.07,"position":[0,-2,0.22],"color":"#F2C089","metalness":1,"roughness":0.2},
  {"type":"box","count":48,"size":[0.05,0.16,0.44],"position":["1.97*sin(i*7.5*pi/180)","-2+1.97*cos(i*7.5*pi/180)",0],"rotation":[0,0,"-i*7.5"],"color":"#A9652C","metalness":1},
  {"type":"text","id":"degrees","value":31,"countUp":"1-0.6*outExpo(cold,0.7)","suffix":" °C","font":"Montserrat","weight":900,"width":2.7,"depth":0.18,"position":[0,-2,0.28],"color":"#FFF1DF","sideColor":"#7A3F16"}]}]}}
```
