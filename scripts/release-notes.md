The twenty-first alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **Cut words stay struck through.** What you delete in the Transcript, and what Remove retakes and pauses or the AI agent cuts, stays in the text struck through, so you see what went. Its tooltip says what kind of cut it was: a retake, a filler word, a hesitation, a pause or a deleted passage. Click a struck passage and press Restore or `R`, or double-click it, to bring it back as one undo step. Show N cuts hides or shows them, and Restore brings back one kind or all of them. Cuts made before this version aren't kept. Nuzky 0.1.17 to 0.1.20 open a project with kept cuts only to look at, and older versions don't open it.
- **The best take, and another with one click.** When you say a sentence more than once, Remove retakes and pauses keeps the best take instead of the last one: a whole take before one cut short, then the one with the fewest filler words and stutters, then the one with the fewest pauses mid-sentence. The Transcript shows the takes one under another, says why the best one won and what the others lack. Click another take to keep it instead, as one undo step.
- **Natural or tight cuts.** The button with sliders beside Remove retakes and pauses opens a slider from Natural to Aggressive that sets how tightly Delete, Remove pauses and Remove retakes and pauses cut: which pauses get shorter, how much of a pause stays after a sentence and how much silence stays around a word. While you move it, the buttons say how many cuts they make and how much time goes, before anything is cut. The middle step cuts as before, the slider starts at the pause length of your style, and the line under Remove retakes and pauses names the step in use.
- **Speed pauses up instead of cutting them.** In the same place, beside the pause length, choose 2x, 3x, 4x or 6x instead of Cut, and Remove pauses and Remove retakes and pauses play the pauses that much faster, with the sound at the same pitch, so the picture never jumps. Captions, overlays and a voice-over stay over the same picture. A sped-up pause shows as a chip in the text and as its own clip on the timeline.
- **Cut like a video you like.** Cut like a video you like… in the AI panel, or Cut like a video… in the launcher, measures how a finished video is edited, yours or anyone's, from a file, your media or a YouTube link: how often the picture changes and how, pauses, captions, music under the voice, format and length. Tick the rules you want and the AI agent cuts this project that way, or add them to your style. Nuzky keeps only the numbers, never the video's picture, sound or words. Learn my style has the same as a new tab, A video you like.
- **Zoom on clicks in screen recordings.** On a Mac, Record screen now also keeps where you clicked. A recording placed on the timeline zooms in smoothly on its clicks at once, so the text there can be read on a phone, and Undo takes the zooms back. Zoom on clicks in Transform does it again, and Reframe to 9:16 follows the pointer. The zooms are ordinary keyframes you can edit. Recordings made before this version have no clicks.
- **Finish the cut in Premiere Pro, Final Cut Pro or DaVinci Resolve.** Export has a new Timeline choice that saves the cut for Premiere Pro (`.xml`), Final Cut Pro and DaVinci Resolve (`.fcpxml`) or OpenTimelineIO (`.otio`), with the clips pointing at your original media and the captions beside it as `.srt`. The tracks, cuts, speed and freeze frames come over, and to Premiere Pro, Final Cut Pro and Resolve also the volume and fades. Before saving, the dialog lists what stays in Nuzky, such as titles, effects and zooms.
- **Lighter AI edits.** With ChatGPT in the AI panel, cutting a real 6-minute recording takes about 56 % fewer input tokens than before, so your plan's limit lasts longer. The agent gets its tools only when it needs them, makes a rough cut in one call and no longer spends requests waiting for a job. Claude Code, Codex and other AI apps get the same rough cut tool and shorter tool descriptions.
- **Faster transcription and preview copies.** On a Mac with Apple Silicon, transcription uses the graphics chip and the idle cores better: a 10-minute phone video took 53 s instead of 79 on an M4 Pro. The lighter preview copy of the same video was ready in 39 s instead of 60.

## Fixes

- When one file of a project is missing, such as a voice-over, the Transcript keeps the other files' words and your corrected words and says which file is missing, with Relink… to bring its words back. Before, the whole transcript was gone and transcribing again failed.
- The AI agent keeps each sentence whole from one take. Before, it could join parts of two attempts into one sentence or cut a word out of a sentence to match the script you gave it.
- The AI agent no longer cuts into a pause inside a clip when that would save less than 0.25 s, so its rough cuts and reels have fewer jump cuts.
- When the AI agent's own trim cuts through a word, the agent now learns which word when it keeps its edit, and is asked to listen and fix it.
- Remove retakes and pauses no longer cuts a filler word said straight into the next word, which took a piece of that word with it.

## Not yet

- macOS 14, Intel Macs, Linux on ARM and Windows on ARM aren't supported.
- Video exports as MP4 only. There's no template library and no phone app.

## Systems

- **macOS 15 or newer on Apple Silicon**: the `.dmg`. Open it and drag Nuzky to Applications.
- **Windows 10 or 11, x64**: the `-setup.exe`. The installer downloads Microsoft WebView2 if it's missing.
- **Linux, x86_64**: the `.deb` for Ubuntu 24.04 (`sudo apt install ./Nuzky_*.deb`), the `.rpm` for Fedora 45 (`sudo dnf install ./Nuzky_*.rpm`), the `.flatpak` for any distribution with Flatpak (`flatpak install ./Nuzky_*.flatpak`), or the `.AppImage` for other distributions with glibc 2.39 or newer. Make the AppImage executable with `chmod +x` and run it. The Flatpak doesn't update itself: install the newer `.flatpak` over it. It keeps its projects in a folder of its own, so it doesn't show those of another Nuzky on the same computer.

## Opening an unsigned build

- **macOS**: Apple hasn't checked this build, so macOS won't open it the first time. Close the message, open System Settings → Privacy & Security, click Open Anyway next to Nuzky and confirm.
- **Windows**: Nuzky has no Microsoft signing certificate yet, so SmartScreen says "Windows protected your PC" the first time. Click More info, then Run anyway.

## Updates

Once a day Nuzky reads the version number of the latest release on this page, and nothing else. When a newer one is out, the version at the bottom of the home screen's sidebar says so. Click it and choose Update: Nuzky downloads the new version from this page and keeps it only if its signature matches the key built into Nuzky. Then it saves your project, installs the new version and restarts. If you keep working while it downloads, it waits until you click Restart to update, and while an export or another job runs, the restart waits for it. Nothing downloads or installs before you click. To turn the check off, choose Update settings… in the same menu and untick Check automatically.

## Found a bug?

Open an issue at https://github.com/nuzkyapp/nuzky/issues, or use Send feedback → Report a bug… in the app, which fills in your version and system. Say what you did and what happened, and please don't attach private videos. No GitHub account? Reply to a post or send a DM to [@mach_builds](https://x.com/mach_builds) on X.

## Source

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.21-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.21-alpha).
