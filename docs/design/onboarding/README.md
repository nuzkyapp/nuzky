# Onboarding: setup and intro, on the computer and the phone

The design of what a new user sees first. Nothing here is built yet. It has two parts:

1. **Setup**: one snowboard take fills the window and the user cuts it. The picture parts at every cut and one question stands in the gap: which editor they come from, their keys, AI, the account, what Nuzky may send. The answers become the clips on the strip below.
2. **Intro**: the editor opens on the user's own video. Nuzky draws the next edit on the timeline as a dashed ghost, and the user makes it real. The editor starts almost empty, and each pane arrives at its final place when it is needed.

Both can be skipped at any moment, and both work without AI.

## Files

| Path | What it is |
|---|---|
| `screens/` | Every screen at 2x. Desktop is 1440 × 900, the small window 1024 × 640, the phone 390 × 844 pt |
| `onboarding.pen` | The source, plain JSON. Each picture is a top-level frame with the name in the tables below. Read colours, sizes, padding, radii and copy from it and do not measure the pictures |
| `assets/` | The snowboarder's six poses, the mountains, the scissors, and sample footage |
| `scripts/` | What draws the take, the strip and the timelines in the `.pen`. Read them for the geometry; do not ship them |
| `shaders/` | The keycap's material and the paper cut on the phone. Reference for the look; the app may draw both another way |

`sample-person-*` and `sample-photo-*` stand for the user's own media and must not ship. All pictures were generated with AI, except `icon.png`. Names, file names, numbers and projects are sample content.

Colours are the `m-*` variables, with the values of the tokens in `DESIGN.md` when the design was drawn. Where the two differ now, `DESIGN.md` wins.

## Before you start

The design was drawn on an older version of Nuzky, then compared with `main` at `5f186ee70`. Extend what the app has. Do not build a second one beside it.

| Need | Already in the app |
|---|---|
| Keys of other editors | `src/lib/keys.ts` (`PRESETS`), `src/lib/keysQuestion.ts`, `KeysQuestionDialog.tsx`, Settings › Keyboard |
| Connect an AI | Get set up's Connect your AI (`src/components/setup/`), `mobile/app/ai-agents.tsx`, `ai-key.tsx`, `ai-consent.tsx` |
| Account | Settings › Account, `mobile/app/sign-in.tsx` |
| What Nuzky may send | `ImproveDialog.tsx`, `src/lib/telemetry.ts`, `mobile/app/improve.tsx` |
| Captions model and language | Get set up's Captions model, `mobile/app/captions-model.tsx`, `mobile/src/models.ts` |
| CapCut drafts | The home screen's CapCut drafts |
| Silences in a sound | `silences_cancellable` in `crates/analysis/src/audio.rs` |
| Finished-video steps | Project status (`src/lib/projectStatus.ts`), used by G6 and G8 |
| First launch on the phone | `mobile/app/setup.tsx` and the `setUp` setting |

### Where the pictures are not the truth

- **Shortcuts** come from `src/lib/keys.ts`. O3 shows a simplified set: in CapCut's set, for example, Full screen is `Ctrl+Shift+F`, not `F`. Light up exactly the keys the chosen set has, and draw `Ctrl` instead of `⌘` outside macOS (W1).
- **AI providers** are the ones the app supports on that device, now also Gemini and OpenCode on the computer, and Claude or OpenRouter with the user's own key on the phone. MO4's "Nuzky on your computer" does not exist; leave it out. "Just me" is always the last row and is as easy to choose as the others.
- **Sign-in buttons** follow what the account server offers. The app leaves Google out while Sign in with Apple is not offered; keep that.
- **Model sizes** come from the model that is really downloading. 465 MB is an example.
- **CapCut drafts**: the switch in O2 shows only when drafts were found, with their real number. It opens each as a new project the way the home screen does, and the drafts in CapCut stay as they are.
- **Android and iOS before 26** have solid bars instead of glass, as in the rest of the app.

### Rules this design changes

These parts of `docs/INTERACTION.md` and `DESIGN.md` say otherwise today. Change them in the same pull request as the code.

| Today | With this design |
|---|---|
| The first launch opens nothing over the home screen | Setup opens once, on a new profile only |
| The keys question comes with the first project | O2 and O3 ask it. After setup it never asks by itself |
| What Nuzky may send is asked at the second launch | O6 and MO6 ask it. After an answer it never asks by itself |
| Nothing asks for the account | O5 and MO3 offer it once, with Not now |
| `DESIGN.md`: no decorative illustrations | The take in setup is the one exception. The editor stays graphite |

Somebody who skips setup before O6 is asked what Nuzky may send at the second launch, as today. A profile that used Nuzky before sees neither part by itself.

## Setup on the computer

| Screen | Picture | What happens |
|---|---|---|
| O1 | `setup-desktop/o1-one-take.jpg` | The whole take, uncut. `S`, or a click on the key, makes the first cut |
| O2 | `o2-which-editor-do-you-come-from.jpg` | Choosing an editor puts its keys in place |
| O3 | `o3-your-keys.jpg` | The keyboard with the keys that do something lit. Clicking one waits for new keys |
| O3b | `o3b-that-key-is-taken.jpg` | The keys belong to another action. Same behaviour as Settings › Keyboard |
| O4 | `o4-connect-your-ai.jpg` | An AI is connected |
| O4b | `o4b-just-me-no-ai.jpg` | Just me is chosen |
| O4c | `o4c-no-ai-installed.jpg` | No agent on this computer. Just me is chosen from the start |
| O5 | `o5-sign-in.jpg` | The optional account: what syncs and what stays |
| O5b | `o5b-finish-in-your-browser.jpg` | Waiting for the browser. It moves on by itself |
| O6 | `o6-help-improve-nuzky.jpg` | What Nuzky may send |
| O7 | `o7-nice-cut.jpg` | All the pieces closed up, with the answers on the strip |

**The cut.** The take is 1440 × 760 units, scaled to the height of the stage. The cuts are at x = 220, 460, 720, 980 and 1220, between the six riders. At each step the left piece ends at the cut and the right piece starts at it, so the picture is never covered, only moved apart. The strip below has the same cuts, and its playhead stands under the gap.

**Motion.** Continue closes the gap, the playhead runs to the next cut, and the picture parts there. Aim for about 500 ms in all, `cubic-bezier(0.32, 0.72, 0, 1)`, on transforms only. A click or key meanwhile goes straight to the end of the motion. With reduced motion the next screen fades in.

**Strip.** Each answered question names its clip (CapCut keys, Split on ⌘B, Claude Code or Just me, Signed in or No account, Shares problems or Shares nothing). Clicking a finished clip goes back to its question with the answer kept.

**O6.** Both switches are off at first. The picture shows Problems and usage after the user turned it on. The main button says what the switches say and is disabled, with the reason, while both are off. Don't share has the same size and turns both off. The report shown is the example from `ImproveDialog.tsx`.

**O7.** Open a video starts the intro. "No video? Fix a jump" opens G7.

## Setup on the phone

| Screen | Picture | What happens |
|---|---|---|
| MO1 | `setup-phone/mo1-slide-to-cut.jpg` | The take is a drop, cut from side to side. A swipe anywhere across the picture works |
| MO2 | `mo2-cutting.jpg` | The scissors follow the finger and the paper opens behind them. Let go before the middle and it closes; after the middle it finishes by itself |
| MO3 | `mo3-sign-in.jpg` | The optional account |
| MO4 | `mo4-connect-your-ai.jpg` | The AI, or Just me |
| MO5 | `mo5-how-your-fingers-edit.jpg` | A real piece of timeline to try: drag, trim, pinch. Each is ticked once done; Continue works at any time |
| MO6 | `mo6-help-improve-nuzky.jpg` | What Nuzky may send, with the same rules as O6 |
| MO7 | `mo7-nice-cut.jpg` | The answers on the pieces. Pick a video opens MG1, Later goes home |

The drop is 390 × 844 units, with cuts at y = 222, 368, 510 and 632. `shaders/scissor-cut.glsl` has the shape of the opening paper. A screen reader gets a normal button, Make the first cut.

## Intro on the computer

| Screen | Picture | What happens |
|---|---|---|
| G1 | `intro-desktop/g1-your-own-video.jpg` | Drop or open a video, or send one from the phone. The picture shows a file being dragged; before that the outline is quiet |
| G1b | `g1b-opening-your-video.jpg` | Nuzky listens for silence and ghosts appear as it finds them. The spoken language is chosen here |
| G2 | `g2-the-next-cut-is-already-drawn.jpg` | The playhead waits at the first silence. Split makes the cut |
| G2b | `g2b-no-pauses-found.jpg` | No silence: the user splits where they like, and the intro goes on to captions |
| G3 | `g3-close-the-gap.jpg` | After the split the playhead moves to the end of the silence. Trim left removes it |
| G4 | `g4-hand-the-rest-to-ai.jpg` | With AI: the panel arrives with the request already written. `Enter` sends it |
| G4c | `g4c-ai-at-work.jpg` | The AI edits, the tools are locked, Stop is in the panel |
| G4a | `g4a-without-ai-cut-the-rest-yourself.jpg` | Without AI: `Enter` cuts all the ghosts as one undo step |
| G4b | `g4b-without-ai-one-pause-kept.jpg` | A click on a ghost keeps that pause; another click marks it again |
| G5 | `g5-your-words-waiting.jpg` | Captions wait as ghosts. Choosing a style makes them real |
| G5a | `g5a-without-ai-captions.jpg` | The same without the AI panel |
| G5c | `g5c-captions-still-on-their-way.jpg` | The speech model is still downloading. The style can be chosen already, and Continue without waiting goes to G6 |
| G6 | `g6-the-whole-editor.jpg` | Every pane is there. What is done and what is left comes from Project status |
| G7 | `g7-no-video-yet.jpg` | No video: put the shots of the jump in order |
| G7b | `g7b-the-jump-is-fixed.jpg` | In order, the jump plays through |
| G8 | `g8-skipped-with-esc.jpg` | What the editor looks like after Skip |

G4 and G4c show Claude Code; the name is the agent the user connected.

## Intro on the phone

| Screen | Picture | What happens |
|---|---|---|
| MG1 | `intro-phone/mg1-pick-a-video-of-you-talking.jpg` | The user's videos, newest first. Dim the ones without speech only if that is known without a wait |
| MG1b | `mg1b-record-yourself-instead.jpg` | No video: record a few seconds. The text to read makes a pause by itself |
| MG1c | `mg1c-opening-your-video.jpg` | Listening for silence, with the spoken language |
| MG2 | `mg2-the-next-cut-is-already-drawn.jpg` | The dock is one button, Split |
| MG2b | `mg2b-no-pauses-found.jpg` | No silence |
| MG3 | `mg3-hand-the-rest-to-ai.jpg` | With AI. The dock has grown by Delete and AI |
| MG3c | `mg3c-ai-at-work.jpg` | The AI edits |
| MG3a | `mg3a-without-ai-tap-a-pause-to-keep-it.jpg` | Without AI. The video is folded like text: every line ends where the user stops talking |
| MG3b | `mg3b-without-ai-one-pause-kept.jpg` | One pause kept |
| MG4 | `mg4-your-words-waiting.jpg` | Captions wait as ghosts |
| MG4a | `mg4a-without-ai-captions.jpg` | The same without AI in the dock |
| MG4b | `mg4b-captions-still-on-their-way.jpg` | The speech model is downloading |
| MG5 | `mg5-the-whole-editor.jpg` | The full dock and Export |
| MG6 | `mg6-skipped.jpg` | After Skip |

The phone has no picture for the step between MG2 and MG3: Split is done, the first silence is selected and Delete arrives in the dock to remove it. Build it from MG2 with two buttons in the dock.

In MG3a all lines have one scale, so that the longest line with its pause fills the width. With more lines than fit, the list scrolls between the preview and the button.

Recording needs the camera and microphone permissions, with their texts and store declarations. Refused, MG1b says how to allow them and leads back to MG1.

## Small window and Windows

`screens/small-window-and-windows/` has O2, O3, O4, O6, G2 and G5 at 1024 × 640 (S1 to S6), and O3 on Windows (W1). Everything between that size and 1440 × 900 keeps the same order and lets the picture give up width first.

## How it behaves

- **Skip** is in the same corner on every step, with `Esc` on the computer. It never asks "Are you sure?". An open menu or a key being changed takes `Esc` first.
- Skipping setup leaves unanswered questions at their defaults: Nuzky's keys, no AI, no account, nothing shared.
- Skipping the intro shows the full editor at once, without ghosts, and keeps every edit. Back to intro continues at the same step.
- Both remember the step over a restart. Settings › General starts each again.
- **Ghosts are only drawn.** They are not in the project, the export, thumbnails, undo or what an agent reads. Accepting one sends normal edits through `ProjectSession`, one undo step per move.
- A ghost covers exactly what will be cut, with the margins Remove pauses keeps, so no word is clipped. The numbers on ghosts, buttons and in the title are the real ones, and "five" follows the count.
- Finding silence reads the prepared sound and needs no transcript and no network. It runs as a job, never blocks the window, and shows the first ghosts before it is finished. G2 may start as soon as the first silence is known.
- Undo works in every step and brings the previous step back with it.
- An edit the intro did not ask for is fine. The ghosts are worked out again, and a step whose work is done is passed over.
- The captions model starts downloading once the language is known in G1b or MG1c, not in setup. The phone asks first over mobile data, as today. Offline, G5 says so and the intro goes on to G6.
- A failed AI turn shows its reason in the panel and offers the way without AI (G4a, MG3a).
- "Keep drawing the next move" in G6 is on after the intro and off after Skip. It draws silences and the empty song lane in new projects.
- The intro works on the original file and never changes it.
- Everything has a keyboard path and a screen reader label. A ghost reads as, for example, "Pause, 1.6 seconds at 0:11, will be cut".

## Still open

Ask the maintainer about these. Do not decide them alone.

1. **The sample video and today's tour.** The design replaces both, but nobody has said to delete them. Take them out of the first start and leave the files in place.
2. **The jump in G7** has only still pictures. It needs a real clip of about six seconds that the repository may ship, listed in a manifest as the other built-in media. Until then hide "No video? Fix a jump" and "No video yet? Fix this jump".
3. **The size of the app.** Make the take's pictures smaller before shipping and give the size they add.

## Order of work

Each part is useful on its own:

1. Ghosts on the timeline and the intro on the computer without AI: G1 to G3, G4a, G4b, G5a, G5c, G6, G8.
2. The intro with AI: G4, G4c, G5.
3. Setup on the computer, reusing the questions the app has.
4. The intro on the phone, then setup on the phone.
5. The jump, once there is a clip.

Put what both apps need (finding silences for ghosts, the state of the intro) in a shared crate, not in `src-tauri/`.

It is done when a new profile gets from the first launch to an exported video on both paths, with and without AI, on the computer and the phone; when Skip works on every screen without losing an edit; and when the desktop screens hold at 1024 × 640.
