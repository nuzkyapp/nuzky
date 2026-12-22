## What the viewer sees through the whole video

A talking head with captions is a recording. An edit gives the viewer something new to look at every few seconds, each tied to what is said then, so the video reads as made, not as filmed. Plan the picture for the whole video before adding anything when the user asks for a richer, more dynamic or more worked-on edit ("ať to vypadá, že jsem si s tím dal práci", "make it pop", "udělej to zajímavější"), or the creator's style edits that way. Otherwise add only what they asked for. The style's rules on zoom, graphics, transitions and sound win over the numbers here; the tools and their numbers are in the topics named below.

### Plan first

After the cut, so nothing planned sits on words that go, and after the captions, so every graphic knows where they are:

1. Read the whole transcript (`get_transcript(detail: "sentences")`) and mark its parts: the hook, each point, the payoff, the end.
2. See what the user gave you to show: the project's pictures and videos that are not on the timeline yet (`get_state`), and any list of shots they wrote. Their names usually say where each belongs. Look at each with `inspect_image` or `frame_sheet`, and at the footage with `inspect_frames(sample: "changes")`: where the face is and where the frame is empty.
3. Write the plan before the first edit, one line per moment: its words (first and last word's number), what the viewer sees, the tool, and the sound if it gets one. Tell the user the plan in a few lines, then make it in one run; do not ask them to approve it.

### What each moment gets

| The moment | What the viewer sees | Topic |
|---|---|---|
| The hook, the first 3 s | The claim as a big title, behind the speaker when the frame has room above them, or the strongest proof at once, in a tighter framing | titles, motion-graphics, punch-in |
| Proof the viewer can see: a tweet, a headline, a chart, the product, the screen | It, while it is talked about and not after: over the whole frame when it has to be read, in a window when the speaker's face matters, cropped to the part that is meant | broll, frame-screen, motion-graphics |
| The idea the video turns on, once or twice a video | The speaker in a set built for it, where something changes on the word | motion-graphics |
| An idea, a feeling, a situation, a metaphor | It as a scene: who, what, and what happens between them | motion-graphics |
| A number, a price, a comparison | The number, large, as it is said; two things side by side | motion-graphics |
| A person or a source quoted | The quote and whose it is | motion-graphics |
| A list ("three reasons") | Its items, each on the word that names it | motion-graphics |
| A key claim or a punchline | A punch-in for the thought, its key word marked in the captions | punch-in, cut |
| Pointing at something on screen | A box, a circle or an arrow there | shapes |
| A new part | A transition or a title for the part, a change in the music | choosing-transitions, titles, music |
| A stretch where nothing above applies | A slow push-in over one sentence, or B-roll of what is talked about | zoom, broll |

Where a picture or a video the user gave you fits what is said, use it before anything you find or generate, and show it once. Leave out what fits no moment, and say which.

### Rhythm

- In a short vertical video something changes every 3 to 6 s, in a long one every 6 to 12 s: a cut, a new framing, something that comes in or leaves. Not evenly: dense where the video argues, with proof and numbers, calm where it explains.
- One new thing at a time. Captions and one graphic are what a viewer can follow; while a picture has to be read, hold the framing still, and give it the time its words need (motion-graphics has the measure).
- The hook and the payoff get the strongest moments; the middle must not outdo them.
- One family for the whole video: one set of colours and one font, from what the user asked for, their style, the footage or the subject, two or three kinds of entrance, one or two transitions, one look for every picture shown. Ten different ideas read as a pack of templates.
- A sound belongs to what moves: a whoosh under something that flies in, a pop or a click under something that appears, well under the voice and not on every one (music). The same few sounds through the video.

### Where things go

Find the empty part of the frame first, such as the wall above a head on a vertical video, and give pictures and graphics that place, inside the safe area. The face, the eyes and the mouth stay clear, and so do the captions. What has to be read must be readable on a phone: crop a screenshot to the lines that matter (`transform.crop`) rather than showing a page.

### Check it

- `inspect_frames(sample: "changes", safe_area: true)` over the whole video for an overview, then `inspect_frames(times_us, safe_area: true)` at each thing you added: as it comes in, while it shows and as it leaves. It is readable, clear of the face and the captions, comes on its words and leaves when the thought is over.
- `analyze(kind: "covered_faces")` on a vertical video, as the reframe topic says.
- Tell the user what you added, in order of time, and what you left plain and why, so they can ask for more or less of a kind.
