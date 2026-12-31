# Studio Cut redesign: handoff

Studio Cut is the approved direction for Nuzky's editor: CapCut's layout finished like an Apple pro app, with the video as the brightest thing on screen and every feature in one place you can see. These are static mockups, not an implementation. Facts about today's app were checked against `origin/main` at `4e4135db` (0.1.19-alpha).

## What wins

`DESIGN.md` and `docs/INTERACTION.md` stay the law for everything the mockups do not deliberately change. The mockups' colours and sizes are close to the tokens but not exact, so build with the tokens (see [Mockup values and tokens](#mockup-values-and-tokens)). A change of behaviour below goes into `docs/INTERACTION.md` in the same pull request that builds it, and a change of a general visual rule into `DESIGN.md`.

## Screens

| File | What it shows |
|---|---|
| `00-feature-map.png` | Every feature, where it is today, and its one home in Studio Cut. Start here. |
| `05-editor.png` | The editor at 1440 × 900 with a title selected. |
| `06-ai-14-inch.png` | MacBook Pro 14" window (1512 × 945) with the AI docked and an agent mid-run: the rail, the lock and live changes. |
| `07-ai-smallest-window.png` | The smallest window, 1024 × 640, with the AI and the inspector sharing one column. |
| `08-home.png` | Home with its sidebar: collections, CapCut drafts, Get set up, Settings, an update and the account. |
| `09-new-project.png` | A new, empty project. |
| `10-export-settings.png` | The Export dialog, with the warning when the file already exists. |
| `11-export-running-done.png` | An export running as a job in the top bar, and the finished export. |
| `12-video-clip-inspector.png` | The inspector for a selected video clip. |
| `13-tools-and-ai-finished.png` | Tools opened from the rail, the agent's run finished with Undo, and Video · Reels · Cover beside Export. |
| `14-command-palette.png` | ⌘K finding a tool, animations for the selected clip, a transition and timeline commands, and handing the rest to the AI. |
| `15-settings-account.png` | Settings › Account: signed in, what syncs, Sync now. |

## Decided

1. **No wordmark in the top bar.** The app has none today. Do not add one.
2. **The library tabs become a vertical rail** with all eight tabs (Media, Audio, Text, Captions, Transcript, Transitions, Filters, Plugins). When the AI panel is docked as a column, the library folds into the rail, and a tab opens the library over the preview. Today a column docks only where the editor keeps a 360 px library, a 300 px inspector and a 340 px preview (`EDITOR_MIN` in `src/lib/dock.ts`), so a 300 px column needs a window of at least 1330 px. With a 58 px rail instead of the library, it fits from about 1022 px.
3. **The AI stays visible.** The top bar's AI button shows when the panel is open. On a 14" MacBook: rail, preview, inspector and the AI column at full height beside the timeline. In the smallest window, the AI and the inspector share the right column through a "Claude | Inspector" switch, and a dot on Inspector means something is selected.
4. **While an agent edits**, the timeline tools dim, a capsule "Claude is editing" with Stop sits in the timeline toolbar, the inspector dims, and the change being made is outlined on the timeline (the dashed whoosh in screen 06).
5. **Snap is a toggle button** (magnet and label, `accent` 18 % with an `accent` outline when on), never a switch. `Timeline.tsx` already uses an active IconButton; keep it that way.

## Waiting for the maintainer

Do not build these until the maintainer says yes. The feature map depends on the first two.

- **Tools** as a rail item that gathers the one-click edits of the whole video: Clean up speech, Captions, Suggest zooms, Cut to beat, Reframe for vertical, Recap. Each shows its state (done, running with a percentage and Stop, needs a model). Today they appear only in the inspector while nothing is selected, inside Transcript, or inside the ratio menu.
- **Video · Reels · Cover** as a switch beside Export, replacing today's entries (Reels from Home › New… or a button in Transcript; Cover from the project inspector or the Export dialog).
- **⌘K for actions.** Today Ctrl+K opens the projects launcher and Settings has its own search. The proposal is one palette for projects, features and settings, with "Ask Claude" as the last row. One keyboard preset in `src/lib/keys.ts` already uses Ctrl+K for Split, so the palette's key must respect the chosen preset.

## One home for every feature

- **Rail**: add something to the video.
- **Inspector**: change what is selected; with nothing selected, the project.
- **Tools**: one click on the whole video.
- **Top bar**: what you deliver (Video, Reels, Cover), then Export.
- **AI and ⌘K**: reach every feature by asking or typing its name.

A new feature picks one of these homes before it gets any UI, and appears in ⌘K and in the agent guide (`skills/nuzky-edit/SKILL.md`) in the same pull request. If it fits none of them, change the homes first.

## Known gaps in the mockups

- Screens 05, 09, 10, 11 and 12 still show the old row of five library tabs. Build them with the rail.
- The mockups' top bar lacks the Settings gear (Ctrl+,) and the recording indicator that `origin/main` has. Keep both.
- The inspector in 05 and 12 groups rows in boxes. `DESIGN.md` forbids a box inside a box. Follow `DESIGN.md`.
- Settings is drawn only for Account (15). The other panes (General, AI, Models, Sounds & YouTube, Plugins, Keyboard, Storage, Privacy) exist today; restyle them in the same language.
- Names, e-mail addresses, counts and times are sample content.

## Mockup values and tokens

| In the mockups | Use |
|---|---|
| `#060607` window | `bg` |
| `#000000` around the video | `stage` |
| `#151517` panes | `panel` `#18181b` |
| `#111113` timeline | `well` |
| `#1F1F22`, `#26262A` cards and bubbles | `raised` `#2c2c30` |
| `#0A84FF` Export and other filled buttons | `accent-strong` `#0071e3` |
| `#2997FF` selection, sliders, running state | `accent` |
| `#30D158` done | `ok` |
| `#F2F2F5`, `#A1A1A9` text | `fg`, `muted` |
| `#8E8E96` small secondary text | `muted` (never `subtle` for information) |
| `#17243C` video clips, `#2B3448` titles, `#12302A` music | `clip-video`, `clip-title`, `clip-audio` |

## Verifying the implementation

Check every changed screen with `scripts/repro.py` at 1440 × 900 and at 1024 × 640, and also at 1512 × 945 for the AI column on a 14" MacBook. Cover the empty, disabled, locked (agent editing) and error states, a keyboard path through the rail and the library opened from it, and the lock reasons on every new control (`useLockReason`, `lockedProps`).
