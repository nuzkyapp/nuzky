The eighteenth alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **Eye contact, experimental.** Read your script from a narrow column of text just below the lens, keeping your head towards it, then turn on Eye contact in a video clip's Video tab. Nuzky slides your eyes back towards the lens, on your computer, and keeps a little of the reading movement so they still look alive. Glances further away, blinks and turned heads stay as recorded, and the preview and the export show the same eyes. It needs the 5 MB face models, which the section offers to download.
- **Move several clips at once.** Select several clips on the main track and drag one of them: they all move. Dropped on the main track they go in back to back; dropped on an upper track they keep their order and the time between them, and the main track closes up behind them. Selected captions and overlays above them move along, and the move is one undo step.
- **Duplicate as layer.** In the clip menu, Duplicate as layer copies the selected clips onto a new track right above them, at the same times and silent, so you can zoom, mask or add an effect to the copy while the original plays under it. Nuzky 0.1.17 opens a project with such a copy only to look at, and older versions don't open it.
- **Picture in picture for two clips.** With two clips selected, Split screen has a Corner tile next to Side by side and Stacked, and the swap button switches which clip sits in the corner window.
- **My layouts.** Save where 2 to 4 selected clips sit in the frame, with their corners, border and shadow, under a name, and apply it to as many selected clips in any project. Layouts stay on this computer.
- **Relink moved media.** When a video's folder was moved or renamed, its tile, Audio and its clips say Missing. Relink… asks where the file is now and then finds the project's other missing files that moved with it. Clips, cuts and settings stay as they were.
- **Flash, Punch in and Light leak.** Three new effects for a single moment, such as one word: each hits at the start of its clip and is gone by 80 % of it. Blur, Zoom blur, Shake, Glitch and RGB split get Fade out, which lets the effect die away over its clip.
- **Pictures and depth in motion graphics.** The agent can put a picture from your project, such as a screenshot of a post or a headline, into a motion graphic, push in on it and draw a highlighter over one sentence. Cards and pictures in a graphic can cast a shadow, and any part of it can tilt in perspective, blur, flip in or come into focus.
- **A richer edit from the agent.** Ask for a more interesting or dynamic edit and the agent first plans what the viewer sees through the whole video: proof on screen, numbers, names, punch-ins and transitions, how often something changes, and room for the face and the captions. Without such a request it holds back as before.
- **A tidier AI panel.** Each reply reads as one turn with one Copy at its end. While the agent works, the conversation ends with a Working row and the time, and when you have scrolled up, a button takes you back to the latest message. Select part of a message or a reply to copy just that with Cmd+C or Ctrl+C.

## Fixes

- A text's Size in the inspector is the size it is drawn at, its scale included, so two texts with the same Size look the same. Projects draw as before.
- The first clip on an empty timeline no longer pushes the main track down.
- Music added with + while the playhead stands at the end of the video starts at the start of the video, where it is exported.
- Dragging or trimming a clip near the edge of the timeline scrolls it, and a sound dragged below the last track shows where it will land.
- Trimming a clip off the main track stops at the clip beside it instead of failing, and dragging the middle of a short clip moves it instead of trimming it.
- Fit shows a video up to two hours long. Before, it stopped at about 5 minutes.
- Freeze frame sits after the cutting tools, before Duplicate, so Split and the delete buttons are together.
- On a Mac, adding a YouTube song right after pasting its link no longer fails when Nuzky updates yt-dlp at that moment.

## Not yet

- macOS 14, Intel Macs, Linux on ARM and Windows on ARM aren't supported.
- Video exports as MP4 only. There's no template library and no phone app.

## Systems

- **macOS 15 or newer on Apple Silicon**: the `.dmg`. Open it and drag Nuzky to Applications.
- **Windows 10 or 11, x64**: the `-setup.exe`. The installer downloads Microsoft WebView2 if it's missing.
- **Linux, x86_64**: the `.deb` for Ubuntu 24.04 or newer (`sudo apt install ./Nuzky_*.deb`), or the `.AppImage` for other distributions with glibc 2.39 or newer. Make the AppImage executable with `chmod +x` and run it.

## Opening an unsigned build

- **macOS**: Apple hasn't checked this build, so macOS won't open it the first time. Close the message, open System Settings → Privacy & Security, click Open Anyway next to Nuzky and confirm.
- **Windows**: Nuzky has no Microsoft signing certificate yet, so SmartScreen says "Windows protected your PC" the first time. Click More info, then Run anyway.

## Updates

Once a day Nuzky reads the version number of the latest release on this page, and nothing else. When a newer one is out, the version at the bottom of the home screen's sidebar says so. Click it and choose Update: Nuzky downloads the new version from this page and keeps it only if its signature matches the key built into Nuzky. Then it saves your project, installs the new version and restarts. If you keep working while it downloads, it waits until you click Restart to update, and while an export or another job runs, the restart waits for it. Nothing downloads or installs before you click. To turn the check off, choose Update settings… in the same menu and untick Check automatically.

## Found a bug?

Open an issue at https://github.com/nuzkyapp/nuzky/issues, or use Send feedback → Report a bug… in the app, which fills in your version and system. Say what you did and what happened, and please don't attach private videos. No GitHub account? Reply to a post or send a DM to [@mach_builds](https://x.com/mach_builds) on X.

## Source

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.18-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.18-alpha).
