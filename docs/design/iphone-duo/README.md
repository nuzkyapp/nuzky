# Nuzky on iPhone Duo

How the phone app looks and behaves on iPhone Duo: closed, closed and sideways, open, half-folded on a table, and in Split View. It is a design, nothing of it is built or tried on a device yet.

- `screens/*.webp` are the pictures, at 2x (`poses.webp` at 1x). Build the screens to look like them.
- `layout.txt` has the position, size, radius, fill, font size and text of every part of every screen in points, one line each, indented by parent. Read values from it instead of measuring the pictures. Coordinates are relative to the parent. A part without `x` and `y` is laid out by its parent. Filmstrips, waveforms, ruler labels and keyboard keys are left out.
- Photos, projects, songs and numbers in the pictures are sample content.

`mobile/README.md` stays the law for the parts themselves. Where a picture differs from it in a colour, a font, a clip's look, a panel's controls or wording, the app is right: take only the **place and size** of things from here. The pictures use JetBrains Mono and older clip colours; the app has Geist Mono and `mobile/src/theme.ts`.

![The phone closed, open and half-folded](screens/poses.webp)

## The idea

The tools, Play and the timeline sit at the right edge. Open the phone and they stay under the same thumb, while the video gets the whole new left page. The right page of the open phone is the closed phone: everything moves 485 pt to the right, Play and the timeline 6 pt down and the tools 9 pt up.

## The device

| | Size in points | Safe area | Corners |
|---|---|---|---|
| Closed | 466 × 678 | right 84, bottom 34 | 8 at the hinge (left), 59 at the right |
| Closed, sideways | 678 × 466 | right 84 (left when turned the other way), bottom 34 | 59 on the long side away from the hinge |
| Open | 951 × 669 | right 84, bottom 34 | 55 |
| Open, upright (also on a table) | 669 × 951 | top 82, bottom 34 | 55 |

The fold is 40 pt wide in the middle: x 455.5 to 495.5 open, y 455.5 to 495.5 upright. The system reserves it only while the phone is half-folded.

Sizes, safe areas and the fold are [measured by screens.guide](https://screens.guide/devices/iphone-duo) in the simulator of iOS 27.1, not published by Apple. Check them in the simulator first. Apple's rules are in [Designing for iPhone Duo](https://developer.apple.com/design/human-interface-guidelines/designing-for-iphone-duo): controls go to the side except on the open phone held upright, and the layout follows the size of the window and its safe areas, never the device or the pose.

## Which layout

Choose by the window, so Split View and later devices work too. The limits are a proposal.

| Layout | When | Pictures |
|---|---|---|
| One page | narrow and upright, with a safe area at the side | DU1 to DU4, DV1, DH1, DS1, DM1, DM2 |
| One page, sideways | wider than tall, under 600 pt tall, with a safe area at the side | DU5, DV2, DH2, DS2 |
| Two pages | at least 840 pt wide and 600 pt tall | DU6 to DU13, DV3, DH3, DS3, DM3 |
| Stacked | at least 600 pt wide and taller than wide | DU15, DV4, DH4, DS4 |
| Today's phone | everything else | none, it does not change |

### The right edge (one page and two pages)

The edge is 84 pt wide: 12 pt, controls of 48 pt, 24 pt. From the top: the camera (closed only) and the status bar, which belong to the system, then Back, Export 8 pt under it, and the tools in one glass capsule whose end is 24 pt from the bottom.

- Dock: AI, Edit, Captions, Text, Audio, Project and More. Each is 44 × 50 pt, a 20 pt icon over a label of 9 to 10 pt. More holds the rest of the dock.
- A selected clip swaps the dock for its own tools, with Delete as a round button of its own under the capsule (DV1, DV3).
- The open tool is marked. Another tool opens directly, without closing the first, as no panel covers the tools.
- On Home the capsule holds the four tabs, and New project, Search and More stand under the status bar.
- In Split View Nuzky at the left has its controls at the left edge (DU16). Read the side from the safe area.
- Closed and sideways, there is room for three tools and More, or two and More over Delete.

### One page

The content is 382 pt wide. The name is at y 15, the video at y 40 and 384 pt tall, Play at y 432 and the timeline from y 484. With a panel open, the video is 250 pt tall, Play at y 298, a 38 pt strip of the main track at y 350 and the panel from y 396 (DU3).

A widescreen video is 366 × 206 pt, and the timeline takes the height it leaves (DH1).

### Two pages

- **Vertical, 4:5 and square video** (DU7 to DU9, DV3, DS3): the video is alone on the left page, 354 × 629 pt for 9:16, with its own buttons under the left thumb. The right page has the name, the panel (366 × 372 pt at x 493, y 54), Play at y 438 and the timeline from y 490. With nothing open, the panel's place holds Project.
- **Widescreen video** (DH3, DU11): with no panel the video spans both pages and the timeline the full width. A panel takes the right page and the video moves to the left one. The timeline keeps the full width.
- **Transcript** (DU10): the video, its strip and Play are on the left page, the words on the whole right one.
- **Home** (DU6): the last project is the left page, Recent the right one. **New project** (DU13): the library left, the picked clips in their order and Create project right.

No button lies on the fold in these screens. What scrolls may cross it.

### Stacked

Bars are horizontal. The video is above the fold, everything to press below it, except Back and Export. Play is at y 504, the timeline from y 564 and the dock at the bottom. A panel, with the keyboard if it needs one, takes the lower half under y 496 (DH4). A voiceover shows the script above the fold in 28 pt beside the video (DV4).

## When the phone changes

Write this into `docs/INTERACTION.md` with the code that does it.

- Opening, closing, turning or folding the phone keeps the project, the playhead, the selected clip, the open panel and its tab, the scroll of the timeline and a text being typed. Playback goes on.
- Every layout has every function. What does not fit goes into More.
- Folding a phone with two pages moves nothing, except a widescreen video that spans both: it goes to the left page.
- Two things move with the layout: the preview's own buttons, and the place of a panel.

## What the code trips on today

- `mobile/app/editor.tsx` takes `sideways` from `window.width > window.height`. The open Duo is wider than tall, so it gets the layout of a small phone held sideways, with its tools at the left and the AI beside the preview.
- `mobile/app/(tabs)/_layout.tsx` draws the tab bar itself, so the system does not move it to the side.
- The insets at the left and right differ. Anything that doubles one of them, or centres on the window, is off.
- React Native has no API for the fold as far as we know. Two pages keep it clear without one. The widescreen video over both pages needs a native module, or it can stay on the left page until there is one.
- Apps built with an SDK older than iOS 27.1 may not fill the screen. This is from third parties, try it first.

## Not designed yet

- Errors, offline, Settings, Reels, Style, teams, the cover editor, the sound library and the export settings. Until they have a picture, they keep today's content inside the new safe areas, in one column on the right page or two where they have a list and a detail.
- Square video has no picture. It is laid out as 4:5.
- The open phone flat and upright uses the stacked layout.
- The height of the keyboard in DM2 and DH4 is a guess, and so is the thumb's reach in DU17.

## Open decision

Vertical video on the open phone: the pictures give it the whole left page, 354 pt wide, and this is the recommended layout. `du14` is the alternative, with the timeline over both pages and the video only 219 pt wide.

## Pictures

| Picture | What it shows |
|---|---|
| [`du01`](screens/du01-closed-home.webp) | Closed: Home |
| [`du02`](screens/du02-closed-editor.webp) | Closed: the editor |
| [`du03`](screens/du03-closed-captions.webp) | Closed: a panel open |
| [`du04`](screens/du04-closed-ai-at-work.webp) | Closed: the AI edits, Export and Undo are off |
| [`du05`](screens/du05-closed-sideways-editor.webp) | Closed and sideways: the editor |
| [`du06`](screens/du06-open-home.webp) | Open: Home |
| [`du07`](screens/du07-open-editor.webp) | Open: the editor with nothing selected |
| [`du08`](screens/du08-open-captions.webp) | Open: Captions |
| [`du09`](screens/du09-open-ai-at-work.webp) | Open: the AI edits |
| [`du10`](screens/du10-open-transcript.webp) | Open: Transcript |
| [`du11`](screens/du11-open-widescreen-video.webp) | Open: a widescreen video with a panel |
| [`du12`](screens/du12-open-export-done.webp) | Open: the export is done |
| [`du13`](screens/du13-open-new-project.webp) | Open: New project |
| [`du14`](screens/du14-alternative-timeline-across-both-pages.webp) | The alternative for vertical video, not recommended |
| [`du15`](screens/du15-half-folded-on-a-table.webp) | On a table: the editor |
| [`du16`](screens/du16-open-next-to-photos.webp) | Split View: a clip dragged from Photos onto the timeline |
| [`du17`](screens/du17-thumb-reach.webp) | What a resting thumb reaches, an estimate |
| [`dv01`](screens/dv01-vertical-closed-clip-selected.webp) | Vertical, closed: a clip selected |
| [`dv02`](screens/dv02-vertical-closed-and-sideways.webp) | Vertical, closed and sideways |
| [`dv03`](screens/dv03-vertical-open-speed-of-a-clip.webp) | Vertical, open: Speed of a clip |
| [`dv04`](screens/dv04-vertical-on-a-table-record-a-voiceover.webp) | Vertical, on a table: a voiceover being recorded |
| [`dh01`](screens/dh01-widescreen-closed.webp) | Widescreen, closed |
| [`dh02`](screens/dh02-widescreen-closed-and-sideways-look.webp) | Widescreen, closed and sideways: a panel open |
| [`dh03`](screens/dh03-widescreen-open-the-whole-picture.webp) | Widescreen, open: no panel |
| [`dh04`](screens/dh04-widescreen-on-a-table-write-a-title.webp) | Widescreen, on a table: a title being typed |
| [`ds01`](screens/ds01-4x5-closed.webp) | 4:5, closed |
| [`ds02`](screens/ds02-4x5-closed-and-sideways.webp) | 4:5, closed and sideways |
| [`ds03`](screens/ds03-4x5-open-cut-to-the-beat.webp) | 4:5, open: Beats |
| [`ds04`](screens/ds04-4x5-on-a-table.webp) | 4:5, on a table |
| [`dm01`](screens/dm01-closed-widescreen-made-vertical.webp) | Closed: Format turns a widescreen video vertical |
| [`dm02`](screens/dm02-closed-write-a-title.webp) | Closed: a title being typed |
| [`dm03`](screens/dm03-open-widescreen-made-vertical.webp) | Open: Format turns a widescreen video vertical |
| [`dm04`](screens/dm04-open-widescreen-in-full-screen.webp) | Open: full screen |
| [`dm05`](screens/dm05-closed-vertical-in-full-screen.webp) | Closed: full screen |
