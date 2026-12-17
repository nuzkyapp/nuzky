# Nuzky for iPhone and Android

Nuzky's own engine on the phone: the preview, editing, captions and export run on the phone, with no computer or server. The design is `docs/mobile/SPEC.md` and its screens on the `docs/mobile-design` branch; this app builds it screen by screen. It is not released anywhere yet.

The shell is Expo with `expo-router` and `@expo/ui`, so the tab bar, bars, the dock, panels and sheets are the system's Liquid Glass on iOS 26 and later, and solid elsewhere (see Shared parts). The engine is `crates/mobile`, a static library behind three C functions (`nz_call`, `nz_listen`, `nz_free`, in `modules/nuzky-engine/ios/nuzky.h`) that the Expo module `modules/nuzky-engine` calls. It opens projects through the same `ProjectSession` and `Host` as the desktop, so autosave, undo, crash recovery and the agents' tools are the desktop's, and the preview is the desktop's player (`crates/preview`), drawn into a native layer; JavaScript never touches pixels.

On iOS, plugins are compiled out (QuickJS does not build there), and the app starts no MCP server, command-line agents, yt-dlp, updates or Edit from your phone. FFmpeg for iOS is LGPL only, without x264 or x265; export encodes with VideoToolbox.

AI is Claude on the user's own Anthropic API key or ChatGPT on the user's plan. Claude runs in the engine as `crates/agent/src/anthropic.rs` (the Messages API with Nuzky's tools, Anthropic's web search and prompt caching); the key goes from the Claude sheet to the engine once, is checked against the model list and kept in the keychain (on Android, a file only the app reads, left out of backups). ChatGPT works as in the desktop's AI panel: `crates/mobile/src/ai.rs` signs in with `crates/chatgpt` and runs the turn in the engine with Nuzky's tools, minus plugins and YouTube. OpenAI's sign-in page opens inside the app (`SignIn` in `NuzkyEngineModule.swift`), so the engine's listener on 127.0.0.1 gets the redirect; the tokens stay in the iOS Keychain and never reach JavaScript.

The face and person models (Reframe in Format, AI picks and the person's mask in the cover editor) run with ONNX Runtime as on the desktop. Microsoft's build for iOS is a static library, so here it is linked into the engine instead of opened at run time: `scripts/fetch-onnxruntime.mjs ios` takes it from the same pinned package as the desktop's library, and `scripts/ios/build-engine.sh` puts it in `NuzkyEngine.xcframework` and its licence and notices in the app's `licenses/onnxruntime/`. The models download from the desktop's pinned sources (`crates/mobile/src/vision.rs`), each feature getting what it lacks before it runs.

iOS moves an app's folder when the app is updated or installed again. Projects name their media by full path, so the engine points a project at the current folder when it lists or opens it (`relocate` in `crates/mobile/src/work.rs`).

## How the editor behaves

The phone edits as the desktop does, through the same `EditCmd`s, each gesture or action one undo step, and blocked with its reason while the AI edits.

- Timeline: the main track opens in view above the dock and a selected clip's track scrolls into view above an open panel. A long press lifts a clip; dragging moves it in time, onto another track or a new one, and reorders the main track, snapping to cuts and the playhead with a tick. Select clips moves or deletes several at once.
- Preview: the selected clip moves with one finger and scales and turns with two, snapping to the centre and edges. With keyframes, a gesture edits the keyframe at the playhead or adds one there; Keyframes adds, removes and steps between them. Zoom punches in from the playhead to the end of the sentence, and lists the suggested zooms to choose from before they apply.
- Clip tools keep one order for every kind of clip (its own tools first, then Split, Delete left, Delete right, Duplicate, Delete); blue marks the open panel, a dot a setting that is on.
- Transcript: a long press on a word corrects it, in the captions that show it too; Remove retakes and pauses cuts both in one step. Captions set their words per caption, font, colours, outline, box and highlight, and one caption's words can be edited.
- Fonts: a project from the computer may use fonts the phone lacks. The text and caption font lists end with Add font, which takes an OTF or TTF file from Files into `fonts/` in the data folder; the engine draws it from then on, and a missing family is named above the list.
- Missing media: a project whose file is gone shows Media missing on its card and the missing clips in the editor, with Find video; Not now keeps editing, and export asks first.

## Home, New project and Reels

- Home: the project edited last is the Continue card, its first frame filling a 232 pt box with corners of 24 and a dark gradient under its name and "length · format · when". Make reels from a long video follows, then Recent with the number of projects and the others in three columns, each picture filling a 9:16 box with corners of 14 whatever the project's shape, with its length in a black chip. New project floats above the tab bar, 22 pt over it, and the cards scroll under it. Unlike a project card on the computer, the phone's crops the picture from its middle. The `…` button drawn beside Projects is left out until there is something to put behind it.
- New project: All, Videos, Photos and Favorites filter the library, which shows four squares to a row. Picked items carry their order, a 3 pt `accent` edge and a dark veil, and the panel under the grid lists them in that order with their total length (a photo counts 3 s, as the engine adds it) and count. Format offers 9:16, 16:9, 1:1 and Original. The panel is solid `panel` on every phone.
- Moments: each moment shows its reason, its start and length, and its score out of 100. The sort button lists them by time in the video or by score, best first, for as long as the screen is open. The strip of the whole video marks each moment from its start, at least 11 pt wide, and the line over Make reels counts the chosen ones, their total length and the finishes that are on.
- The phone sets the third line of a list row and the end labels of an overview strip, which repeat what the row or the strip already shows, in `subtle`, and the length chip on a moment's thumbnail in 10 pt semibold. Every number that changes uses tabular figures.

## Layout

- `app/`: the screens, one file per route. `(tabs)` holds Projects, Reels, Style, Settings and search; `editor`, `new`, `setup`, `captions-model`, the reels screens and `style-chat` are pushed over them.
- `src/reels.ts`, `src/style.ts`: Reels from a long video (transcribe, ChatGPT finds moments with `propose_reels`, the engine makes each reel a project beside the video) and Your style (`nuzky_mcp::style`, the EDIT.md agents read with `get_style`; an export teaches it as on the desktop).
- `src/engine.ts`: the calls into the engine and the store its events fill.
- `src/editor/`: the editor's parts. `state.ts` holds the open panel and the selected clip, `tools.tsx` the dock's tools and each selected item's tools, `panels/` their panels. A new tool is one entry there and one panel file.
- `src/theme.ts`, `src/Glass.tsx`, `src/ui.tsx`, `src/components/`: the tokens, the glass and the shared parts (buttons, the nav bar, the sheet header, rows, toggles, segmented controls, the error notice).

## Shared parts

The look is the cinematic mockups in `docs/design/cinematic/mobile/`; the frame "Nuzky mobile — kit" in `nuzky-cinematic.pen` holds the parts below. The tokens in `src/theme.ts` equal DESIGN.md's: `bg`, `stage`, `panel`, `well`, `raised`, `fg`, `muted`, `subtle`, `accent`, `accentStrong`, `ok`, `danger`, `warn` and the clip colours `video`, `image`, `sound`, `text` and `captions`. Two more are the phone's: `hairline` (white 8 %) divides rows inside a card, and `rim` (white 14 %) is the edge of glass and of a solid bar, panel or sheet. Text is Inter. Timecodes, ruler labels and measured values (a length, a count, a change such as "4.8 s → 3.2 s") are JetBrains Mono, whose figures line up by themselves: `type.timecode`, `type.ruler` and `type.measure`, and `timecode()` writes "00:06.12" or "00:42" as the desktop does.

- Glass (`Glass`): on iOS 26 and later the system's clear Liquid Glass tinted with `#26262a` at 60 %, so it reads as dark glass over the video and as `#1d1d1f` over `bg`, as drawn. On Android and on iOS before 26 it is solid `panel`. Either way a 1 pt `rim` lies inside its edge, and as glass always floats, it has a soft shadow (black 40 %, 8 pt down, 24 pt blur) unless a screen sets its own.
- Status bar: the system's, in white.
- Glass button (`GlassButton`): a 44 pt glass circle with a 22 pt `fg` icon, for Back, Close and the actions at the top of a screen; 56 pt with a 24 pt icon over a video.
- Primary button (`Button`): an `accentStrong` capsule 52 pt tall (48 for the floating New project) with an 18 pt icon and a 16 semibold white label, a white 19 % top edge and a soft `accentStrong` shadow (25 %, 6 pt down, 18 pt blur), the only coloured shadow in the app. Pressed, it darkens by 10 %. Disabled, it is a quiet white 8 % capsule with its label at half strength, as on the desktop. The secondary button is the same capsule in `raised` with an `fg` label.
- Tab bar: a glass capsule 62 pt tall, 16 pt from the sides, standing on the home indicator's safe area, with Projects, Reels, Style and Settings, and a round 62 pt glass search button 10 pt beside it. The tab shown is an `accent` icon and label on an `accent` 15 % capsule; the others are `fg`. Nuzky draws it on every platform, since the system's tab bar cannot colour the tab shown. Content runs under it, so each tab's screen leaves room below its last row. On Android it hides while the keyboard is up.
- Sheet header (`SheetHeader`): a grabber (36 × 5 pt, white 25 %), the title in 17 semibold at the left and a round 30 pt close button with a `muted` ×. In a system sheet the system's grabber takes the drawn one's place (`grabber={false}` keeps the room for it). System sheets are glass on iOS 26; elsewhere they are `panel` with 34 pt top corners and a `rim` along the top.
- Nav bar (`NavBar`): 52 pt tall, a glass button at each side and the title in 17 semibold in the middle, with an optional 12 medium `muted` line under it.
- Rows (`Group`, `Row`): a `panel` card with 20 pt corners and rows 52 pt tall, the label in 15 medium, divided by full-width 1 pt `hairline`s.
- Segmented control (`Segmented`): a `well` track with 3 pt padding and concentric corners; the chosen segment is a `raised` plate with a white 12 % rim and its label in `fg` semibold, the others `muted`.
- Toggle: 44 × 26 pt, on in `ok`; 51 × 31 pt where a screen sets a choice before it starts, as First cut by AI.
- A control that cannot act while the AI edits stays dimmed but pressable, and pressing it says why in the editor's notice (`reason` on `Button` and `GlassButton`).

## Build

On a Mac with Xcode, Rust's `aarch64-apple-ios` and `aarch64-apple-ios-sim` targets and Node:

```sh
bash scripts/ios/build-engine.sh        # FFmpeg for iOS on first run, then NuzkyEngine.xcframework
cd mobile && npm ci && npx expo prebuild -p ios && (cd ios && pod install)
cd ios && xcodebuild -workspace Nuzky.xcworkspace -scheme Nuzky -configuration Release \
  -destination 'platform=iOS Simulator,name=iPhone 17' ONLY_ACTIVE_ARCH=YES ARCHS=arm64 build
```

Run `pod install` again after `build-engine.sh` changes which slices the framework has. `ONLY=ios-arm64-simulator bash scripts/ios/build-engine.sh` builds only the simulator slice. A change in Rust needs the framework built again and the app linked again.

`bash scripts/ios/testflight.sh` builds the engine for iPhone only (a simulator build needs `build-engine.sh` again), builds the app with EAS on this Mac (`--local`, profile `production` in `eas.json`) and sends it to TestFlight. The internal group in App Store Connect has access to all builds, so each upload reaches its testers once Apple has processed it. EAS copies only `mobile/` with the built engine (`.easignore` at the root) and counts the build number itself. The signing certificate, the profile and the App Store Connect API key that submits are kept on EAS. Each build still offers to sign in to Apple, which can be declined while they are valid. The background GPU export needs Background GPU Access on the App ID, which EAS does not set and keeps as it is.

The engine for Android (arm64-v8a, Android 8.0 and later) builds on a Mac with the Android SDK, NDK 27.1.12297006 and its CMake 3.22.1, and Rust's `aarch64-linux-android` target: `bash scripts/android/build-engine.sh` builds FFmpeg with MediaCodec on first run, then writes `libnuzky.so`, `libc++_shared.so` and ONNX Runtime's library, from Microsoft's AAR in the same pinned package, to `modules/nuzky-engine/android/src/main/jniLibs/arm64-v8a/`. There, sign-ins and the Anthropic key are files only the app can read, in `secrets` in its data folder, which Android's backups leave out.

On Android the module is Kotlin (`modules/nuzky-engine/android`) with a small C bridge to the same three functions; the preview shows the engine's frames as on iOS, export encodes with MediaCodec, and ChatGPT's sign-in opens in a browser tab over Nuzky, which the engine's listener on 127.0.0.1 hears; Nuzky closes the tab when the sign-in ends, and closing it first cancels the sign-in. Android freezes an app the user is not in, so a foreground service (`WorkService.kt`) keeps Nuzky running during a sign-in and during an export, which goes on after the user leaves the app with its progress in a notification, and Export, Post it and Reels hand the file to other apps through a content URI. Build the engine, then `npx expo prebuild -p android` and `cd android && ./gradlew :app:assembleDebug`.

For JavaScript changes, build the `Debug` configuration once and run `npx expo start --port <port> --clear`; restart it with `--clear` when the simulator does not show a change.

`scripts/ios/compare-export.py <source> <export> [seconds] [desktop export]` compares an export with FFmpeg's reading of the source: length, orientation, sound offset and which source frame each exported frame shows.
