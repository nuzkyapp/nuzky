## Cutting from one shot to the next

For a video made of several shots, and for a cut the user names. The straight cut stays the default (choosing-transitions) and the creator's style (`get_style`) wins. These techniques are found in the footage, not added to it: look at every file with `frame_sheet` first, then see whether two shots offer one. In a video nobody asked to be stylised one or two such cuts are plenty, and none is fine.

### What the shots must have

| Technique | It works when | Leave it when |
|---|---|---|
| J-cut: the next shot is heard before it is seen | The next shot has a sound of its own that makes the viewer curious: a place, a voice, a machine | Someone still speaks under it |
| L-cut: the voice runs on over the next shot | The next shot shows what the sentence is about, or how someone listens | The next shot opens on a word of its own |
| Match cut: one shape turns into another | Both shots hold a like shape, pose or movement, and the two belong together in the story | The likeness has to be explained |
| Cut on action: one movement over two angles | The same movement is in both shots, in the same direction on screen | The second shot shows another movement, or the same one from its start |
| Invisible cut: two takes pass for one | The first ends and the second begins with the frame filled by the same thing: the dark, a wall, a back, a blur | Either shot never fills the frame |
| Whip pan: a swing of the camera carries the cut | The first ends in a swing and the second begins in one, the same way | Nothing swings: that is a transition, only when the user or the style wants it |
| Smash cut: from quiet to loud at once | A quiet, still shot right before a loud or busy one, and the clash is a joke or a shock | The two are about equally loud, or it calls for a calm video |
| Cross-cutting: two events at once | Two actions that go on at the same time and are heading for one moment | One is only a picture of the other: that is a cutaway (broll) |
| Montage: a long change in seconds | Three or more stages of one change or one piece of work | The shots are only nice, with no change between them: cut them to the music instead (beats) |

When the user asks for one by name and the shots do not have it, look through all the files for a pair that does. Without one, say what is missing and how to film it, make the cut that comes nearest without passing it off as the technique, and add no effect in its place unless they agree.

### How to make each

- **J-cut and L-cut.** Only between two different shots at normal speed: inside one recording the sound past a cut is what the cut took out. Finish the cut of the picture and the speech first. Then `detachAudio` on the clip whose sound crosses it, and `trimClip` the new audio clip alone: for a J-cut start it about 0.5 s sooner, `startUs` and `sourceInUs` less by the same amount, the one source time you work out yourself; for an L-cut make it up to 1 s longer, to the end of the word or the sentence. The file must go on past the picture's cut: a clip that starts at 0 of its file first loses that much of the start of its picture. When the sounds of both shots are detached, move one to another audio track first, as they cannot overlap on one. Two voices never sound at once, so turn the other shot's sound down there or fade it (`fadeInUs`, `fadeOutUs`).
- **Match cut.** Choose the two frames that look most alike, then read the place and size of the shape in both from `inspect_frames` at width 640. Enlarge the shot where it is smaller to k times its present `scale` and set `x` = tx - 0.5 - k(cx - 0.5 - x0), and `y` alike, where c is the shape's centre in that shot and t its centre in the other, as fractions of the frame, and x0 the clip's `x` until now. Where the picture then no longer fills the frame, enlarge both. Colours may differ, the outline may not.
- **Cut on action.** Look at the movement closely in both, `frame_sheet` with a `range_us` of a second. Leave the first shot in the middle of the movement and enter the second at the same phase, never earlier, or the viewer sees the start twice. One shot's sound runs through both.
- **Invisible cut.** Cut both at their fullest cover, with nothing recognisable left in either frame. Covers of a different tone take a `dissolve` of 0.1 to 0.2 s between them. The sound must not change at the cut either: let one room run over it as in an L-cut.
- **Whip pan.** Cut straight inside both blurs, where they are strongest, with no transition on it. When the user wants the effect without a filmed swing, `whipLeft` looks like a camera turning right and `whipRight` like one turning left: 0.3 to 0.4 s, the way the shots already move.
- **Smash cut.** Let the quiet shot last 1 to 2 s longer than it needs, with nothing that warns: no fade, no rising sound, no music running into it. The loud shot starts at full strength on its first frame, so trim its quiet start. Leave `normalize` and `leveler` off on both, as they even out what the cut is made of.
- **Cross-cutting.** Take turns, each event going on from where it would be by then, not from where you left it. Every piece is a little shorter than the last, such as 3, 2.5, 2, 1.5 and 1 s, and the last one is the moment they meet, held longer. One sound runs under both.
- **Montage.** Order the stages by what they show or by `recorded_at` (`clip_metadata`), never by file name. Bring them to one framing as in a match cut, give them equal lengths or bars of one song (beats), their own sound off, and hold the last stage longest.

### Check it

`inspect_frames` at the last frame before each such cut and the first one after it, side by side. For one made of sound also `activity` over 2 s around it: `loudness_db` must show the change where you meant it. A technique that does not read in those two frames goes back to a straight cut. Tell the user which you used, where and why, in a sentence.
