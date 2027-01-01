<p align="center">
  <img src="assets/icon.png" width="96" height="96" alt="">
</p>

<h1 align="center">Nuzky</h1>

<p align="center">
  A free, open-source video editor for your computer, in the spirit of CapCut.<br>
  <a href="https://nuzky.app">nuzky.app</a> · <a href="#install">Download</a> · <a href="#build-and-run">Build it</a> · <a href="CONTRIBUTING.md">Contribute</a>
</p>

<p align="center"><img src="assets/readme/delete-words.webp" width="640" alt="Nuzky 0.1.23 alpha: someone selects the sentence 'They're not wondering if you have no friends.' in the transcript and presses Delete. The sentence is crossed out, the clip on the timeline gets 2.9 seconds shorter, and playback skips that part"></p>
<p align="center"><sub>Deleting a sentence in Nuzky 0.1.23, at normal speed.<br>Talking clip: "Stop Performing and Unlock Confidence, Creativity &amp; Calm (Solo Table Theory)" by Dianne Glavaš, <a href="https://creativecommons.org/licenses/by/3.0/">CC BY 3.0</a>, edited. <a href="https://www.youtube.com/watch?v=SfmKRW_bSHI">https://www.youtube.com/watch?v=SfmKRW_bSHI</a></sub></p>

Cut a talking video by deleting words from its transcript. Speech recognition and captions run on your own computer, and an AI agent can do the tedious parts while you watch. Nuzky is licensed under GPLv3 and has a native Rust engine.

Paint over an object once and Nuzky cuts it out and follows it through the clip.

<p align="center"><img src="assets/readme/cut-out.webp" width="640" alt="Nuzky 0.1.23 alpha: one brush stroke over a dog sitting in the sea, Nuzky outlines the dog, and then the dog sits and turns its head next to an astronaut on the Moon"></p>
<p align="center"><sub>One brush stroke in Nuzky 0.1.23. Following the dog through the 9-second clip took 21 seconds, which this recording skips.<br>Dog: "A Happy Dog on a Papuan Beach" by Joaquim Baeta, <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>, edited. <a href="https://commons.wikimedia.org/wiki/File:A_Happy_Dog_on_a_Papuan_Beach.webm">Wikimedia Commons</a><br>Moon: NASA, <a href="https://images.nasa.gov/details/as17-140-21388">AS17-140-21388</a>, cropped.</sub></p>

Tell an AI agent what you want in one sentence. Here Claude Code cuts and captions the project you have open while you watch, and one Undo takes it all back.

<img src="assets/readme/agent.webp" width="100%" alt="Nuzky 0.1.23 alpha: someone types 'Cut the pauses and repeated lines, then add captions.' to Claude Code in the AI panel beside the preview. The agent cuts three pieces out of the timeline, the video goes from 32.7 to 21.8 seconds and 12 captions appear on a track of their own. One click on Undo brings the whole recording back.">
<p align="center"><sub>One take in Nuzky 0.1.23, at normal speed. Claude Code needed 9 seconds, with the video already transcribed.<br>The talking clip from the top of the page. One line in it is repeated on purpose, so there is something to cut.</sub></p>

**Nuzky is in alpha.** It is early, so expect rough edges. Nuzky never changes or deletes your original videos.

<p align="center">
  <img src="assets/readme/retakes.webp" width="410" alt="Retakes: the Transcript panel shows three tries at the same sentence, two marked as cut short and the third as the best take, under the button Remove retakes and pauses">
  <img src="assets/readme/captions.webp" width="410" alt="Captions: a vertical short with a Karaoke caption and the spoken word lit up, next to the Captions panel. Under it, tabs switch between the full video and the short in the same project">
  <img src="assets/readme/cover.webp" width="410" alt="Cover: a YouTube thumbnail with the title SPOTLIGHT behind the speaker, and the text settings with Behind person on">
  <img src="assets/readme/export.webp" width="410" alt="Export: the export window with the file name, the folder, the full video and the short both ticked, resolution, frame rate and format">
</p>
<p align="center"><sub>Screenshots of Nuzky 0.1.23 with the same talking clip as at the top. One line in it is repeated on purpose to show the retakes.</sub></p>

## What you can do

This README describes the `main` branch; the [release notes](https://github.com/nuzkyapp/nuzky/releases) say what each version you can download added.

- **Cut by text.** Delete words from the transcript or remove retakes, filler words and long pauses in one step. Captions follow the cuts. Copy the transcript or save it as a .txt file with or without paragraph timestamps.
- **Captions on your computer.** Whisper runs locally, in 28 languages; 19 of them are experimental. On a computer too weak for a good model, you can have your own ElevenLabs account transcribe instead; Nuzky shows the price first. Nuzky skips sound library tracks when it transcribes. Captions can highlight the word being spoken.
- **Phone footage just works.** Rotated, mirrored and variable-frame-rate HEVC or H.264 clips cut on the exact frame. Start with the first video's shape or choose 9:16, 16:9, 1:1 or 4:5.
- **Edit the way you know from CapCut.** A magnetic main track with overlay video, audio and text tracks. Move, trim, split and delete with snapping, undo and redo; Nuzky saves after every edit. Text takes an outline, a background box, size, colour, position, rotation and opacity.
- **Make it move.** In, Out and Loop animations for videos, photos, text and shapes, 25 transitions and 17 effects of Nuzky's own, from VHS and Glow to a flash on one beat. Every tile plays your own clip with it, drawn by the renderer the export uses.
- **Take out a green or blue screen.** Chroma key finds the screen's colour itself, keeps hair and clears the screen's light from the subject, and the tracks below show through. An eyedropper and three sliders are there for difficult shots.
- **A voice that reads your text.** Don't want to speak? Write or paste the commentary, hear the voices and pick one, and it lands at the playhead with captions on its words. On a Mac with Apple silicon and 16 GB of memory, or on Windows and Linux with a graphics card with 8 GB, you can download voices that sound like a person, women and men in English, Czech and ten more languages, which are experimental: German, French, Spanish, Italian, Dutch, Polish, Portuguese, Romanian, Russian and Turkish. Light voices in English and Czech, which sound more like a computer, run everywhere, and so do those of your own ElevenLabs account. You can also read a short English text into the microphone, and it reads English in a computer voice that sounds like you, so you fix one sentence without another take; the recording is not saved and the voice never leaves your computer. Change the text and it is read again in the same place. It runs on your computer, without an account, and the text never leaves it.
- **Split the voice from the music.** Recorded a talk with music or a busy street behind it? One click puts the voice and everything else on tracks of their own, on your computer, so you can turn the music down, remove it or put other music in its place.
- **Make old and small footage sharper.** Enhance doubles the size of a clip or a photo and brings its edges out on your computer, only for the part you use. Compare one frame first; Nuzky says how long it takes and tells you when it does not help.
- **Change a voice.** Make it higher or lower, a robot, a telephone, a megaphone or an old radio, put it in an echo, a room or a hall, and set bass, mid and treble. Listen to each on your own clip before you choose it. The clip keeps its length and stays about as loud.
- **Cut out any object.** Paint over a car, a dog or a product in one frame and Nuzky follows it through the clip on your computer, behind other things too. Keep the object or take it out, put a color, an image, a blur or another video behind it, and correct it in any frame; it says where to look.
- **Cut the picture to a shape.** Show a clip through a circle, a rectangle, a band, a heart, a star or a shape you draw point by point. Stack several, each adding to the picture or taking away from it, drag them right in the preview, soften their edges and animate them with keyframes.
- **Export video or audio.** Choose the whole timeline or set a start and end under Range. MP4 uses H.264 for SDR or 10-bit HEVC for HDR export, with AAC audio. HDR export requires HDR footage and an HEVC encoder. The preview shows SDR. Under Advanced, choose HEVC, AV1, ProRes 422 or ProRes 4444 with a transparent background, set the bit rate by hand, and pick the hardware or software encoder; a hardware encoder that fails is replaced by software. Presets for Reels & TikTok, YouTube Shorts, YouTube 1080p and 4K, the Instagram feed and square posts target −14 LUFS with true peak at most −1 dBTP. Choose Audio to save just the sound as WAV, FLAC, M4A or MP3.
- **Finish the cut in another editor.** Choose Timeline in Export to save the cut for Premiere Pro (.xml), Final Cut Pro and DaVinci Resolve (.fcpxml) or as OpenTimelineIO (.otio): the main, overlay and audio tracks with their cuts, speed, freeze frames, volume and sound fades, pointing at your original files. Captions go beside it as .srt. Before you save, the dialog lists what stays in Nuzky, such as titles, effects, colour and masks. An .otio file opens in Nuzky again as the same cut.
- **Cut the shorts beside the long video.** One project holds several timelines, each with its own format and length, over the same media, transcript and corrections. Copy the long cut in 9:16, trim it, copy clips between them and export them all at once.
- **Keep a format as a template.** Save a finished video as a template: its titles, caption look, animations, transitions, music and layout stay, and its shots wait for new footage. Drop your clips in and each fits its shot, or ask the AI to pick the moments and put the cuts on the beat. A template is one file you can open on another computer, and three made by Nuzky are there to try.
- **Let an AI agent edit.** Sign in with ChatGPT in the AI panel or use Claude Code, Codex, OpenCode or Gemini (Antigravity CLI). Connect Claude Code, Codex or Gemini in Settings. Other MCP clients can edit the open project too when Agent access is on. [Automate Nuzky](docs/AUTOMATION.md) shows how, for your own scripts too. Each run undoes as one step. With Claude Code, up to five agents can share the work on one video or make a version each to compare and pick from.
- **Learn a creator's style.** From raw recordings and their finished cuts, or from timelines cut in another editor: CapCut drafts as they are, or exported as OpenTimelineIO (.otio), on Your style in the app or with `nuzky style learn`. Nuzky writes an `EDIT.md` that agents follow, takes the creator's own rules in plain words, and lets them talk the style through with the AI.

Editing, transcription and export run on your computer, unless you choose your ElevenLabs account for transcription, which then gets the sound of your recordings. Nuzky goes online for model downloads, updates and features such as sound search and YouTube imports. Signing in to an optional Nuzky account syncs your caption styles and your entire EDIT.md, which can include recording names and quotes from transcripts. The account also keeps this computer's name and its addresses on your own network, so that a phone signed in to it can find the computer. An AI agent can send your messages, project details, transcripts and frames to its provider. Sharing diagnostics and AI conversations with Nuzky is opt-in. See the [privacy policy](https://nuzky.app/privacy).

## What the alpha doesn't do yet

- Nuzky requires macOS 15 or newer on Apple silicon. It doesn't support Intel Macs or ARM versions of Linux and Windows.
- Video exports as MP4 (H.264, HEVC, AV1) or MOV (ProRes). Hardware encoding uses Apple VideoToolbox, NVIDIA NVENC, Intel Quick Sync, AMD AMF on Windows, or VA-API for AMD and Intel graphics on Linux, where it writes H.264 and HEVC. Fedora leaves these encoders out of its AMD driver, so there they need `mesa-va-drivers-freeworld` from RPM Fusion; without it the export runs in software.
- A timeline for another editor carries only video, photo and sound clips. Titles, effects, colour, masks, framing and most transitions stay in Nuzky.
- There is no online template library or standalone phone app. You can control the desktop editor from a browser on the same network with Edit in the phone's browser.

## Install

Download the installer for your system from [Releases](https://github.com/nuzkyapp/nuzky/releases). Apple has checked the macOS app. Nuzky has no Microsoft signing certificate yet, so Windows warns you the first time you open it.

| System | Download | First open |
|---|---|---|
| macOS 15 or newer, Apple Silicon | `.dmg` | Drag Nuzky to Applications. When macOS asks whether to open an app downloaded from the internet, click Open. |
| Windows 10 or 11, x64 | `-setup.exe` | If Edge says the file isn't commonly downloaded, choose Keep in the menu beside it, then Keep anyway under the arrow beside Delete. When SmartScreen says "Windows protected your PC", click More info, then Run anyway. The installer downloads Microsoft WebView2 if it is missing. |
| Ubuntu 24.04, x86_64 | `.deb` | `sudo apt install ./Nuzky_*.deb` |
| Fedora 45, x86_64 | `.rpm`, from 0.1.22 on | `sudo dnf install ./Nuzky_*.rpm` |
| Any Linux with Flatpak, x86_64 | `.flatpak`, from 0.1.22 on | `flatpak install ./Nuzky_*.flatpak` |
| Other Linux with glibc 2.39 or newer, x86_64 | `.AppImage` | Make it executable with `chmod +x` and run it. |

On a Mac with Homebrew, `brew install nuzkyapp/tap/nuzky` installs the same app.

Nuzky isn't in the AUR yet. On Arch Linux and distributions based on it, use the `.AppImage`, which needs `fuse3` (`sudo pacman -S fuse3`), or the `.flatpak`, which needs `flatpak` and a file dialog for it, such as `xdg-desktop-portal-gtk`. When Export in the 0.1.22 AppImage offers a folder in `/tmp`, choose one of yours.

From 0.1.22 on, Nuzky also brings `nuzky`, a command to edit and export from a terminal or a script. On Windows, with the `.deb` or `.rpm` and with Homebrew it is there after the install. With the `.dmg` and the AppImage, press Add in Settings › General › Terminal; for the Flatpak the same place gives you a command to copy. [More about it](docs/AUTOMATION.md#the-command-line).

The Flatpak keeps its projects apart from any other Nuzky on the computer and can't start Claude Code or Codex in its AI panel until you let it with one command, which the panel shows. [docs/BUILDING.md](docs/BUILDING.md#flatpak-permissions) lists what it may do and why.

Or paste this into Claude Code, Codex or another AI agent, and it installs the right file for your computer:

```text
Read https://nuzky.app/install.md and install Nuzky for me
```

The first transcription downloads any missing speech models for your language. Nuzky picks the model for your computer; Settings › Models compares them and lets you pick another or remove one. You can turn off the daily update check in Update settings on the home screen. Choose Update to download and install a new version. Nuzky saves your project and restarts. If you keep working during the download, it waits until you click Restart to update. Updating a Linux .deb or .rpm asks for your password. The Flatpak doesn't update itself: install the newer `.flatpak` over it. If Nuzky cannot update itself, it offers a download from GitHub.

## Report a bug

In Nuzky, open Send feedback next to Projects at the top of the window, on the home screen too, and choose **Report a bug**. Describe what happened and expand **What the report includes** to review it. **Continue on GitHub** saves a diagnostics file and opens a GitHub form with your description, system, version and a report summary. Choose **Show in folder** to attach the full report before submitting the issue.

Say what you did and what happened, and please don't attach a private video. No GitHub account? Write to [@mach_builds](https://x.com/mach_builds) on X. Report security problems privately, as [SECURITY.md](SECURITY.md) describes.

## Build and run

You need current stable Rust (at least 1.94), Node 22.12+, FFmpeg shared libraries with headers, clang (for bindgen) and cmake (for whisper.cpp). Linux also needs ALSA headers and WebKitGTK 4.1. [docs/BUILDING.md](docs/BUILDING.md) lists the exact dependencies for each system, the installers and the runtime libraries.

On Fedora or Nobara:

```sh
sudo dnf install ffmpeg-free-devel alsa-lib-devel clang cmake webkit2gtk4.1-devel \
  vulkan-loader-devel vulkan-headers glslc
npm install
npm run tauri dev
```

Without root on Fedora/Nobara, `bash scripts/setup-linux-deps.sh` downloads the FFmpeg and ALSA headers into `~/.cache/nuzky/deps` and writes a local `.cargo/config.toml`. The corresponding runtime libraries and WebKitGTK must already be installed. Install cmake with `pip install --user cmake` and put `~/.local/bin` on `PATH`.

On Ubuntu, `bash scripts/setup-ubuntu-deps.sh` installs the packages CI uses. For macOS and Windows, install the dependencies from [BUILDING.md](docs/BUILDING.md) and run the same npm commands. Pushing a matching `v*` version tag builds installers on all three systems and prepares a draft GitHub Release; the macOS build is signed with a Developer ID and notarized and the Windows installer is unsigned.

`npm run tauri dev` opens your own projects. To work on Nuzky without touching them, run it as [CONTRIBUTING.md](CONTRIBUTING.md) describes.

## Agents, scripts and the command line

- [Automate Nuzky](docs/AUTOMATION.md): connect Claude Code, Codex or any MCP client, three whole edits from a project to an export, and what an agent may do without asking.
- [MCP tools](docs/MCP.md): every tool with its inputs, answer, errors and an example.
- [Command line](docs/CLI.md): every command of `nuzky`, which [comes with Nuzky](docs/AUTOMATION.md#the-command-line) from 0.1.22 on. In a checkout, `cargo run -p nuzky-cli --` stands for it. A few of them:

```sh
nuzky probe clip.mov
nuzky new project.nuzky a.mp4 b.mov
nuzky frame project.nuzky 2.5 frame.png 540
nuzky render project.nuzky out.mp4
nuzky render project.nuzky reel.mp4 --preset reels
nuzky render project.nuzky video.mp4 --preset youtube_1080p
nuzky timeline project.nuzky cut.xml
nuzky new back.nuzky --from cut.otio
nuzky style learn raw.mov reel.mp4 raw2.mov reel2.mp4
nuzky style learn --from reel.otio --from reel2.otio
nuzky style learn --from "$HOME/Movies/CapCut/User Data/Projects/com.lveditor.draft/0928"
nuzky style compare raw.mov reel.mp4 project.nuzky
```

`timeline` writes the cut for another editor, its format chosen by the extension: `.xml` for Premiere Pro, `.fcpxml` for Final Cut Pro and DaVinci Resolve, `.otio` for OpenTimelineIO. It prints the captions it saved beside it and what stays in Nuzky. `new --from` opens an `.otio` timeline or a CapCut draft as a project.

Projects are JSON files. The app and CLI use the same renderer. To render on another machine, make sure it can access the project's media, fonts and effects.

`style learn` writes the creator's `EDIT.md` into Nuzky's data folder (`--out` elsewhere, `--replace` to overwrite an existing one) from pairs of a raw recording and the finished cut made from it, or with `--from` from OpenTimelineIO timelines cut in another editor, whose recordings must be on this computer. `style compare` prints how much of the creator's cut a project keeps, word by word (recall and precision). Both recognise speech locally. If you sign in to a Nuzky account, the app syncs your EDIT.md.

## How it works

```
crates/engine   project model, edits + undo, FFmpeg decoding, wgpu compositor,
                text rendering, audio mixing, video and audio export
crates/analysis local speech recognition, caption grouping, silence and scene analysis,
                learning a creator's style from their finished cuts
crates/vision   local face and subject models: frames worth a cover, where the person is
crates/session  editing authority, undo runs, autosave, crash recovery and transcripts
crates/mcp      agent tools, stdio bridge and live-app IPC
crates/agent    ChatGPT, Claude Code, Codex, OpenCode and Gemini for the AI panel
crates/preview  preview thread and audio output
crates/cli      `nuzky` headless CLI and MCP entry point, and how the command gets into the terminal
crates/launcher `nuzky.exe` of the Windows installer, which starts the app as the command
src-tauri       desktop shell, background jobs and session events
src             React + TypeScript UI
```

The engine uses no other Nuzky crate. The desktop app and CLI share the engine, session and MCP tools.

- The engine renders every frame offscreen with wgpu. The preview streams those frames to the webview over a loopback WebSocket that only accepts the app's own origin and a per-launch secret. Export reuses the same renderer at the chosen resolution.
- Each video clip decodes on its own thread with exact seeking on real timestamps, so cuts and variable frame rates stay frame accurate.
- Audio of each file is decoded once into a 48 kHz cache. Playback, export and captions all mix from it. Waveform peaks are written beside it while it decodes, and the timeline loads them in blocks around what is on screen.
- The Rust side owns the project. The UI sends edit commands and receives the new project back, and AI agents and the CLI go through the same editing authority.

More detail: [docs/INTERACTION.md](docs/INTERACTION.md) (behaviour), [DESIGN.md](DESIGN.md) (look), [docs/AI-ARCHITECTURE.md](docs/AI-ARCHITECTURE.md) (how agents are built in).

## Contributing

Nuzky is young, so a bug report helps as much as a pull request. When something breaks on a clip from your phone, open an issue with the phone, the app it was recorded in and what you did; please do not attach a private video. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to set up a checkout, test your change and send a pull request. Report security problems privately, as [SECURITY.md](SECURITY.md) describes.

## License

GPL-3.0-or-later. FFmpeg with x264 is GPL and compatible with this licence. The export uses FFmpeg's native AAC encoder because `libfdk_aac` is not GPL compatible. The sound effects and songs built into Nuzky are CC0 1.0; `assets/sounds/manifest.json` lists their authors and sources. The emoji are Google's Noto Emoji (Apache-2.0, flags public domain) with names from Unicode CLDR (Unicode License v3), and Nuzky's own stickers are CC0 1.0; `assets/stickers/catalog.json` lists their sources, and [docs/BUILDING.md](docs/BUILDING.md#bundled-emoji-and-stickers) says how they are built. Chinese and Japanese captions break by the phrase models of [BudouX](https://github.com/google/budoux) and the characters of [OpenCC](https://github.com/BYVoid/OpenCC), both Apache-2.0.
