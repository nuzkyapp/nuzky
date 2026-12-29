The twenty-third alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **A redesigned editor.** The library's tabs are a rail at the left edge. Tools at its foot holds the steps for the whole video: Clean up speech, Captions, Suggest zooms, Cut to beat, Reframe for vertical and Recap. With the AI open on the right, the library folds into its rail. The inspector's settings sit in boxes with the less used ones under More, and Split, Trim left, Trim right and Snap on the timeline have names. The home screen, Settings and Export have the new look too, Export lets you set the file's name and folder right in its window, and one search finds projects, actions and settings.
- **Lock a track.** A padlock in every track's header keeps its clips as they are. Neither you, a plugin nor the AI agent can change them until it's unlocked. Nuzky 0.1.22 and older open a project with a locked track, a flipped clip or the Noir look only to look at.
- **Flip a clip.** Two buttons in the Rotate row mirror a video or image from side to side or upside down. Its crop, masks and Stabilization stay on the same part of the picture.
- **Crop right in the preview.** Double-click a video or image, or press `C`, and pick Free, Original, 9:16, 16:9, 1:1 or 4:5. You see the whole picture with what falls off darkened, and drag to choose the part that stays. `Enter` keeps the crop, `Esc` changes nothing.
- **The Noir look.** A dark, cool room with you in your own colors, thin white captions with one large word, and a few giant words behind your head. Edit it in the Noir look, among the AI panel's suggestions, edits the whole video that way, in the accent color you choose. The caption style Noir and Dim the room, under Background › Blur, work on their own too.
- **Reels without an AI.** Reels now finds moments in a long video by itself, on your computer and without an account, from what is said and how it sounds. In our test on six recordings, about half of what it found worked on its own, so take it as a first pick. An AI still chooses better and names the reels.
- **Make a sound with ChatGPT.** When the sound library doesn't have it, describe a sound effect or music in Music or Sound effects, pick a length and choose Make, or ask the AI agent for it. It needs Codex on your computer and a paid ChatGPT plan. Only the description, the length and your own Codex instructions are sent.
- **Fewer preview copies.** Nuzky makes a lighter copy of a video for the preview mostly only when the original doesn't play smoothly on your computer. Copies unused for 30 days are deleted by themselves, and so are the longest unused ones when all of them take too much space. Your original videos are never touched.

## Fixes

- Remove retakes and pauses no longer cuts sentences that only pause. On almost five hours of real English and Czech speech, 4 of its 65 cuts were wrong, instead of 100 of 179. It now leaves in most sentences you simply gave up without saying them again.
- Remove retakes and pauses no longer cuts into words that speech recognition left out of the transcript.
- A video is transcribed in the language spoken in it, not the computer's, unless you pick a language. When the chosen model gets too many words wrong in that language and your computer is fast enough for a better one, Nuzky offers that first.
- Before an export replaces files, it names each of them, also the captions and chapters of several timelines.
- Cancelling an export says so, and a finished one names the files it saved.
- Space plays the video also after you click a clip in the timeline.
- Suggest zooms shows its progress and can be stopped.
- Opening the first video on a Mac no longer asks for the microphone.
- **Windows**: the first file dialog opens in Videos instead of System32. The uninstaller deletes Nuzky's projects and other data when you check Delete the application data and confirm it.
- **Linux**: the first export from the AppImage no longer fails on a system without a Videos folder. When the desktop has no file dialog for the Flatpak, Nuzky names the package to install. Sign-ins no longer stop working until a restart after an unusual message from the system.

## Not yet

- macOS 14, Intel Macs, Linux on ARM and Windows on ARM aren't supported.
- There's no online template library and no phone app.
- The natural voices and a voice of your own need a Mac with Apple Silicon.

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

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.23-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.23-alpha).
