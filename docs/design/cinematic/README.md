# Nuzky redesign: mobile and desktop

Build the screens to look exactly like these pictures.

- `mobile/*.png` are 390 × 844 pt iPhone screens exported at 2x. `mobile/kit.png` shows the shared parts.
- `desktop/*.png` are the desktop editor at 1512 × 945 (MacBook Pro 14") or 1440 × 900, exported at 2x.
- The source is `../../nuzky-cinematic.pen` on page "Page 1". It is plain JSON. Read exact values from it (colours, padding, radii, font sizes, copy) and do not measure the PNGs. Every picture here is a top-level frame with the name given in the tables below.
- Photos, project names, songs and numbers in the pictures are sample content.

`DESIGN.md` and `docs/INTERACTION.md` are still the law. Where a picture shows behaviour those files do not describe, the section "New behaviour" below lists it. Write that behaviour into `docs/INTERACTION.md` in the same PR that builds it. New visual values go into the code; `DESIGN.md` changes only with a general rule.

## Tokens

The `.pen` file defines them as variables named `m-*`. They have the same values as the tokens in `src/index.css`: `m-bg` `#060607`, `m-panel` `#18181b`, `m-well` `#111113`, `m-raised` `#2c2c30`, `m-fg` `#f2f2f5`, `m-muted` `#a1a1a9`, `m-subtle` `#6e6e75`, `m-accent` `#2997ff`, `m-accent-strong` `#0071e3`, `m-ok`, `m-danger` and `m-warn`, plus the clip colours `m-clip-video`, `m-clip-image`, `m-clip-audio`, `m-clip-title` and `m-clip-captions`.

## Mobile

These ten screens replace the look of the screens with the same role in `docs/mobile/SPEC.md`. That spec still lists every screen and state the app needs. A screen without a new picture (errors, offline, Get set up, the transcript, the remaining reels screens and others) takes the new look from the shared parts below and keeps its content from the old spec.

The pictures show iOS 26 with Liquid Glass. On Android and on iOS before 26, the same bars, panels and sheets are solid `m-panel` with a 1 px white 14 % hairline, as `docs/mobile/SPEC.md` describes.

| Picture | Frame | Old spec screen | What it shows |
|---|---|---|---|
| `n01-home.png` | N1. Home — Projects | 02, 33 | Projects: a large Continue card for the last project, Make reels from a long video, recent projects, New project, the glass tab bar with a separate search button |
| `n02-new-project.png` | N2. New project — pick footage | 03 | The Photos picker with clips numbered in the order they were picked, the picked strip, the format (9:16, 16:9, 1:1), First cut by AI and Create project |
| `n03-editor.png` | N3. Editor | 07, 32 | The editor: the video's own frame blurred behind the preview, a floating top bar, the playback row, the timeline (captions, video, sound and an Add text lane) and the glass tool dock over it |
| `n04-clip-speed.png` | N4. Clip selected — Speed | 14, 35 | A clip selected: white trim border, the clip toolbar, and the Speed panel with the new length and Keep pitch. The clip on the timeline is shorter and the project length went from 0:42 to 0:40 |
| `n05-captions-style.png` | N5. Captions — style | 25 | The Captions panel: Style, Words and Position, style presets drawn on the real frame, the highlight colour |
| `n06-ai-editing.png` | N6. AI editing | 10, 34 | The AI sheet while the agent edits: the user's request, the agent's steps, progress and Stop. The title bar says "AI is editing", and Back, Export, Undo and Redo are dimmed |
| `n07-sound-library.png` | N7. Sound library | 21 | In project, Music and Sound effects, search, filters, tracks with their waveform, length, BPM and licence, one track previewing with Add |
| `n08-export.png` | N8. Export | 27 | Resolution, frame rate, quality, the file size and the free space, Export to Photos |
| `n09-export-done.png` | N9. Export — done | 28 | Saved to Photos, the file's facts, TikTok, Instagram, YouTube Shorts, Save to Files and Back to editing |
| `n10-reels-moments.png` | N10. Reels — moments | 30 | Moments found in a 38-minute video on a strip of the whole video, each with its reason and score, four picked, Make 4 reels |

### Shared parts

Build these once and reuse them. The reusable ones are components in the frame "Nuzky mobile — kit".

- **Status bar**, **Glass button** (44 round), **Primary button** (`m-accent-strong`, 52 tall, white label), **Tab bar** (glass capsule with Projects, Reels, Style, Settings, and a round glass search button beside it) and **Sheet header** (grabber, 17 semibold title, round close button).
- **Editor skeleton** (N3 to N6): the frame of the video blurred and dimmed behind the preview, fading to `m-bg`; Back, the project name with "length · format · Saved" under it, and Export float over it. Under the video sit the time pill, the white Play button and the Undo and Redo pill.
- **Timeline**: the playhead is fixed in the middle and is white. Clips have a filmstrip, a dark name label and 6 pt radius. A square with a cut icon marks a cut. Sound shows its waveform. Empty lanes have a dashed border.
- **Tool dock**: a glass capsule 12 pt from the edges with AI, Edit, Audio, Text, Captions, Effects, Overlay and Adjust. It scrolls sideways, and the timeline runs on under it.
- **Clip toolbar and tool panel** (N4): tapping a clip swaps the dock for the clip's toolbar (Back, Speed, Volume, Split, Crop, Replace, Delete). The tool's panel floats above it as glass with a title, the detail in `m-muted` and a white round check that closes it. A tool opened from the dock (N5) takes the dock's place.
- When a panel is open, the preview gets smaller so that the selected clip stays visible on the timeline.

## Desktop

These are the existing desktop screens with the details finished: edges on shared lines, concentric radii, 1 px inner hairlines, a top highlight on floating capsules, tight and soft shadows only on floating layers, tabular numbers, real glyphs (−, ×, …), names cut with an ellipsis, label and value on one baseline, and shortcuts shown as keycaps. Compare each one with its original frame in the same file to see what changed.

| Picture | Frame | Original frame | What it shows |
|---|---|---|---|
| `d01-editor.png` | D1. Editor — refined | 6. Studio Cut — AI · MacBook Pro 14" | The editor while Claude edits: Split is hovered and shows the documented reason "AI is editing. Stop it to edit yourself."; fade-in and a volume line with two points on the music; cut markers on the video track; the playhead with a dark outline |
| `d02-clip-inspector.png` | D2. Clip selected — inspector, refined | 12. Video clip selected — inspector | A video clip selected, with the Playback speed menu of the transport open |
| `d03-tools-rail.png` | D3. Tools from the rail — refined | 13. Tools opened from the rail | The Tools menu opened from the left rail |
| `d04-command-k.png` | D4. ⌘K — refined | 14. ⌘K — find any feature or project | The launcher |
| `d05-home.png` | D5. Home — Projects, refined | 8. Home — Projects | The home screen |
| `d06-export.png` | D6. Export — settings, refined | 10. Export — settings | The export dialog, with the reason Export is off when the file name is taken |
| `d07-settings.png` | D7. Settings — refined | 15. Settings — Account and sync | Settings, Account |

### Transport under the preview

All four editor screens (D1 to D4) share the new transport. From the left: the current time and the length; Loop, Go to start, Play, Go to end, and Playback speed ("1×") in the middle, with Play in the centre of the preview; Mute, Safe zones, Ratio ("16:9") and, after a divider, Full screen on the right. Safe zones used an icon that looked like Full screen. It now uses a dashed square.

## New behaviour

The pictures show these, and `docs/INTERACTION.md` does not describe them yet:

- **Playback speed of the preview** (desktop transport, D2): 0.25×, 0.5×, 1× (Normal), 1.5× and 2×, with `Shift+<` slower and `Shift+>` faster. It changes only how the preview plays on this computer, like Mute. It does not change the project or the export.
- **Loop** (desktop transport): plays the video over and over.
- **Mobile Speed panel** (N4): it uses the clip speed and Keep pitch that `docs/INTERACTION.md` describes (0.1× to 10×, presets 0.5× to 3×). The dial in the picture shows a section of that range.

Decide anything else that is not in the pictures or the two specs with the maintainer before building it.
