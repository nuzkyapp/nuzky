The sixteenth alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **Shapes.** Library › Text has a new Shapes tab: a rectangle, a rounded rectangle, an ellipse, an arrow and a line. Each has its own colour and outline and stays sharp at any size, in a 4K export too, and its outline keeps its width however you scale it. A project with a shape doesn't open in an older Nuzky.
- **A cleaner cut-out behind you.** A clip's Background cuts the person out with clean edges and hair, at the video's own resolution. It needs a new 15 MB model, which the Background section offers to download, and a clip that already has a background finds the person again once. Finding the person takes longer than before, about a minute for each minute of 1080p video.
- **Caption styles as they will look.** The style tiles in the Captions tab show your own words over your own video, drawn as the export draws them. The tiles in a caption's inspector, a title's style tiles and the animation and transition tiles show the real frame too.
- **Your computer stays awake** while Nuzky exports, transcribes or its AI agent edits, so the work doesn't stop when you walk away. The display still turns off as usual.
- **Projects from a newer Nuzky stay whole.** A project saved by a newer version opens to look at, or you edit a copy, so this version never drops what it doesn't know. A settings file that can't be read is kept aside under a new name, and Nuzky says where.
- **A glow in full screen.** In the full screen preview, the black beside the video glows softly with the colours at its edges.
- **Tables in the AI panel.** When the agent answers with a table, the AI panel draws it as a table.
- **Editing skills for the agent.** The agent knows 11 editing techniques, for example cutting a video to a length you name, playing a wait in a screen recording fast, opening with a hook from later in the video or keeping music under speech.
- **Homebrew.** On a Mac with Homebrew, `brew install nuzkyapp/tap/nuzky` installs Nuzky.

## Fixes

- Changing the speed of a clip on the main track keeps captions, titles and b-roll over the same picture, as trimming already did.
- Pinching on a Mac trackpad zooms the timeline as far as your fingers move. Before, it zoomed about half as far.
- Zooming the timeline of a project with many clips is as smooth as in an empty one.
- Full screen opens and closes without a flash of the video at the wrong size, and an AI run no longer shrinks the video in full screen.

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

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.16-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.16-alpha).
