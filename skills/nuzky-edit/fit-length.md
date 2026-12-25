## Fit a length the user names

When the user names a length ("do minuty", "under 60 s"), take out what the video needs least and keep everything it needs to make its point. The length is the user's; never invent one. Read the whole transcript before choosing anything.

### What stays

Choose what stays before what goes, sentence by sentence:

1. The main point: the one sentence you would keep if only one could stay, where the speaker says outright what the video claims. A title the user gives often names it: find where the speaker says that. An example, a definition or a closing remark that comes close to it does not replace it, and it is never the repeat: of two sentences that say the same, the plainer one stays.
2. What the user named.
3. The argument, its final point and anything a later sentence refers back to.

The sentence after a cut passage must still make sense without it: no "as I said" or "the second thing" pointing at what went. Never reach the length by speeding up speech or by shortening pauses below their usual length.

### What goes first

- The clean cut of Cut slips and pauses: slips, retakes, fillers and long pauses.
- Only while it is still too long, whole passages, each from a sentence's first word to a sentence's last, the ones the video misses least first: an aside it never comes back to; a second example or story that makes a point one already kept makes (keep the clearer one); a recap of what was just said; a long build-up to a point that lands as well sooner. A passage ends before the next sentence that stays: do not take the main point out with the aside or the false start before it.

### The first sentence

It opens the video, so it must make sense to someone who has heard nothing before it. When it begins with a word that joins it to what came before, in any language ("but", "and", "so", "because", "ale", "takže"), delete that word too, the one cut inside a kept sentence this needs. When it needs more than that, as with a "they" nobody has named, open on another sentence.

### Hitting the number

Choose all the passages at once from the transcript's times: the lengths of the sentences you keep, added up, are close to what is left, a little over it where the clean cut also takes pauses inside them. Try the whole list in one `edit_transcript` dry run. Only when its `duration_us.after` misses the length, or shows room for a passage you took out, change the list by that difference and try once more. Then pass the same `delete` and `delete_hesitations` to `rough_cut`, which also hides the speaker's jumps the dry run names. Fixing a cut afterwards can add time back, so check `duration_us` of get_state against the length before you end the run. "Under a minute" means under it; "about a minute" means within a few seconds of it, so a passage that would take it well under stays and is offered instead. When only cutting something the video needs would reach the length, leave that in, say what length the cut reached and offer the passages left as choices (A decision that is the user's), each with its length and what the viewer would lose.
