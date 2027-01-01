The twenty-third alpha of Nuzky, a free, open-source video editor for your computer. It's early, so expect rough edges. Nuzky never changes or deletes your original videos.

## What's new

- **A new look for the whole app.**
  - The library's tabs are a rail on the left, and the AI has a column of its own on the right.
  - Tools, at the foot of the rail, has the steps for the whole video, such as Clean up speech, Captions and Cut to beat.
  - One search finds projects, actions and settings: Ctrl+K, or Cmd+K on a Mac, with Nuzky's own shortcuts.
  - Export closes its dialog once it starts, and the top bar shows how far it is and how long it will take.
- **Where things moved.**
  - Speech, Captions and Zooms from the project's settings are in Tools.
  - HDR is HEVC HDR in Export's Format menu.
  - Rotate 90° is in the clip's menu. For other angles, drag the round handle in the preview or type the angle.
  - A clip's settings are pages in a rail at the inspector's right edge. A dot says something is set there.
  - Projects leads to the home screen.
- **Cut your first video in the intro.**
  - Nuzky finds the pauses in a video of you talking, and you make the first cut. One key or the AI cuts the rest.
  - A short setup comes first, once for everybody. It asks about shortcuts, the AI, an account and what Nuzky may send.
  - It opens with what you have now, and Continue changes nothing.
  - Skip either part whenever you like. Play the intro again in Settings › General brings it back.
  - It replaces the tour and the sample video.
- **Ready for the phone app.**
  - The phone app isn't in any store yet. Once it is, projects will copy between it and your computer, videos included.
  - They will go straight over your own network, never through our server, with Nuzky open and one account on both.
  - So that a phone can find it, a signed-in computer now tells your account its name, its local addresses and a key's fingerprint.
  - That lasts until you sign out. Windows may ask whether Nuzky may use the network.
  - Edit in the phone's browser still works, now under Your phone.
- **Faster exports of videos full of graphics.**
  - 85 seconds of vertical video with 159 captions and 34 graphics took 33 s instead of 115.
  - A minute from an iPhone without graphics took 13 s instead of 16.
  - Both were measured on a Mac with an M4 Pro. We haven't measured other computers.
  - The preview of such a video stays sharp when a new graphic comes.
- **Reels without an AI.**
  - Find reels works without an account in videos of three minutes or more, and nothing leaves your computer.
  - It picks whole sentences of 15 to 60 seconds by how they start, end and sound.
  - Take them as a first pick: in six recordings, 28 of the 57 it found worked on their own, judged from their transcripts.
  - An AI understands what is said, so it stays the first choice when you have one.
- **Sounds and music from ChatGPT.**
  - Describe a sound effect or music in the Audio tab, pick a length and press Make.
  - It needs Codex on your computer and a paid ChatGPT plan, and uses some of that plan.
  - The sound stays in your library for every project. An AI agent can make one too.
- **The Noir look.**
  - A dark, cool room, you in your own colors, thin white captions and a few giant words behind your head.
  - Ask the AI for it, or start from Edit it in the Noir look in its panel.
  - The caption style Noir and Dim the room under Background also work on their own.
  - Nuzky 0.1.22 opens a project that uses any of this only to look at.
- **Crop, lock and flip.**
  - Double-click a video or an image in the preview to crop it to 9:16, 16:9, 1:1, 4:5, its original shape or freely.
  - The padlock in a track's header keeps its clips as they are, from you and from the AI.
  - Two buttons beside Rotate mirror a video or an image.
  - Nuzky 0.1.22 opens a project with a locked track or a flipped clip only to look at.
- **Eye contact for people who read a script.**
  - It now works when the script stands beside the lens. Before, it did next to nothing.
  - In one real take, the eyes are within 4° of the lens in 80 % of the frames, compared with 7 % as recorded.
  - Clips that already use it are measured again and will look different.
- **Background removal without the chair.**
  - A chair as dark as your clothes now goes out with the room.
  - It needs a 38 MB download. Outlines you already have are made once again, which takes longer than before.
- **A Nuzky account without a password.**
  - Sign in with Apple, Google or a code we email you. A password you already have keeps working.
  - If you sign in with Google, Nuzky shows your Google picture, which it downloads from Google.
- **Fewer preview copies on your disk.**
  - Nuzky makes a lighter copy of a video only when the preview needs one.
  - Copies nobody used for 30 days go by themselves.
  - So do the longest unused ones once all of them take more than 20 GB or a tenth of the free space.
- **Also new.**
  - Pictures and videos dropped on the AI panel go with your message and aren't imported into the project.
  - The AI knows 20 editing techniques, such as J and L cuts and montage, and is told to say when your footage doesn't suit one.
  - A cover opens from its tile on the timeline and closes with Done under it.
  - The switch to Reels shows only in videos long enough for them.

## Fixes

- A video is transcribed in the language spoken in it, not in the computer's. One you pick yourself always wins.
- With only a few words, or languages as close as Czech and Slovak, Nuzky still goes by the computer's language.
- Remove retakes and pauses cuts far fewer good sentences: 4 wrong cuts instead of 100 in 4 h 53 min of real talk. In return it leaves most sentences you gave up on for you or the AI to decide.
- Remove retakes and pauses no longer cuts off the start of a sentence when speech recognition missed its first words. A missed word with silence on both sides, or at the very start or end of the video, can still go.
- Exporting several timelines with captions asks about every .srt file it would replace, not only the first timeline's.
- Space plays after you click a clip on the timeline.
- Files dropped on the timeline of a Mac with a Retina display land where you let them go.
- On a Mac, choosing your first video no longer asks for the microphone, unless you set file dialogs to columns.
- **Windows**: the first file dialog opens in Videos instead of a system folder.
- **Windows**: with Delete the application data ticked, the uninstaller asks once more and then really deletes your Nuzky projects, models, voice-overs and the videos you got from your phone or YouTube. Before, it left them on the disk.
- **Linux**: the first export works on a system without a Videos folder. The AppImage used to offer a folder it couldn't write to.
- **Linux**: when the desktop has no file dialog for the Flatpak, Nuzky names the package to install.
- **Linux**: a sign-in no longer stops working after a system message Nuzky didn't know.

## Not tried yet

- **Windows and macOS.** On Windows 11 and macOS 15 we went through the first start, the intro, captions and an export, and opened a project and settings from 0.1.22, all in virtual machines. No Windows computer with a graphics card of its own has run this version. Reels without an AI were tried by hand on a Mac only and the crop not on Windows. Files dropped on the AI chat, the new eye contact and the background without the chair were tried on neither of the two.
- **Fewer preview copies** were measured on one Linux computer.
- **Sounds from ChatGPT** were made on a Mac only, never on Windows or Linux.
- **Copying projects** ran between a computer and a simulated iPhone, never with a real phone over real Wi-Fi.

## Not yet

- macOS 14, Intel Macs, Linux on ARM and Windows on ARM aren't supported.
- There's no online template library, and the phone app isn't out.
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
