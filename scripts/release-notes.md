The twenty-second alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **Several videos in one project.** A project can hold several timelines, such as a long video and its vertical shorts, each with its own name, format, length, cover and chapters. They share the media, the transcript and your corrected words, so nothing is imported or transcribed twice. New timeline is among the timeline's tools. From two on, tabs above the tools open, rename, reorder, duplicate (also in another format) and delete them, clips copy from one to another, and Export sends out several at once.
- **Read text aloud.** Read aloud, beside Record in the Voiceover panel, turns text you write into a voice-over in English or Czech, with captions on its words if you want them. Hear every voice before you download it. Change the text later and it's read again in the same place. The light voices run on every computer and sound more like a computer. On a Mac with Apple Silicon and 16 GB of memory you can download eight natural ones, 7.5 GB together. On a Mac with Apple Silicon you can also make a voice that sounds like you from half a minute of reading into the microphone. It is a 1.7 GB download, reads English only, and the recording isn't saved. The text never leaves your computer.
- **Cut any object out of a clip.** Paint over a car, a dog or a product, or click it, and Nuzky follows it through the clip, also behind other things. Keep the object or take it out, and put a color, an image, a blur or another video behind it. Add and Erase correct it in any frame, and Nuzky names the moments where it isn't sure. The model is a 70 MB download on first use.
- **Green and blue screens.** Chroma key, below Background, finds the screen's color by itself and lets the tracks below show through. An eyedropper and the Strength, Softness and Remove tint sliders are there for difficult shots.
- **Steady handheld video.** Stabilization in the Video tab takes the shake out and keeps the camera's own moves. Strength sets how much, and Tripod holds the picture still. Nuzky zooms in only as far as it has to and says how much.
- **Sharper small and old footage.** Enhance in the Video tab plays a clip or photo from a copy twice as large and sharper, made on your computer. Compare one frame first. Nuzky says about how long it takes and tells you when it makes little difference. HDR, transparent video and anything over Full HD can't be enhanced.
- **Split the voice from what is behind it.** Split voice and background puts the voice and everything else, such as music or street noise, on tracks of their own, so you can turn the music down, remove it or replace it. The model is a 219 MB download on first use.
- **Change a voice.** The Audio tab makes a voice higher or lower, a robot, a telephone, a megaphone or an old radio, puts it in an echo, a room or a hall, and sets bass, mid and treble. Listen to each on your own clip before you choose it.
- **More masks.** Up to eight masks on one clip, each adding to the picture or taking away from it. New shapes are a band, a heart, a star and one you draw point by point. Drag them right in the preview and animate them with keyframes.
- **Loops, effects and transitions.** Videos, photos, texts and shapes can keep moving with one of 8 loops, such as Pulse, Float or Shake, and there are 7 new ways in and out. A new Effects tab shows every effect on your own clip, among them VHS, Glow and Old film, and adds it to the whole clip or as a short hit at the playhead. Whip up, Whip down, Mosaic and Film burn are new transitions.
- **Your own keyframe curves.** Between two keyframes, pick Linear, Ease in, Ease out or Smooth with one click, or drag a curve of your own, also past the target and back. Copy it to other moves or keep it in My curves.
- **Templates.** Save a finished video as a template: its titles, caption look, animations, transitions, music and layout stay, and its shots wait for new footage. Drop your clips in and each fits its shot, or let the AI agent fill them. A template can be saved as one file for another computer, without your footage. Three made by Nuzky are there to try.
- **HEVC, AV1 and ProRes.** Advanced in Export adds HEVC and AV1 as MP4, ProRes 422, and ProRes 4444 with a transparent background, a bit rate set by hand and the choice of a hardware or software encoder. When a hardware encoder fails, Nuzky finishes the video in software.
- **Captions that break where the sense does.** Generated captions now keep phrases, numbers with their units and names together, instead of changing every two words. A new default style, Nuzky, colors numbers and names, and the place and number of lines suit the shape of the video and stay clear of the face. Captions already in your projects don't change.
- **Transcription about twice as fast.** On an M4 Pro, 10 minutes of English took 35 s instead of 66 with the most accurate model, and 12 minutes of Czech 64 s instead of 144. The words show in the Transcript as they are recognised. Settings › Models compares the three caption models by our own measurements, and you can remove any of them.
- **An AI agent that sees and hears the cut.** The AI agent now gets a map of what the video shows, so titles and graphics land clear of the speaker. Before it cuts, it learns where the picture would jump or the sound would click. It mixes music, sound effects and the voice by measuring them, only when you ask for sound. It can also build 3D scenes the speaker stands in, and calm graphics in large color fields.
- **Several agents on one message.** With Claude Code in the AI panel, up to five agents can each make a version in a different look, which you switch between and choose from, or split the work on one video. It costs more, and Nuzky says about how much before you send. The panel also works with OpenCode 2, and the agent and model are chosen in one menu.
- **AI edits that use far less of your plan.** In five test edits, ChatGPT in the AI panel needed 84 % fewer input tokens than without the new savings, Claude in the panel 87 % and Claude Code in a terminal 77 %. Another AI that compared the finished videos blind rated the new ones higher. How much you save depends on the video and on what you ask for.
- **A style file the AI follows better.** Your rules now come first in your style, and a word is corrected everywhere only after you corrected it twice. After the update Nuzky rewrites an existing style once by itself. For that, your style's text goes once to the AI you already edit with, without a message from you. The old version is one press away.
- **Smoother long projects.** The timeline draws only what is in view: with 2,000 clips, a project opened in 0.16 s instead of 0.96 and zooming was about seven times quicker. With an hour of speech and 500 cuts, Nuzky works out the Transcript after a cut in 0.13 s instead of 1.3. Jumping ahead in screen recordings, exporting reversed clips and exporting sound alone are faster too.
- **Go back when a release breaks something.** Go back to an earlier version… in the updates menu and in Settings › General installs one of the last three released versions. Your projects stay, but one that uses something newer opens in the older version only to look at, or not at all, until you update again.
- **The nuzky command.** Every installer now brings `nuzky`, a command that edits and exports from a terminal or a script. On Windows, with the `.deb` or `.rpm`, from the AUR and with Homebrew it's there after the install. With the `.dmg`, the AppImage and the Flatpak, look in Settings › General › Terminal.
- **Fedora, Flatpak and screen recording on Linux.** There is an `.rpm` for Fedora 45 and a `.flatpak` for other distributions, and Record screen now works on Linux.
- **Less disk space taken.** Two weeks after you delete a project in Nuzky, the sound, preview copies and other files Nuzky prepared from its videos are deleted too, unless another project uses the same video. Your original videos are never touched.

## Fixes

- An edit made less than a second before the system ends Nuzky, such as on logging out of Linux, is no longer lost.
- Retry on a failed export writes the project and timeline it was started for. Before, with another project open, it could write that one over a finished video.
- Large imports no longer leave some files without sound, and a project with many videos no longer takes gigabytes of memory for its thumbnails.
- A Czech video on a computer set to English no longer ends up with nonsense captions without a word: Nuzky says which language it hears and transcribes it again in that one. Captions go over the whole video unless you pick clips.
- One Undo takes back everything the AI agent did for a message, unless you edited in between, and Undo on its card never takes back an edit of yours.
- A video the AI agent exports is saved in your Videos folder, or Movies on a Mac, instead of a hidden folder of Nuzky.
- Exports show and play every frame in its turn at 2x speed, from MKV files and at cuts, and the Blur transition and ProRes colors match the preview.
- A finished Reframe or Follow is kept when you edited something else meanwhile, and Reframe jumps with the cuts inside a clip instead of sliding before them.
- When speech recognition crashes on the graphics card, Nuzky goes on with the processor instead of closing again. When the first graphics adapter doesn't open, the preview and export use the next one.
- **Windows**: Codex works in the AI panel, a second start brings up the open window instead of another Nuzky, shutting down asks before it ends an export, and a project from somebody else no longer connects to a server without asking.
- **Linux**: a restart of the computer with Nuzky open is no longer reported as a crash, and updating the `.deb` asks for the password once.
- A song on the timeline no longer turns into a plain green block on a Mac.
- Moving the open project to the Trash works every time.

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

Nuzky is GPL-3.0-or-later, and its source is the Source code archive below. The installers include FFmpeg, ONNX Runtime and other libraries. Their source, and what each installer was built from, is in [Third-party source for Nuzky v0.1.22-alpha](https://github.com/nuzkyapp/nuzky/releases/tag/third-party-source-0.1.22-alpha).
