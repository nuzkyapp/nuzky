## Colour fields

The calm look: the picture is a few large flat fields of colour and the video is one of them. Nothing lies on the footage; drawings and words change on the word. You say what is there and what each word changes; Nuzky lays it out for the video's shape and moves the speaker aside in every shot. Read no other graphics topic for it.

### One idea that changes

First finish this sentence: "you see ___, then ___ happens to it". What happens is what is claimed: nine sheets become two, a gap closes. Never a row of icons that illustrate words.

Draw a thing a stranger would name by its outline without the title, from its best known side: a hand, a fish, a bottle. A person is the ready `head` or not drawn. What has no shape (a feeling, a technique) is not drawn: set the words or a true number large and give the footage more room (`video` 0.65).

One graphic carries the whole explanation: its fields stand from the first point to the last while words and drawings change in them. The whole footage is for an intro or an aside, not between points.

### Writing it

`{"type":"addGraphic","startUs":…,"durationUs":…,"scene":{"name":"…","fields":{…}},"cues":[{"name":"two","timeUs":<start_us of the word>}]}`, with `fields`:

- `colors`: `[dark, main, accent, light]` as #RRGGBB, the last optional, one set for the video: the brand's, else from this footage: the darkest clothes, the largest saturated colour, the one bright detail.
- `font`: Literata (a bookish serif), Inter, Montserrat, Poppins, Lexend, Roboto, Oswald, Anton or Bebas Neue: the brand's, or what fits the voice.
- `beats`: the first says what is there, **each later one only what changes** and `at`, the cue it lands on. What it leaves out stays, null removes a key, `"clear": true` clears words, cells and drawings first.

| key of a beat | |
|---|---|
| `title` | 2 to 4 words, what the picture does not say; a sentence only if the user asks for one |
| `note` | a small line under it: a source, a unit |
| `things` | drawings that act out the idea: `{"id","draw","count"}` |
| `cells` | fields in a grid: `{"text","draw"}`, `{"value":62,"suffix":" %","text":"…"}`; `"of":100` fills its true share, several values of one unit get true lengths. For a list each has an `at` of its own |
| `video` | how much of the picture the video keeps (0.5), `"beam"` (a cone of light on the speaker), or its 4 corners `[[x,y],…]` clockwise from the top left as shares of the frame, for a slanted edge |
| `color` | the field behind it all: dark, main, accent, light |

`things`, and the parts of a drawing, are matched by `id` from beat to beat, so send only what changes: another `count` sends the spare copies away or brings more, new shapes and places are moved to, `"gone": true` removes one. Nuzky sets things side by side; to move one, `x`, `y` and `size` are 0 to 100 of their field, `px`, `py` and `pw` where it would be: `"y":"i==3 ? py-20 : py"`.

`draw` is a list of parts in a box of 0 to 100: 3 to 10 large flat shapes, no outlines. Each has one of `d` (an SVG path), `rect` [x,y,w,h,radius], `circle` [x,y,r], `text`, `value` or `parts` (a group), and `tone` 1 (lightest against the field), 2, 3, `accent` or `field`, `stroke` for a line, `x y turn scale scaleX scaleY pivot`, `count`, `inside` (the `id` of the part that masks it). `x y` move a part; a text has its middle there. A path with the same commands flows into its new shape. Any number may be an expression of `t` (seconds), `i` of `n` (which copy), `rnd(1)` and cues: `"3*sin(t*2+i)"`, `"90*out(open,0.6)"`. Ready drawings: `calendar cart clock coin cup document eye head heart house key phone`, also among your parts: `["head",{"rect":[0,60,100,40],"inside":"hair","tone":"accent"}]` colours the ends of its `hair`.

Nuzky frames the footage for its field and follows the head: no `reframe`, zooms or keyframes. Fields may show what the frame cut off; `crop` keeps it out. Look once, a time for each beat on one sheet (`inspect_frames` with `times_us`), fix all in one `updateGraphic` `set` (`{"fields.beats[1].title":"…"}`), and stop.

### Example

```json
{"name":"Nine forms to two","fields":{"colors":["#14213A","#2E6A78","#E0A13A"],"font":"Montserrat","beats":[
 {"title":"Nine forms for one signature","things":[{"id":"form","count":9,"draw":[
   {"d":"M12 2H66L88 24V98H12Z"},{"d":"M66 2L88 24H66Z","tone":2},
   {"rect":[24,"40+i*13","52-i*11",5],"count":3,"tone":3},{"d":"M24 86C34 72 40 98 52 82","stroke":4,"tone":"accent","trim":"out(1+i*0.1,0.5)"}]}]},
 {"at":"two","title":"Now two","things":[{"id":"form","count":2}]},
 {"at":"saved","clear":true,"title":"The rest is time for clients","cells":[{"value":6,"of":8,"suffix":" h","text":"back every day"}]}]}}
```
