## Fit a length the user names

When the user names a length ("do minuty", "under 60 s"), take out what the video needs least and keep everything it needs to make its point. The length is the user's; never invent one. Read the whole transcript before choosing anything.

### What goes first

- The clean cut of Cut slips and pauses: slips, retakes, fillers and long pauses.
- Only while it is still too long, whole passages, each from a sentence's first word to a sentence's last, the ones the video misses least first: an aside it never comes back to; a second example or story that makes a point one already kept makes (keep the clearer one); a recap of what was just said; a long build-up to a point that lands as well sooner.

### What stays

The opening, the argument, its final point, anything a later sentence refers back to and anything the user named. The sentence after a cut passage must still make sense without it: no "as I said" or "the second thing" pointing at what went. Never reach the length by speeding up speech or by shortening pauses below their usual length.

### Hitting the number

Choose all the passages at once from the transcript's times: the lengths of the sentences you keep, added up, are close to what is left, a little over it where the clean cut also takes pauses inside them. Try the whole list in one `edit_transcript` dry run. Only when its `duration_us.after` misses the length, or shows room for a passage you took out, change the list by that difference and try once more. Then pass the same `delete` and `delete_hesitations` to `rough_cut`, which also hides the speaker's jumps the dry run names. Fixing a cut afterwards can add time back, so check `duration_us` of get_state against the length before you end the run. "Under a minute" means under it; "about a minute" means within a few seconds of it, so a passage that would take it well under stays and is offered instead. When only cutting something the video needs would reach the length, leave that in, say what length the cut reached and offer the passages left as choices (A decision that is the user's), each with its length and what the viewer would lose.
