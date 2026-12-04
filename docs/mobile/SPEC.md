# Nuzky for iOS and Android: design spec

This is the design to build the mobile app from. Build it to look exactly like the screens.

- `screens/*.png` show how each screen looks, exported at 2x from a 390 × 844 pt frame (the phone held sideways is 844 × 390).
- `../../nuzky.pen` is the source of the design. It is plain JSON. Read exact values from it (colours, padding, radii, font sizes, copy) instead of measuring the PNGs. Every screen is a top-level frame on the page "Page 1" with the same name as in the table below. The page "Explorations" holds discarded directions; do not build them.
- `../../DESIGN.md` describes the desktop app's look. The mobile app uses the same tokens and the same rules for type, colour and copy.

The design is 390 pt wide. A phone such as iPhone 17 (402 pt) is wider: let the layout stretch, do not pixel-match.

## Build order

1. Tokens and the shared parts below. Every screen is made of them, so build them once and reuse them.
2. The editor (`07`), then a clip (`14`), the AI chat (`10`) and Home (`02`).
3. The rest, row by row.

After each screen, take a screenshot in the simulator and compare it with its PNG.

## Tokens

| Token | Value | Use |
|---|---|---|
| `bg` | `#060607` | Screen background |
| `panel` | `#18181b` | Panels, sheets, the tool dock |
| `well` | `#111113` | Timeline, segmented control track |
| `raised` | `#2c2c30` | Buttons, fields, tiles |
| `fg` | `#f2f2f5` | Text, the playhead, the selected clip's border |
| `muted` | `#a1a1a9` | Secondary text and icons |
| `accent` | `#2997ff` | Selected state, sliders, progress |
| `accent-strong` | `#0071e3` | Prominent buttons, always with white text |
| `ok` / `danger` / `warn` | `#30d158` / `#ff453a` / `#ff9f0a` | Done, delete, pauses and beats |

Clip colours: video `#245891`, image and overlay `#43468e`, sound `#17603c`, text `#865316`, captions `#5a3f9a`.

Inter everywhere, weights 400 to 800. Screen titles 28 bold, sheet titles 17 semibold, panel titles 15 semibold, body 13 to 15, labels under icons 11 medium (10 in the tab bar), never below 10. Icons are lucide, 22 in toolbars, 16 to 20 elsewhere. Sentence case, no uppercase labels above headings.

## Shared parts

- **Top bar** (editor): back button 36 round, project name 15 semibold with "length · format · save state" under it, Export 36 tall capsule in `accent-strong`.
- **Preview area**: the video's own frame blurred and dimmed fills the area behind the video (ambient blur); the video sits centred with radius 8. The top bar floats on it.
- **Playback row**: time pill on the left, a white 44 play button in the middle, undo and redo pill on the right. The pills are glass capsules.
- **Timeline**: `well` background, the playhead fixed in the middle of the screen, tracks from top: captions, overlays, video, sound, then empty "Add sound" and "Add text" lanes with a dashed border. The Cover tile sits at the start of the video track and `+` at its end. A selected clip has a white border, 2 on top and bottom, 10 on the sides as trim handles.
- **Tool dock**: AI, Edit, Audio, Text, Captions, Effects, Overlay, Adjust; scrolls sideways. Nothing in it is highlighted until a tool is open.
- **Tool panel**: a tool from the dock opens its panel in the dock's place: title, optional detail in `muted`, and a white round check that closes it.
- **Item toolbar**: tapping a clip, a sound, an overlay or a cut swaps the dock for that item's toolbar, with a chevron to go back. The active tool is `accent`, Delete is `danger`. The tool's settings open as a panel above it.
- **Sheet**: libraries open as a sheet over the dimmed editor: grabber, title 17 semibold, round close button.
- **Segmented control**: `well` track 32 tall, the chosen segment `raised`.
- **Toggle**: 44 × 26, on is `ok`.
- **Tab bar** (outside the editor): floating capsule 60 tall, Projects, Reels, Style, Settings. The chosen tab is `accent` on an `accent` tinted capsule.
- **Error notice** (component `Error Notice`): every error uses it. A `panel` card 12 pt from the screen edges and 28 pt above the bottom, over a dimmed screen, radius 20. A `danger` icon in a tinted 36 circle, title 17 semibold, one or two sentences in `muted` that say what happened and what to do, and one full-width `accent-strong` button for the next step.
- **Offline note** (component `Offline Note`): a `well` row with a `wifi-off` icon and one sentence in `muted`, placed above the part that needs the internet. That part is dimmed to 35 % and does not respond. There is no separate offline screen.

## Screens

| # | Screen | What it is | How the user gets there |
|---|---|---|---|
| 01 | Get Set Up | First launch: download the captions model (small with exact word timing by default, with its size and progress) and the face models, sign in for AI, try the sample video | First start, Settings |
| 02 | Home | All projects, New project, Make reels from a long video | Projects tab |
| 03 | New Project | Pick videos and photos, format, optional first cut by AI | New project |
| 04 | Empty Project | Editor with nothing in it yet | Create without media |
| 05 | Your Style | The rules the AI follows, and suggestions learned from the user's edits | Style tab |
| 06 | Settings | Account, AI, models on the phone with their size, export defaults | Settings tab |
| 07 | Editor | The main editor | Open a project |
| 08 | Editor Landscape | A 16:9 project in the editor | Open a 16:9 project |
| 09 | Editor Phone Landscape | The editor with the phone held sideways: tools on the left, AI on the right | Rotate the phone |
| 10 | Editor AI Chat | The AI panel while it edits: steps, progress, AI is editing with Stop | AI in the dock |
| 11 | AI Agent Picker | Choose ChatGPT on the phone, or Nuzky on the computer with its Claude Code or Codex | The model name in the AI panel |
| 12 | Edit Panel | Edit with nothing selected: Transcript, Format, Split here, Remove pauses, Auto zoom, Select clips | Edit in the dock |
| 13 | Transcript Edit | Edit by words: select words, Cut, Caption, remove pauses | Transcript in the Edit panel |
| 14 | Editor Clip Edit | A video clip selected, Speed open | Tap a video clip |
| 15 | Audio Clip Edit | A sound selected, Volume open, beats on the clip | Tap a sound |
| 16 | Overlay Edit | Picture over the video, selected in the preview and on its track | Tap an overlay |
| 17 | Transitions | A cut selected, choose its transition | Tap the square on a cut |
| 18 | Filters And Adjust | Filters on the real frame, intensity, Adjust | Adjust in the dock |
| 19 | Ratio And Reframe | Format, with Reframe following the face | Format in the Edit panel |
| 20 | Add Media | Add from Photos, Files or Record; Add, Overlay, Replace | `+` in the timeline |
| 21 | Sound Library | In project, Music, Sound effects, with licences | Audio in the dock |
| 23 | Text And Stickers | Text presets, stickers, emoji | Text in the dock |
| 24 | Text Edit | Text selected, keyboard up, font list | Tap a text |
| 25 | Editor Captions | Caption styles and options, the captions model in use | Captions in the dock |
| 26 | Cover Editor | 9:16 cover or YouTube thumbnail | The Cover tile |
| 27 | Export | Resolution, frame rate, size, progress with Cancel | Export |
| 28 | Export Done | Saved to Photos, post to TikTok, Instagram, Shorts | After export |
| 29 | Reels Pick Video | A long video, analysis progress, reel settings | Make reels from a long video |
| 30 | Reels Moments | Moments the AI found, choose which become reels | After analysis |
| 31 | Reels Review | Swipe through the reels, trim, export | Make reels |
| 36 | Captions Model | Base 141 MB, small 465 MB (default), large 547 MB; exact word timing adds 356 MB (on by default); download progress | Captions model in Settings, Change in Get Set Up or Captions |
| 37 | Mobile Data Warning | The one warning before a model downloads over mobile data: Wait for Wi-Fi or Download now | Starting a model download without Wi-Fi |
| 38 | Editor Captions Getting Model | Captions opened before the model is on the phone: size, progress, Change, Cancel | Captions in the dock without the model |
| 39 | Export Failed | Export failed or iOS stopped it: Try again | Export |
| 40 | Missing Source File | A video in the project was moved or deleted: Find video | Opening the project |
| 41 | Not Enough Space | The export needs more space than the phone has, with both numbers: Try again | Export |
| 42 | No Photos Access | Nuzky has no access to Photos: Open Settings | Photos in Add media |
| 43 | Model Download Failed | A model download failed or stopped, with how far it got: Try again continues it | A model download |
| 44 | Editor AI Chat Offline | AI chat dimmed with an offline note; the editor keeps working | AI in the dock without internet |
| 45 | Sound Library Offline | Built-in sounds work; Openverse and Freesound results dimmed | Audio in the dock without internet |
| 46 | Settings Offline | AI for editing and model downloads dimmed | Settings tab without internet |

## iOS and Android

There is no 22: the mobile app cannot download video from YouTube. Sharing to YouTube Shorts and the YouTube thumbnail in the cover editor stay.

Without internet the preview, editing, export and captions (once the model is on the phone) work. AI chat, model downloads and the online sound search do not.

Screens 01 to 31 and 36 to 46 are the Android app, and the iOS app except for what Liquid Glass changes. Screens 32 to 35 and 47 show those changes on iOS 26 and later:

| # | Screen | Change on iOS |
|---|---|---|
| 32 | Editor Liquid Glass | The tool dock is a floating glass capsule 12 pt from the edges; the timeline runs underneath it to the bottom of the screen |
| 33 | Home Liquid Glass | Glass tab bar with a separate round glass search button beside it |
| 34 | Editor AI Chat Liquid Glass | The AI panel is a glass sheet inset 8 pt with radius 40; the video stays visible above it |
| 35 | Editor Clip Edit Liquid Glass | The item toolbar and the tool panel float as glass over the timeline |
| 47 | Mobile Data Warning Liquid Glass | The warning is a glass alert with capsule buttons |

Apply the same rule to every other screen on iOS: bars, toolbars, panels and sheets float as glass over content that runs underneath, and Export and other prominent buttons are glass tinted `accent-strong`. Use the system's Liquid Glass material, not a copy of it. The design imitates it with a blur, a light rim and a top highlight only because the design tool cannot draw refraction. On Android and on iOS before 26 the panels stay solid, as in 01 to 31 and 36 to 46. The error notice is a short overlay, so on iOS 26 it floats as glass too.

## Not designed yet

Decide these with the maintainer before building them, do not invent them: tablets.
