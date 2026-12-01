The fifteenth alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **Gemini in the AI panel.** If you have a Google plan, choose Gemini in the AI panel and it edits your project like Claude Code or Codex do, through the Antigravity CLI (`agy`) you installed and signed in to yourself.
- **Speed for several clips.** Select several clips and change their speed in the inspector at once, for example every piece of a talking head you cut up.
- **See the edge you drag.** While you drag a clip's edge on the timeline, the preview shows the frame at that edge, so you see where the clip will start or end.
- **Delete a whole sentence.** In the Transcript tab, triple-click a sentence, drag across words or Shift-click to select several words, then press Delete once. The bar under the transcript says how.
- **Faster captions.** Measuring when each word starts and ends takes about half the time, so captions are ready about a third sooner.
- **Faster Video from YouTube.** A pasted video is ready in about 4 s instead of 6.
- **The agent's pointer keeps working.** While the agent reads the transcript, checks frames or changes a clip's settings, its pointer looks through the clips and goes where it works, instead of standing still.
- **Music first.** In a project without sound, the Audio panel opens on Music, where you search for free music or paste a YouTube link.
- **Track tiles select.** Click the coloured tile in a track header to select that track's clips and open their settings in the inspector.

## Fixes

- The AI panel's agent now reads the whole editing guide and the state of a long project. Before, Claude Code saw only the start of the guide and couldn't read a 5-minute project with captions.
- When you ask the agent to change the colours, it grades the clips themselves instead of adding an adjustment layer for each change.
- Longer songs from Freesound finish downloading. Before, most songs over about 2 MB failed with "The download from Freesound stopped."
- Selecting a cropped clip with keyframes no longer breaks the window with "Something went wrong in this window".
- Media no longer snaps to the start and end of every caption when you move, trim or drop it.
- Before and After over an Adjust slider go away as soon as you let go, so they no longer cover the sliders below.
- A project you only opened and closed keeps its date on the home screen instead of jumping back to Today.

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

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.15-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.15-alpha).
