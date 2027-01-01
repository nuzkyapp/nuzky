# Nuzky design system

This file is the law for how Nuzky looks. [docs/INTERACTION.md](docs/INTERACTION.md) is the law for how it behaves.

It holds only rules that apply across screens and traps the code does not show. The size, colour and states of one element live in the code: `src/index.css`, `src/components/ui.tsx` and the component itself. Change this file when a general rule changes, not with every visual change. A reason that concerns one place is a short comment at that place.

The phone app in `mobile/` uses the same colours and names. Where its look differs, [mobile/README.md](mobile/README.md) decides.

## What Nuzky should feel like

Someone who edits in CapCut opens Nuzky and finds everything where they expect it. Then it feels calmer and more finished, as if Apple had made it: quiet graphite, crisp type, precise edges, nothing loud.

- **The video is the brightest and most colourful thing on screen.** The interface around it is graphite, and colour in it always means something.
- **CapCut's layout.** Library with its rail on the left, preview in the middle with the transport under it, inspector on the right, timeline across the bottom, Export at the top right. Things do not move between versions, because people and AI agents rely on where they are.
- **Two layers.** Solid panes hold the content. Floating capsules and short-lived overlays sit above them, and only they look like glass.
- **Restraint.** One prominent blue action per view, two at most. Hierarchy comes from size, weight and space, not from badges or colour.
- **Precision.** Edges line up, spacing follows a 4 px grid, inner corners are concentric with their container.
- **Smooth on a weak PC.** Effects have a budget, see Performance.
- **The same on every platform.** Everything is CSS in the webview with bundled fonts, never native vibrancy or system fonts.

Never:

- a light theme or a theme switch
- glow, except the light around the video in the full screen preview
- emoji in labels or as icons; icons are lucide
- walls of badges, or uppercase eyebrows over sections
- decorative gradients or illustrations, except in setup
- a box inside a box
- blur on repeated items or over playing video

## Working on the UI

- Build from the shared components in `src/components/ui.tsx` and the materials in `src/index.css`. Extend them, do not copy them.
- Finish every state: hover, pressed, focus, disabled, locked while the AI edits, empty, loading and error.
- Compute the contrast of a new colour pair: 4.5:1 for text up to 17 px, 3:1 for icons and larger text.
- Look at the change in the real app with `scripts/repro.py`, at 1440 × 900 and at 1024 × 640. The second is the smallest layout there is: a smaller window on Windows draws the whole page smaller.
- When a change touches playback, the timeline, dragging or anything repeated per clip, measure frame times before and after and give the numbers.
- After a larger change, have an independent reviewer critique screenshots of the real app against this file.
- For questions of convention, follow Apple's Human Interface Guidelines for a desktop app.

## Materials

The classes are in `src/index.css`.

| Class | Use |
|---|---|
| `pane` | The solid panes: library, inspector, timeline, AI panel |
| `bar` | Floating capsules, such as the transport. They look like glass but never blur |
| `overlay` | Short-lived layers: menus, popovers, toasts, tooltips |
| `overlay overlay-solid` | Dialogs, and popovers whose controls lie over other text. Opaque, so nothing shows through a field |
| `overlay overlay-thick` | An overlay that is mostly text over the video, such as the palette |
| `seg-track`, `seg-on` | Segmented controls and tabs |
| `btn-prominent` | The one main action of a view |
| `scroll-shown` | A pane's scrolling content. Its scroll thumb stays visible while there is more below |

A video frame is black with square corners and a 1 px hairline, wherever it is shown. Cards and tiles are rounded.

## Performance

- `backdrop-filter` belongs only to `overlay`, and `overlay` drops it while the video plays. Never put a blur over the preview or over a moving timeline.
- Repeated items (clips, cut markers, media tiles, transcript words) get no blur, filter or large shadow.
- They get no inset shadow on rounded corners either, not even a 1 px ring. WebKit gives each one a shadow layer of its own, and every clip pays for it on every frame of a zoom. Draw the ring with a `border`.
- No `transition: all`. Animate colour, opacity and transform. Width may animate only on a box placed absolutely, because that lays out nothing else.
- The timeline draws only the clips near the view. Code that needs any other clip asks the project, not the page.
- Nothing repaints on every frame unless it has to.

## Platform notes

- **Preview frame**: a blurred `box-shadow` on it left the canvas black in WebKitGTK, and rounded corners would mask the canvas on every frame.
- **Entry animations** use `@keyframes`. `@starting-style` left the dialog scrim transparent in WebKitGTK.
- **Colour fields**: WebKitGTK draws `<input type="color">` like a switch. Use `ColorInput`, which draws its own swatch.
- **Text width**: WebKitGTK sets Inter a little wider than Chromium. Leave slack in tight rows.
- **Transparency**: `prefers-reduced-transparency` does not exist in WebKitGTK. `prefers-contrast: more` makes overlays opaque instead.
- **Rounded outlines**, which draw the panes' hairline, need WebKitGTK 2.40 or Chromium 94.
- **Tailwind 4** orders utilities of one property by value, so `h-6` cannot shrink a component whose base height is also a utility. Shared components keep their base shape in `@layer components`.

## Colour tokens

The values are in `src/index.css`.

| Token | Use |
|---|---|
| `bg` | The window and the gaps between panes |
| `stage` | Around the video |
| `panel` | Panes |
| `well` | A step below a pane: the timeline and the sidebar of Settings |
| `raised` | A step above a pane: cards and icon tiles |
| `line` | Borders and separators. Inside panes prefer white 7 % |
| `fg` | Primary text, and the selection box in the preview |
| `secondary` | Text a step under `fg` |
| `muted` | Labels, icons and small text that informs |
| `tertiary` | Values and details beside text in the palette, the AI panel and Tools |
| `faint`, `subtle` | Disabled text and resting decoration. Too weak for information |
| `accent` | Selection, focus, slider fill, "on", links and text actions |
| `accent-light` | An icon on an `accent` tint |
| `accent-strong` | The fill of prominent buttons, switches and checkboxes, under white |
| `ok` | Success |
| `warn`, `warn-fg` | Warnings and snap guides; the text of a warning notice |
| `danger` | Errors, destructive actions and a recording in progress |
| `playhead` | The timeline's playhead |
| `avatar` | The account's circle under its initial |
| `clip-*` | The kinds of clips on the timeline |

- Never put white text on `accent`, it is only 3:1. Text on `accent` is black, and buttons use `accent-strong`.
- `accent` text on a selected or tinted row falls under 4.5:1. Use `fg` there.
- `accent` means selected or on. A hidden, muted or locked state swaps its icon and uses `fg` on `raised`.
- Colour never carries a meaning alone. Add an icon, a word or a dash.
- Marks over footage are light with a dark edge, so they show on any picture.

## Type

- Inter for the interface. Geist Mono, through the `timecode` class, for timecodes and lengths on the timeline.
- Every number that changes is tabular. A negative value has a true minus sign.
- Body text is 13 px. Text that informs is at least 11 px; only marks on clips and other tiny labels go to 10 px, semibold.
- No light weights. Titles are in sentence case.

## Rules for every screen

**Actions**

- The prominent button is the next step. One that replaces existing work, such as Regenerate captions, is secondary.
- A label ends with "…" only when the button asks for more or opens another window.
- A setting that takes effect at once is a `Switch` at the right end of its row. A checkbox belongs to a form or waits for a button.
- The sparkle marks only what an AI does.
- Controls are 28 px or more, never under 20 px. On the page for a phone they are 44 px.

**Text**

- No helper text that repeats a label or what the control already shows. Write one short sentence, and only where it prevents a mistake.
- A long name ends with an ellipsis and shows whole in its tooltip. Times and numbers beside it are never cut.
- Every `title` becomes Nuzky's own tooltip, with a trailing shortcut drawn as a key. An icon button always has one.
- A folded section says what is set in it.

**Nothing jumps**

- Text that changes during work keeps its width, so nothing beside it moves.
- Loading, a missing model and an error take the place of the result.
- Stop takes the place of the button that started the work.
- The main action of a scrolling panel sits in a footer that stays in view. Call `useToastsAbove` for it, or toasts cover it.
- In a narrow pane, words give way to icons first. Then hide only what a key or the palette still reaches.

**Over the preview**

- Instructions and progress go into the status chip at the edge, not over the picture.
- When someone picks an area, what is kept is the brightest part and the rest is darkened.
- Something proposed but not made yet is dashed, never solid.
- A drop target turns solid `accent`, or `danger` when the media does not fit.

**Overlays**

- A menu's current item has an `accent` check. Its shortcut is drawn as key caps.
- A dialog's buttons are capsules at the bottom right.
- A question, warning or failure sits between a dialog's scrolling form and its footer, so it stays in view.
- An empty state is one centred block of icon, title and line, without a frame. Media filters with no matches offer Clear filters there.
- Media filter chips and date buttons tint `accent` only when chosen; the sort button stays untinted and carries the current order's label. Date filters and date order read when a file was recorded or created, else when it was added; equal dates sort by name.
- The job status capsule keeps its one-click Stop beside the status and opens a popover under its right edge listing every running task with its phase, percentage, progress and Stop (or Show), then Up next with up to 50 waiting preview copies and "+N more" beyond; Esc closes it and returns focus to the status, and clicking outside or moving focus closes it.

**Teams**

- A square mark with an initial is a team, a circle is a person.
- In a video of a team, the team's things come first under its mark and name, the person's own wait folded behind Show, and Nuzky's own come last. Every tool a panel has without a team stays.
- Someone in no team sees nothing of teams but New team in Settings › Account.
- What a change does to everyone in the team is said before it happens, by the team's name: "Accept for the team", "Add to Alpine Co.".

**Other people's work**

- A service or an AI agent shows its own mark, never a stand-in icon. Without a mark in `src/components`, show only its name.
- Sign-in uses the provider's approved button. Do not restyle it.
- Text from a plugin's author is kept apart from Nuzky's own, so it never reads as Nuzky's promise.
- Emoji are fine as content of the video.

## States

- **Focus** is an `accent` outline on every focusable element. Never remove it without a replacement.
- **Disabled** controls dim and say why in their `title`. Buttons, menu items and tiles stay focusable (`aria-disabled`) and show the reason beside them on keyboard focus. The reason itself is never dimmed.
- **AI lock**: every control that edits the project takes `useLockReason` and `lockedProps`. Values stay readable. Stop and Nuzky's own settings keep working. A view that hides the timeline's tools shows `AiRunCapsule` itself, so Stop stays in reach.
- **Errors** have a `danger` icon and text, and the next step as an action beside them.
- **Work in progress** shows its phase, percentage and Stop. At 0 % the bar is indeterminate.
- **Toasts**: news closes by itself. Errors, warnings and what needs a next step stay until dismissed.

## Motion

- The app is still. Hover may change a colour, never a size or a place.
- Only preset tiles play on hover or focus, because the motion is what is being chosen. At rest they show the moment that sets them apart.
- Menus, dialogs and toasts fade in and out (`menu-in`, `dialog-in` and `toast-in` in `src/index.css`, `data-exit` in `src/lib/exit.ts`). The app never waits for a fade.
- The agent's pointer moves as a hand does, because it shows what the agent is doing.
- What slides eases on `cubic-bezier(0.32, 0.72, 0, 1)`.
- Setup and the intro may move more, one thing after another, and a key or a press skips to the end.
- `prefers-reduced-motion` turns CSS motion off in one place. Motion started from JavaScript has to check `reducedMotion` (`src/lib/tiles.ts`) itself.

## App icon

Satin titanium scissors, slightly open, on a near-black body lit from the top: a precision tool. No colour, no text, no picture of the interface. It sits in macOS's rounded square with its margin and soft shadow, so the same picture works in the Dock, on Linux and on Windows.

The master is `assets/icon.png`. Run `npx tauri icon assets/icon.png`, then delete the `android` and `ios` folders it adds to `src-tauri/icons`.
