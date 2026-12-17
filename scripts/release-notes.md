The nineteenth alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **What's new in the app.** After an update, a What's new button beside the version at the foot of the home screen's sidebar opens every version's notes, with the versions you got since you last ran Nuzky marked New. It stays until you open it once, and the updates menu, the Updated to Nuzky toast and Settings › General open it too. The notes come with the app, so they show offline.
- **Overlay above the main track.** The empty lane above the main track has an Overlay button, so you can put a video or picture over the video without dragging it there. It lists Import media… and the project's videos and pictures, and the one you choose goes over the video at the playhead. Menus too tall for the window now scroll.
- **Lighter AI edits.** Each request the agent sends carries about half the tokens: its tools take 42,000 tokens instead of 85,000. It also checks all the cuts with a few calls instead of one call per cut, so an edit makes fewer requests and your AI plan's limit lasts longer.

## Fixes

- Exporting a clip with a Background or Eye contact downloads the missing person or face model as the export's first step, and the export dialog says so beforehand. Before, the export failed and Retry failed the same way.
- On Windows, the Transitions tab no longer turns the window into "Something went wrong" when the playhead moves to another cut or another clip is selected.
- The app's log no longer holds the names of your files and projects, so a problem report never sends them. Logs an older Nuzky wrote are kept aside, where no report reads them.
- With Problems and usage on, an AI agent that cannot start sends why, and with AI conversations on, so does an answer that failed. Errors are saved at once, so the ones right before a crash still arrive, each with the version that recorded it.
- The timeline's zoom slider fills from its left end again.

## Not yet

- macOS 14, Intel Macs, Linux on ARM and Windows on ARM aren't supported.
- Video exports as MP4 only. There's no template library and no phone app.

## Systems

- **macOS 15 or newer on Apple Silicon**: the `.dmg`. Open it and drag Nuzky to Applications.
- **Windows 10 or 11, x64**: the `-setup.exe`. The installer downloads Microsoft WebView2 if it's missing.
- **Linux, x86_64**: the `.deb` for Ubuntu 24.04 (`sudo apt install ./Nuzky_*.deb`), or the `.AppImage` for newer Ubuntu releases and other distributions with glibc 2.39 or newer. Make the AppImage executable with `chmod +x` and run it.

## Opening an unsigned build

- **macOS**: Apple hasn't checked this build, so macOS won't open it the first time. Close the message, open System Settings → Privacy & Security, click Open Anyway next to Nuzky and confirm.
- **Windows**: Nuzky has no Microsoft signing certificate yet, so SmartScreen says "Windows protected your PC" the first time. Click More info, then Run anyway.

## Updates

Once a day Nuzky reads the version number of the latest release on this page, and nothing else. When a newer one is out, the version at the bottom of the home screen's sidebar says so. Click it and choose Update: Nuzky downloads the new version from this page and keeps it only if its signature matches the key built into Nuzky. Then it saves your project, installs the new version and restarts. If you keep working while it downloads, it waits until you click Restart to update, and while an export or another job runs, the restart waits for it. Nothing downloads or installs before you click. To turn the check off, choose Update settings… in the same menu and untick Check automatically.

## Found a bug?

Open an issue at https://github.com/nuzkyapp/nuzky/issues, or use Send feedback → Report a bug… in the app, which fills in your version and system. Say what you did and what happened, and please don't attach private videos. No GitHub account? Reply to a post or send a DM to [@mach_builds](https://x.com/mach_builds) on X.

## Source

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.19-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.19-alpha).
