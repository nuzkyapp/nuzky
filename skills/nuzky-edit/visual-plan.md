## What the viewer sees through the whole video

A talking head with captions is a recording. An edit gives the viewer something new to look at every few seconds, each tied to what is said then, so the video reads as made, not as filmed. Plan the picture for the whole video before adding anything when the user asks for a richer, more dynamic or more worked-on edit ("ať to vypadá, že jsem si s tím dal práci", "make it pop", "udělej to zajímavější"), or the creator's style edits that way. Otherwise add only what they asked for. The style's rules on zoom, graphics, transitions and sound win over the numbers here; the tools and their numbers are in the topics named below.

### Plan first

After the cut, so nothing planned sits on words that go, and after the captions, so every graphic knows where they are:

1. Read the whole transcript (`get_transcript(detail: "sentences")`) and mark its parts: the hook, each point, the payoff, the end.
2. See what the user gave you to show: the project's pictures and videos that are not on the timeline yet (`get_state`), and any list of shots they wrote. Their names usually say where each belongs. Look at each with `inspect_image` or `frame_sheet`, and at the footage with `inspect_frames(sample: "changes")`: where the face is and where the frame is empty.
3. Write the plan before the first edit, one line per moment: its words (first and last word's number), what the viewer sees and where in the frame, the tool, and the sound if it gets one. Tell the user the plan in a few lines, then make it in one run; do not ask them to approve it.

### What each moment gets

In a how-to done on camera no row means a 3D scene, and graphics-3d stays closed, unless the user or their style asks for graphics or to show how it works. When someone calmly explains a few ideas or calmly presents or reviews a product, and their style names no other look, colour-fields takes the place of every scene, number and list below.

| The moment | What the viewer sees | Topic |
|---|---|---|
| The hook, the first 3 s | The shot of what the claim is about, whenever the footage has one, the voice under it, its few words beside the thing; else the scene, already moving. A talking head with a card is the weakest start | broll, graphics-3d, motion-graphics |
| Proof the viewer can see: a tweet, a headline, a chart, the product, the screen | It, while it is talked about and not after: over the whole frame when it has to be read, in a window when the speaker's face matters, cropped to the part that is meant | broll, frame-screen, motion-graphics |
| The idea, the number or the story the video explains | One scene that shows it and develops through the video: the speaker in a set built for it, a thing that changes on the word | motion-graphics, graphics-3d |
| A number, a price, a comparison | That scene again: things to count or compare in it, on the word | graphics-3d, motion-graphics |
| The steps of a how-to | Each numbered, large, on its word | motion-graphics |
| Footage of a product, a place or hands at work that shows it already | The footage, uncovered, and beside it what it cannot show: the inside, the path, the amount, step by step | motion-graphics, graphics-3d |
| A person or a source quoted | Their name, or the quote | motion-graphics |
| A list ("three reasons") | Its items, each on the word that names it | motion-graphics |
| A key claim or a punchline | A punch-in for the thought, its key word marked in the captions | punch-in, cut |
| Pointing at something on screen | A box, a circle or an arrow there | shapes |
| A new part | A transition or a title for the part, a change in the music | choosing-transitions, titles, music |
| A stretch where nothing above applies | A slow push-in over one sentence, or B-roll of what is talked about | zoom, broll |

Where a picture or a video the user gave you fits what is said, use it before anything you find or generate, and show it once. Leave out what fits no moment, and say which.

### Rhythm

- In a short vertical video something changes every 3 to 6 s, in a long one every 6 to 12 s: a cut, a new framing, something that comes in or leaves. Not evenly: dense where the video argues, with proof and numbers, calm where it explains.
- One new thing at a time. Captions and one graphic are what a viewer can follow; while a picture has to be read, hold the framing still, and give it the time its words need.
- The hook and the payoff get the strongest moments; the middle must not outdo them.
- One family for the whole video: 3 to 5 colours read off the footage and one font, or the creator's own, the captions' key words in them too, two or three kinds of entrance, one or two transitions, one look for every picture shown. Graphics nobody asked for may be few, never a stopgap: no stock yellow label, no emoji.
- A sound belongs to what moves: a whoosh under something that flies in, a pop or a click under something that appears, not on every one: once the picture is done, 3D scenes too, `mix_sound` with `auto_effects` places them and mixes the rest (music).

### Taste

These order what is there and add nothing, so a calm style stays calm.

- One thing to look at. The word that carries the sentence is two to three times the size of the rest, close to it, or nothing is: all large is all small. Half of the captions carry no large word.
- Two strong moments have 3 s of quiet between them. What is meant to hit gets a second of its own, and nothing else then.
- The accent means one thing, the thing talked about, from the first frame to the last.
- Neighbouring shots differ in the size of the person, the ground or the layout.
- Text that does not read gets a darker room behind it (background), before an outline, a box or a shadow.
- What arrives starts fast and stops softly; a finished picture rests 0.4 to 0.8 s. The first frame already moves.

### Where things go

Give pictures and graphics a place the `map` calls `free`, such as the wall above a head. One place holds one thing at a time: a title, a sticker and high captions all want the room above the head, so give it to one and leave the others out or for later. When an edit answers `lies_over`, move the thing or change its time, unless the user wants it there; the map says what lies where and when. Nothing lies on a head, forehead and hair included, or on what the viewer is meant to see then; with no room, make the speaker smaller in a scene or drop the words. What has to be read must be readable on a phone: crop a screenshot to the lines that matter (`transform.crop`).

### Check it

- `inspect_frames(sample: "changes", safe_area: true)` over the whole video for an overview, then `inspect_frames(times_us, safe_area: true)` at each thing you added: as it comes in, while it shows and as it leaves. It is readable, clear of the face and the captions, comes on its words and leaves when the thought is over.
- `analyze(kind: "covered_faces")` on a vertical video, as the reframe topic says.
- Tell the user what you added, in order of time, and what you left plain and why.
