## Colour fields

The calm look: the picture is divided into a few large flat fields of colour and the video is one of them. Nothing lies on the footage, nothing fades; edges, big drawings and words move along one curve, on the word. It suits a company, a course, an interview, and anyone who asks for calm, clean or elegant. You say what is there and what each word changes. Nuzky places everything for the video's shape, sizes and breaks the words, keeps them readable, moves the speaker aside and checks it. This topic is enough on its own.

### One idea that changes

Before writing, finish this sentence for the passage: "at first you see ___, then ___ happens to it". What happens to the picture has to be what the sentence claims: nine sheets become two, a gap closes, one brick carries the wall. A row of different icons that illustrate words one after another is the failure to avoid; so is a title that repeats the captions. Two or three such graphics of 6 to 15 s in a minute, with the plain footage between them, beat one on every sentence. Not everything needs a drawing: a true number that takes its share of a field, or six words set large, is often the better picture.

### Writing it

`{"type":"addGraphic","startUs":…,"durationUs":…,"scene":{"name":"…","fields":{…}},"cues":[{"name":"two","timeUs":<start_us of the word>}]}`, with `fields`:

- `colors`: `[dark, main, accent]`, and `light` if you want to choose it, as #RRGGBB. The brand's when there is one, else from this footage: the darkest clothes, the largest saturated colour, the one warm or bright detail. The same in every graphic of a video, and never the ones in the example.
- `font`: Literata (a bookish serif), Inter, Montserrat, Poppins, Lexend, Roboto, Oswald, Anton or Bebas Neue: the brand's, or what fits the voice.
- `beats`: a list. The first says what is there, **each later one only what changes** and `at`, the cue it lands on. What a beat leaves out stays; what it names moves to its new state; null takes a key away. `"clear": true` clears words, cells and drawings first, for a new thought.

A beat has:

| key | |
|---|---|
| `title` | the thought in 2 to 7 words of the video's language; longer ones fit too |
| `note` | a small line under it: a source, a unit |
| `things` | drawings that act out the idea: `{"id","draw","count"}` |
| `cells` | fields of their own in a grid: `{"text","draw"}`, `{"value":62,"suffix":" %","text":"…"}`, `"of":100` fills its true share, several values of one unit get true lengths. A cell with an `at` of its own opens on its word, for a list |
| `video` | how much of the picture the video keeps (0.5), `"beam"` (it narrows to a cone of light on the speaker, the fields close in from the sides), or its 4 corners `[[x,y],…]` clockwise from the top left in shares of the frame, for a slanted edge, a doorway or a narrow window |
| `color` | the field behind it all: dark, main, accent, light |

`things` are matched by `id` from beat to beat: another `count` sends the spare copies away or brings more, other parts turn into the new ones, `"gone": true` removes one. Leave out `x`, `y` and `size` and copies stand in rows of the right size. To move one yourself, they are 0 to 100 of the free field; `px`, `py` and `pw` are where Nuzky would put it: `"y":"i==3 ? py-20 : py"`.

`draw` is a list of parts in a box of 0 to 100, drawn as you would cut it from paper: 3 to 10 large flat shapes, no outlines. One of `d` (an SVG path), `rect` [x,y,w,h,radius], `circle` [x,y,r], `text`, `value` or `parts` (a group), with `tone` 1 (default, lightest against the field), 2, 3, `accent` or `field`, `stroke` for a line, `x y turn scale scaleX scaleY pivot`, `count`, `inside` (the `id` of the part that masks it, such as water in a glass). A path that a later beat gives with the same commands flows into it: a level falls, a bar grows. Any number may be an expression of `t` (seconds), `i` and `n` (which copy of how many), `rnd(1)` and cues: `"3*sin(t*2+i)"`, `"90*out(open,0.6)"`. Give one part a small motion of its own. Ready drawings: `calendar cart clock coin cup document eye heart house key person phone`; eyes look at the speaker.

Look once with `inspect_frames` (`clip_id`), fix what is wrong in one `updateGraphic` `set` (`{"fields.beats[1].title":"…"}`), and stop.

### Example

Paperwork that shrinks: nine sheets stand there, on "two" seven leave and the two that stay grow, then the share it saves fills its field.

```json
{"name":"Nine forms to two","fields":{"colors":["#14213A","#2E6A78","#E0A13A"],"font":"Montserrat","beats":[
 {"at":"nine","title":"Nine forms for one signature","things":[{"id":"form","count":9,"draw":[
   {"d":"M12 2H66L88 24V98H12Z"},{"d":"M66 2L88 24H66Z","tone":2},
   {"rect":[24,"40+i*13","52-i*11",5],"count":3,"tone":3},{"d":"M24 86C34 72 40 98 52 82","stroke":4,"tone":"accent","trim":"out(1+i*0.1,0.5)"}]}]},
 {"at":"two","title":"Now two","things":[{"id":"form","count":2}]},
 {"at":"saved","clear":true,"title":"The rest is time for clients","cells":[{"value":6,"of":8,"suffix":" h","text":"back every day"}]}]}}
```
