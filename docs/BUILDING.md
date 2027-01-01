# Building and distributing Nuzky

Use current stable Rust (minimum 1.94, which `candle-core` needs for its NEON code on Apple Silicon), Node.js 22.12+ and the committed Cargo/npm lockfiles. A release tag builds and tests Nuzky on Linux x86_64, macOS arm64 and Windows x64. This build pipeline is not evidence that editing, playback or export has been tested on all three systems.

## Worktree dependency builds

Run `bash scripts/seed-target.sh` first in every new checkout. It clones the built dependencies of the most recently built worktree with the same build profiles, passing over those that hold only part of a build, which takes seconds and almost no disk space, so the first build compiles only the Nuzky crates. On macOS it also writes `.cargo/config.toml` with the path of Homebrew's FFmpeg 8, because cargo compiles the FFmpeg bindings and everything above them again whenever `PKG_CONFIG_PATH` changes between two commands. `scripts/setup-linux-deps.sh`, `scripts/check.sh` and `scripts/repro.py` run it too. Reuse requires the same toolchain, features and native build environment as the donor.

## Development build profile

The dev profile in `Cargo.toml` is set for many checkouts on one computer:

- There is no debug information. It made up most of every test executable and is written again on every rebuild. A panic still names its file and line; the frames of a backtrace name only functions. `CARGO_PROFILE_DEV_DEBUG=line-tables-only cargo test --workspace <name>` brings the lines back and compiles everything again, so give it a `CARGO_TARGET_DIR` of its own.
- The engine, analysis, vision, session, interchange and preview crates are optimised because they work on frames and samples. The other Nuzky crates are not: their tests take the same time either way.
- The listed macro and code generation crates only run while compiling, so optimising them costs more than it saves.

## Linux

Ubuntu 24.04:

```sh
bash scripts/setup-ubuntu-deps.sh
npm ci
npm run tauri dev
```

Ubuntu 24.04 ships [FFmpeg 6.1](https://packages.ubuntu.com/noble/libavcodec-dev). `ffmpeg-next 9.1.0` supports older FFmpeg releases, including 6.1, through build-time version detection; its crate version does not require FFmpeg 9. CI deliberately uses distribution packages here. [Upstream build notes](https://github.com/zmwangx/rust-ffmpeg/wiki/Notes-on-building) describe the native-library requirement. Local Fedora/Nobara development uses FFmpeg 8. Both routes must keep headers and runtime SONAMEs matched.

Fedora/Nobara with root:

```sh
sudo dnf install ffmpeg-free-devel alsa-lib-devel clang cmake webkit2gtk4.1-devel vulkan-loader-devel vulkan-headers glslc
npm install
npm run tauri dev
```

Without root, when FFmpeg, ALSA and WebKitGTK runtimes already exist:

```sh
bash scripts/setup-linux-deps.sh
pip install --user cmake
export PATH="$HOME/.local/bin:$PATH"
npm install
npm run tauri dev
```

If neither system Vulkan development packages nor `VULKAN_SDK` are available, the setup script downloads a pinned LunarG SDK, which links against the existing system `libvulkan.so.1`; install a working Vulkan driver separately. It generates ignored, machine-specific `.cargo/config.toml`. Rerun setup after changing your shell paths. Do not copy that config onto another machine. Export requires an FFmpeg build with the `libx264` encoder; Fedora's available codecs depend on installed packages. Check `ffmpeg -hide_banner -encoders` for `libx264` and `aac`. The export also offers HEVC with `libx265`, AV1 with `libsvtav1` and ProRes with FFmpeg's own `prores_ks`; without one of them, and without a hardware encoder in its place, that format is listed with the reason.

### Speech recognition on the GPU

On Linux and Windows, Whisper runs on the GPU through Vulkan and falls back to the CPU when ggml finds no graphics card, when the card cannot hold the model or its buffers or fails during recognition, and after a crash while it recognised on the card (`crates/analysis/src/card.rs`): the crash handler notes it in `.speech-on-graphics-card` in the models folder, and deleting that file, or Use the graphics card in Settings › Models, goes back to the card. The app uses Vulkan FP32 (`GGML_VK_DISABLE_F16=1`) because FP16 moved word times by up to 330 ms in our tests. On macOS, Whisper runs on the GPU through Metal, whose shaders whisper.cpp embeds in the binary. On an M4 Pro a 5:48 Czech recording took 45 s to recognise instead of 135 s on the CPU, with the same 522 words and word times within 35 ms. Windows has the Vulkan loader only with a graphics driver. ggml's Vulkan backend is a library of its own that links it, and ggml skips a backend that does not load: without `vulkan-1.dll`, in a virtual machine or on Microsoft Basic Display Adapter, Nuzky still starts and recognises on the CPU. On a Core Ultra 7 155H with Intel Arc graphics the same recording took 95–104 s instead of 1317 s on the CPU. 514 of the 522 words came out the same and in the same order, the text differed in three places, and 95 % of word times were within 80 ms. The Mac's result is about as far from this laptop's CPU.

On Linux and Windows whisper.cpp and ggml are shared libraries, and every ggml backend is a library ggml loads at run time (`GGML_BACKEND_DL`, Patched whisper-rs below). ggml's CPU code is built once per instruction set, from plain x86-64 and SSE4.2 to AVX2 and AVX-512 (`GGML_CPU_ALL_VARIANTS`), and ggml loads the fastest variant the processor runs. Before, ggml was built into the binary with AVX2: the 0.1.9-alpha draft, built on a runner with AVX-512, crashed with SIGILL at the first transcript on a Ryzen 7 5800X3D, and 0.1.11-alpha, built for AVX2, crashed as soon as Get set up asked ggml for its devices on a Pentium G4560 without AVX. A build for the oldest CPUs alone would have been about eight times slower: on a Core Ultra 7 155H the small model took about 180 s instead of 23.5 s for 61 s of sound on the processor.

`crates/analysis/src/ggml.rs` and `crates/analysis/link_ggml.rs` say where each install finds these libraries; `scripts/build-bundles.mjs` bundles them, and `scripts/verify-linux-bundle.sh` and `checks.yml` check them. whisper-rs-sys does not build again when a `GGML_*` variable changes, so a target that already holds a whisper.cpp build keeps it.

Build Ubuntu installers with:

```sh
node scripts/build-bundles.mjs
bash scripts/verify-linux-bundle.sh
```

The AppImage bundles FFmpeg and the native libraries collected by linuxdeploy. The `.deb` uses system FFmpeg, ALSA, GTK and WebKitGTK. The script's Debian package names target Ubuntu 24.04; do not produce a distributable Ubuntu `.deb` on Fedora. Install the Ubuntu package with `sudo apt install ./Nuzky_*.deb` so apt resolves dependencies. It also brings the recommended packages that record the screen, of which Kubuntu lacks `gstreamer1.0-tools`. Update in Nuzky installs the new release's `.deb` the same way, with `pkexec apt-get install`, which asks for the password.

For a local Fedora/Nobara AppImage, or a separate build directory:

```sh
export PATH="$HOME/.local/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target-release"
node scripts/build-bundles.mjs appimage
bash scripts/verify-linux-bundle.sh
```

The verifier extracts the AppImage without launching the GUI and checks its libraries. It is not a GUI startup test. A Nobara-built image inherits Nobara's glibc baseline and is not the release artifact for Ubuntu. Release images are built on Ubuntu 24.04; older distributions are not supported. Drivers/display services still come from the host.

### Fedora `.rpm`

The release's `.rpm` is for the current Fedora, 45, and carries an FFmpeg of its own. Fedora's FFmpeg can neither read nor write H.264 without a package from Cisco and cannot read HEVC at all, so with it a clean Fedora would not open a phone's videos. RPM Fusion's has `libfdk_aac`, which Nuzky must not ship (see Redistribution). `scripts/setup-fedora-deps.sh` therefore builds FFmpeg 8.1.3 without it, against RPM Fusion's x264 and x265, and `build-bundles.mjs` puts FFmpeg, x264 and x265 into `/usr/lib/Nuzky`, where only Nuzky loads them. Everything else comes from Fedora, by the library names the package requires, so users need no other repository.

CI builds it in Fedora's container (`.github/workflows/linux-packages.yml`), and so can you, on any system with Podman:

```sh
podman run --rm -it -v "$PWD:/src" -w /src registry.fedoraproject.org/fedora:45 bash
export CARGO_TARGET_DIR=/src/target-fedora
export PKG_CONFIG_PATH="$(bash scripts/setup-fedora-deps.sh)/lib/pkgconfig"
npm ci
node scripts/build-bundles.mjs
bash scripts/verify-linux-bundle.sh
```

Outside a container the setup script needs root and adds the RPM Fusion repository to the system. Install the package with `sudo dnf install ./Nuzky_*.rpm`, which also brings what records the screen (`gstreamer1-plugins-good` and `pipewire-gstreamer`, recommended rather than required).

Update in Nuzky downloads the new release's `.rpm`, checks its signature and installs it with `pkexec dnf install`, which asks for the password. The package itself is not signed, which `dnf` allows for a file the user names. A package needs the library versions of the Fedora it was built on. When the next Fedora is out, change the version in both containers of `linux-packages.yml`, here, in the README and in `scripts/release-notes.md`.

### Flatpak

`packaging/flatpak/app.nuzky.Nuzky.yml` builds this checkout on GNOME's runtime, whose FFmpeg has x264, x265 and SVT-AV1, so the Flatpak carries only Nuzky, whisper.cpp and ONNX Runtime. `packaging/flatpak/build.sh` writes the lists of Cargo and npm packages the build takes, since Flatpak builds without the network, builds the Flatpak and runs Flathub's own linter over all of it:

```sh
sudo dnf install flatpak flatpak-builder nodejs22 python3-aiohttp python3-tomlkit python3-pyyaml
packaging/flatpak/build.sh
flatpak install --user packaging/flatpak/build/Nuzky_*_x86_64.flatpak
flatpak run app.nuzky.Nuzky
```

The first build downloads GNOME's runtime and SDK, about 3 GB. The runtime is supported for about a year: raise `runtime-version`, and the versions of the LLVM and Node extensions with it, when a new GNOME is out.

The store page's pictures are in `packaging/flatpak/screenshots`. The metainfo links them at the commit that added them, and `build.sh` downloads them from GitHub into the Flatpak. After a change to the pictures, commit and push them first, then put that commit into the links.

The Flatpak keeps projects, models and settings in `~/.var/app/app.nuzky.Nuzky`, so it does not show the projects of another Nuzky on the computer. To move them, quit both and copy `~/.local/share/nuzky` to `~/.var/app/app.nuzky.Nuzky/data/nuzky`; media outside Videos then asks to be found once with Relink….

#### Flatpak permissions

| Permission | What for |
|---|---|
| `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc` | The window; X11 only where there is no Wayland, and there also recording the screen. X11 needs shared memory for a picture that keeps up. |
| `--device=dri` | The preview, speech recognition and hardware encoding on the graphics card. |
| `--socket=pulseaudio` | Sound, and the microphone for a voiceover. |
| `--share=network` | Model downloads, sound search, YouTube, ChatGPT and the Nuzky account, all on request, and Edit in the phone's browser. |
| `--filesystem=xdg-videos` | Exports start in Videos, and captions, chapters and credits go beside the video: through the system's dialog Flatpak lets Nuzky write only the one file the user named. |
| `--talk-name=org.freedesktop.secrets` | The ChatGPT and Nuzky account sign-ins, kept in the system's keyring. |

Everything else goes through the desktop's portals, which need no permission: opening and saving files anywhere, recording the screen on Wayland, opening web pages, the Trash and keeping the computer awake.

What the sandbox keeps from Nuzky, the app says where the user meets it:

- **Agents in the AI panel.** Claude Code, Codex, OpenCode and Gemini are programs of the computer, which a Flatpak neither sees nor starts. `flatpak override --user --talk-name=org.freedesktop.Flatpak app.nuzky.Nuzky` lets it, after a restart. That permission lets an app run anything outside its sandbox, so the Flatpak does not ask for it, and Flathub accepts it only with an exception; the AI panel and Settings › AI show the command. ChatGPT runs inside Nuzky and needs nothing.
- **The terminal's folders.** The Flatpak cannot put `nuzky` where a terminal looks. Settings › General gives a command to copy, which starts Nuzky once with access to `~/.local/bin` and writes the script there. That script starts Nuzky with `--filesystem=host --filesystem=/tmp`, as the user names the files; the app itself keeps the permissions above.
- **Agents outside Nuzky.** Their settings are hidden, so Connect becomes a command to copy, which adds `flatpak run --command=nuzky-app app.nuzky.Nuzky mcp --current` to the agent. It needs no permission: every start of the app shares `$XDG_RUNTIME_DIR/app/app.nuzky.Nuzky`, where its socket is.
- **Media dropped on the window from outside Videos.** A drop gives Nuzky only the file's place, which it does not see. A toast says to choose the file with Import media, whose dialog lets it in.
- **Paths from agents outside Videos.** `import_media` and the exports answer `FLATPAK_FOLDER` with the folder to use, and the agent's instructions name it from the start.
- **Captions beside an export outside Videos.** The export says so before it starts.

#### Flathub

`packaging/flatpak/build/flathub` holds the files Flathub takes: the manifest with the release's tag and commit in place of the checkout, both lists of packages and `flathub.json`. CI builds it with every release as the artifact `flathub-files`, and `build.sh` fails when Flathub's linter finds anything in it.

**Read Flathub's [Generative AI policy](https://docs.flathub.org/docs/for-app-authors/requirements#generative-ai-policy) before you submit it.** As of December 2026 Flathub takes no manifest that an AI wrote or helped write, wants any AI-written code in the app disclosed, and lets no AI open the pull request or write its text and replies. An AI agent wrote `app.nuzky.Nuzky.yml`, so a submission needs a manifest the maintainer wrote; this one shows what it has to do and lets the linter and CI check the result. Reviewers may also turn an app down for its short history.

Only the maintainer submits, once, after the first release with this manifest is published:

1. Fork [flathub/flathub](https://github.com/flathub/flathub) with all its branches, start a branch from `new-pr` and put the files in its root.
2. Open a pull request against `new-pr`, never `master`, titled "Add app.nuzky.Nuzky", and say in it what each permission is for (the table above). Reviewers ask their questions there, and `bot, build` makes a test build.
3. Once it is accepted, GitHub invites you to the new repository `flathub/app.nuzky.Nuzky`. Accept within a week; it needs two-factor authentication.
4. Verify the app in Flathub's Developer Portal, which gives a token to serve at `https://nuzky.app/.well-known/org.flathub.VerifiedApps.txt` or as a DNS TXT record of `_flathub.nuzky.app`.

A later release changes the tag, the commit and both lists of packages in that repository, and Flathub publishes it once merged. Flathub builds the branch `stable`, by which Nuzky knows that Flathub updates it and never looks for updates itself. `build.sh` builds the branch `github`, whose copies look for a newer release and offer its `.flatpak`.

### Mageia 10 `.rpm`

Mageia 10 ships FFmpeg 7.1 with `libx264` in its `tainted` repository. Enable `tainted` (`urpmi.update` or the Mageia Control Center), then:

```sh
urpmi rust cargo clang lib64clang-devel cmake lib64ffmpeg-devel \
  lib64webkit2gtk4.1-devel lib64gtk+3.0-devel lib64soup3.0-devel lib64alsa2-devel lib64dbus-devel \
  vulkan-headers lib64vulkan-loader-devel glslc
npm ci
node scripts/build-bundles.mjs
bash scripts/verify-linux-bundle.sh
urpmi ./target/release/bundle/rpm/Nuzky-*.rpm
```

`lib64ffmpeg-devel` must come from `tainted`, like the installed `lib64avcodec61`, so the headers match the libraries and export has `libx264`.

On a host with `rpm` whose `/etc/os-release` names neither Debian, Ubuntu nor Fedora, `build-bundles.mjs` builds only an `.rpm`, linked against the system's FFmpeg like the `.deb`; it installs only where the FFmpeg it was linked against is. The release's `.rpm` is Fedora's, so such a package does not update itself: Update says it could not install the update, and you build it again.

Mageia packages rustfmt and clippy apart from Rust, and `checks.yml` runs both on a pull request that changes something Rust reads:

```sh
urpmi rustfmt clippy
```

The UI flows of `scripts/repro.py` and `scripts/fixtures.sh`, which prepares the media of the ignored tests, also need these:

```sh
urpmi gamescope python3-xlib python3-pillow python3-numpy espeak-ng yt-dlp
```

Some engine tests cannot make their fixtures with Mageia 10's FFmpeg and fail: its `libx265` encodes only 8-bit pictures and its `scale` filter has no `out_color_matrix=bt2020nc`, which `qa_describe`, `qa_proxy` and the HDR tests of `qa_video` use. The HDR and 10-bit paths are therefore not tested on Mageia. The `heic` flow fails there too: it makes an HLG photo, and its reference is `ffmpeg`'s own picture of the file, which FFmpeg 7.1 draws as one tile. Nuzky joins the tiles with FFmpeg 7.1 but shows a rotated or mirrored HEIC photo as stored, because FFmpeg reads the rotation and mirroring of a tile grid only from 8.0 on.

### Arch Linux and Omarchy

Arch ships FFmpeg 9 with `libx264`, and Nuzky builds against it as it is:

```sh
sudo pacman -S --needed base-devel rustup nodejs npm clang cmake ffmpeg webkit2gtk-4.1 alsa-lib \
  vulkan-headers vulkan-icd-loader shaderc
npm ci
node scripts/fetch-onnxruntime.mjs
npm run tauri dev
```

The UI flows of `scripts/repro.py` and `scripts/fixtures.sh` also need these. Arch ships `WebKitWebDriver` only in `webkitgtk-6.0`, and the flows drive Nuzky's WebKitGTK 4.1 with it:

```sh
sudo pacman -S --needed gamescope python-xlib python-pillow python-numpy espeak-ng yt-dlp webkitgtk-6.0
```

On Omarchy 4.5 with an AMD Radeon RX 6800 XT, the debug build and the `home`, `edit`, `export` and `first-run` flows passed, and with WebKitGTK 2.54 also `setup_captions`, `share`, `toolbar` and `corrections`. Arch installs only the locales enabled in `/etc/locale.gen`, so `setup_captions`, which starts Nuzky in Czech, makes `cs_CZ.UTF-8` for its run with `localedef`. The ignored tests have not been run on Arch.

Nuzky isn't in the AUR yet, so on Arch users install the `.AppImage` or the `.flatpak`, with the packages the [README](../README.md#install) names. The package is prepared: `packaging/aur/nuzky-bin/PKGBUILD` repackages the release's AppImage, and once it is published, `yay -S nuzky-bin` or Install › AUR in Omarchy's menu will install it. Agents will then get `/opt/nuzky/usr/bin/nuzky-app` as the MCP command, which stays the same across updates.

`.github/workflows/aur.yml` is meant to put each published release into the AUR. It has failed for every release so far with `Permission denied (publickey)`: the AUR does not know the key yet. When the first run passes, name the AUR again in the README and in `docs/AUTOMATION.md`. To fix the PKGBUILD for a version already out, raise `pkgrel` in a pull request and, once it is merged, run the workflow by hand with that release's tag. Its `AUR_SSH_PRIVATE_KEY` secret is the private half of an SSH key whose public half is in the AUR account that maintains `nuzky-bin` (My Account › SSH Public Key).

## macOS, Apple Silicon

Install Xcode command-line tools (`xcode-select --install`), Rust and Node, then:

```sh
brew install ffmpeg@8 ffmpeg-full pkg-config cmake flock
export PATH="$(brew --prefix ffmpeg-full)/bin:$PATH"
bash scripts/seed-target.sh
npm ci
npm run tauri dev
```

The engine tests draw frame numbers with FFmpeg's `drawtext`, which Homebrew's `ffmpeg` and `ffmpeg@8` lack, so the keg-only `ffmpeg-full` comes first on `PATH`. Keep it in the terminal for manual tests.

Use the [versioned Homebrew formula](https://formulae.brew.sh/formula/ffmpeg@8) so a future `brew ffmpeg` upgrade does not silently change the FFmpeg major version. CI installs plain `ffmpeg` from the Homebrew metadata of the `macos-15` runner image. Current Homebrew has no bottles for macOS 15, so updating Homebrew on that runner would build FFmpeg and its dependencies from source. GitHub retired the arm64 `macos-14` runner in November 2026.

If every C link fails with `ld: tapi error: malformed file … libSystem.tbd … unknown architecture arm64e.x1-macos`, the selected Xcode is older than the Command Line Tools SDK the compiler picks (Xcode 26 on macOS 27). Update Xcode, or give the toolchain its own SDK: `export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"`. Switching to the Command Line Tools 27 instead builds in debug, but its `strip` with the macOS 27 SDK and the 14.0 deployment target writes proc-macro libraries that dyld rejects (`mis-aligned LINKEDIT string pool`), so release builds fail.

Installing `ffmpeg-full` upgrades shared Homebrew libraries such as x265; run `brew linkage --test` afterwards and `brew upgrade` any formula it reports, then rebuild Nuzky. On macOS the app keeps data in `~/Library/Application Support/nuzky` and cache in `~/Library/Caches/nuzky` regardless of `XDG_DATA_HOME`/`XDG_CACHE_HOME`; isolate a manual run with `HOME=<test dir>` plus `XDG_RUNTIME_DIR`.

```sh
node scripts/build-bundles.mjs
```

The script builds the app, copies its non-system libraries into it with `scripts/bundle-macos-libs.py` and makes the dmg. Finder lays out the dmg's window, the background from `src-tauri/dmg` with Nuzky and an Applications link beside it, so the build needs a logged-in macOS session and asks once for permission to control Finder; it stops while another disk named Nuzky is mounted, because Finder would lay out that one instead. Copy the app out of the mounted image into Applications. End users do not need Homebrew for these prepared bundles. A raw `npm run tauri build` does not run this relocation step and still requires the build machine's Homebrew libraries.

The deployment minimum is macOS 15: the Homebrew bottles CI bundles on the `macos-15` runner are built for macOS 15, and dyld refuses them on an older system.

### Signing and notarization

`build-bundles.mjs` signs ad-hoc and never notarizes. Gatekeeper blocks such a download until the user clicks Open Anyway in System Settings → Privacy & Security, as the release notes then say.

```sh
node scripts/sign-macos.mjs
```

With the Apple variables below, `sign-macos.mjs` signs the app in that dmg again with the Developer ID and notarizes it. Never change a signed or notarized app afterwards.

The app has one entitlement, `com.apple.security.device.audio-input` in `src-tauri/Entitlements.plist`, without which the hardened runtime gives a voiceover only silence; `src-tauri/Info.plist` says why it asks for the microphone, and macOS asks the user the first time the voiceover panel opens. It needs no other: WebKit runs JavaScript in its own processes, Nuzky sends no Apple Events, its keychain items are in the login keychain, and every library it loads carries the same signature. The hardened runtime lets the app load only libraries signed by the same team, so `NUZKY_ONNXRUNTIME` cannot point a signed app at another ONNX Runtime.

The maintainer adds these repository secrets in GitHub under Settings → Secrets and variables → Actions:

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | The Developer ID Application certificate with its private key as a `.p12` file, encoded with `base64 -i certificate.p12 \| pbcopy`. Only the Account Holder can create the certificate: Xcode → Settings → Accounts → Manage Certificates → + → Developer ID Application. Export it from Keychain Access, My Certificates, with Export → Personal Information Exchange (.p12). |
| `APPLE_CERTIFICATE_PASSWORD` | The password you gave the `.p12` file. |
| `APPLE_SIGNING_IDENTITY` | The certificate's name, `Developer ID Application: <name> (<team ID>)`, as `security find-identity -v -p codesigning` prints it. |
| `APPLE_ID` | The email address of the Apple Account in the developer team. |
| `APPLE_TEAM_ID` | The 10-character team ID from the Membership details at developer.apple.com/account. |
| `APPLE_APP_PASSWORD` | An app-specific password from account.apple.com → Sign-In and Security → App-Specific Passwords. |

`APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD` go together, and so do `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD`. Both groups need `APPLE_SIGNING_IDENTITY`. Without the notarization group, the dmg is signed but not notarized, and Gatekeeper still blocks it. Locally, export the variables and run the script after `build-bundles.mjs`. Without `APPLE_CERTIFICATE`, it uses the identity from your own keychain.

Sign the builds you use yourself with the Developer ID too. Nuzky keeps the Sign in with ChatGPT tokens in the login keychain, and macOS lets an app read an item without asking only when it has the signature of an app the item already allows. An ad-hoc signature is the hash of one build, so every new ad-hoc build asks for the keychain password the first time it reads the tokens. A Developer ID signature names the team, so the next Developer ID build reads them without asking. The first Developer ID build after an ad-hoc one asks once; Always Allow ends that.

```sh
node scripts/build-bundles.mjs
APPLE_SIGNING_IDENTITY="Developer ID Application: <name> (<team ID>)" node scripts/sign-macos.mjs
```

`codesign` takes the key from the login keychain and asks once for access to it; Always Allow ends that too. Without the notarization variables the dmg stays not notarized, which does not matter for your own copy: macOS checks notarization only for downloaded files. Quit Nuzky, move the old copy in Applications to the Trash and copy the new one from the dmg. `codesign -dv /Applications/Nuzky.app` shows `TeamIdentifier=<team ID>`.

`ci.yml` runs `sign-macos.mjs` in the `sign-macos` job, on a fresh machine after the build job. The build job runs the build code of every Rust and npm dependency. Such code could read the environment of another process of the same user, or leave behind a process, a changed `PATH` or a changed script for a later step, so the secrets never reach the build's machine. Keep them out of `build-bundles.mjs` for a second reason: the Tauri CLI reads the same names and would sign and notarize the app itself before the libraries are relocated. With the secrets set, every macOS build is signed and notarized, including the build on each push to `main`. A wrong certificate or an expired password then fails `main` before it can fail a release.

To check a notarized dmg on a Mac:

```sh
xcrun stapler validate Nuzky_<version>_aarch64.dmg
spctl -a -vv -t open --context context:primary-signature Nuzky_<version>_aarch64.dmg
hdiutil attach Nuzky_<version>_aarch64.dmg
spctl -a -vv /Volumes/Nuzky/Nuzky.app
codesign --verify --deep --strict --verbose=2 /Volumes/Nuzky/Nuzky.app
hdiutil detach /Volumes/Nuzky
```

`stapler` prints `The validate action worked!`, and both `spctl` commands print `accepted` and `source=Notarized Developer ID`. An ad-hoc build prints `rejected` instead. `build-info-darwin.txt` names the result on its `macOS signature:` line.

`release.yml` reads that line. When it says `Developer ID, notarized and stapled`, the draft's notes leave out the macOS line about Open Anyway. A rerun writes the draft's notes again and drops edits made on GitHub, so change the text in `scripts/release-notes.md`. The README is not generated and says the dmg is notarized, so a release whose dmg is not notarized also changes what the README says about macOS.

### Homebrew

Users install the app with `brew install nuzkyapp/tap/nuzky`. The cask is `packaging/homebrew/nuzky.rb`, and `nuzkyapp/homebrew-tap` holds a copy with the release's version and the dmg's checksum. It says `auto_updates true`, so `brew upgrade` leaves Nuzky to its own updater. `brew uninstall --zap nuzky` moves the caches to the Trash and leaves the data folder, which holds the projects. The cask also links the `nuzky` command; `homebrew.yml` leaves that out for a version before 0.1.22, which has none.

`.github/workflows/homebrew.yml` puts each published release into the tap. To fix the cask for a version already out, change it in a pull request and, once it is merged, run the workflow by hand with that release's tag. Its `HOMEBREW_TAP_SSH_PRIVATE_KEY` secret is the private half of a deploy key with write access in the tap (Settings › Deploy keys); the `nuzkyapp` organization allows deploy keys for it. Homebrew's own cask repository takes a cask its author submits once the repository has 225 stars, 90 forks or 90 watchers.

## Windows x64

Install Rust with the MSVC toolchain, Node 22, Visual Studio 2022 Build Tools with **Desktop development with C++** and the Windows SDK. Install LLVM x64 and CMake if missing, FFmpeg's command-line tools, which the tests and UI flows run, and OpenSSL, whose command makes the RSA key the ChatGPT sign-in tests sign with; put `C:\Program Files\OpenSSL-Win64\bin` on your `PATH` if its installer did not:

```powershell
winget install LLVM.LLVM
winget install Kitware.CMake
winget install Gyan.FFmpeg
winget install ShiningLight.OpenSSL.Light
```

Open a fresh PowerShell terminal at the repository root:

```powershell
./scripts/setup-windows-deps.ps1
npm ci
cargo test --workspace --locked
npm run tauri dev
```

Every PowerShell that builds or runs Nuzky needs the variables the setup script sets, so run it again in a new terminal. GitHub's Windows 2022 image already provides LLVM, CMake and MSVC. The setup script downloads a pinned BtbN month-end GPL shared build of FFmpeg. BtbN retains month-end assets for two years; renew this pin before September 2028. Do not replace it with a floating `latest` URL. For Whisper on the GPU it installs the LunarG Vulkan SDK with `copy_only=1` into the build dependencies, where it sets no environment variables and registers no layers; Windows lists it under the user's installed apps.

The UI flows run on Windows too, with Python 3, `python -m pip install pillow numpy`, eSpeak NG (`winget install eSpeak-NG.eSpeak-NG`, its folder on `PATH`), which the style flows speak with, and the media from `scripts/fixtures.sh` (run it in Git Bash, or copy `tmp-test` from another machine): `python scripts/repro.py <flow>` in the PowerShell where the setup script ran. The app's window opens on the desktop, so run them where nobody works. `screen_recording` records that desktop and moves its pointer.

```powershell
node scripts/build-bundles.mjs
```

The script puts each FFmpeg DLL next to `nuzky-app.exe` in the NSIS installer. This lets the Windows loader resolve FFmpeg before Rust starts, without a runtime PATH change or a machine-wide FFmpeg installation. Tauri also bundles the Visual C++ runtime; its default WebView2 installer downloads the runtime if missing, so first installation may require internet. The installer is not Authenticode signed and can trigger SmartScreen.

The uninstaller keeps the user's data. With **Delete the application data** checked it first asks, with No as the default, as `%APPDATA%\nuzky` holds the projects, the voice-overs and the videos from the phone or YouTube; Yes deletes that folder and the cache in `%LOCALAPPDATA%\nuzky` (`src-tauri/windows-installer.nsh`). An update and a silent uninstall never delete them.

## Hardware encoding on Linux

AMD and Intel graphics encode H.264 and HEVC through VA-API (`crates/engine/src/vaapi.rs`), after NVENC and Quick Sync were tried. Ubuntu's, Arch's and GNOME's FFmpeg have it, and `scripts/setup-fedora-deps.sh` builds it into the `.rpm`'s. The driver is the system's: `mesa-va-drivers` or Intel's `intel-media-va-driver` on Ubuntu, which brings both with `libva2`, and Flatpak's own for the Flatpak, Intel's included. Fedora builds Mesa without the H.264 and HEVC encoders; RPM Fusion's `mesa-va-drivers-freeworld` has them.

- **What the drivers get wrong.** AMD's writes other HEVC parameter sets than the ones FFmpeg puts at the front of the file, so Nuzky takes those of the first packet; with FFmpeg's the whole picture is garbage. Mesa 25.2 with FFmpeg 6.1 also gives 1080p HEVC 1088 rows, so Nuzky writes the crop itself. Before it offers a VA-API encoder for a size, it encodes a few frames and compares the file's picture with the one it drew (`check_picture` in `export.rs`), and without a match it exports in software.
- **The AppImage's libva.** FFmpeg does not start without libva, so the AppImage carries Ubuntu's. libva loads only drivers no newer than itself, and on a newer system there was none: 1.20 refuses Mesa built for 1.24. `src-tauri/src/system_libva.rs` therefore starts the app once more with the system's libva where there is one.

Tried on a Radeon RX 6800 XT: with Mesa 26.3 and FFmpeg 9 on Arch, with Mesa 25.2 and FFmpeg 6.1 in an Ubuntu 24.04 container, and FFmpeg itself in GNOME's runtime. Intel graphics have not been tried; where FFmpeg does not open Intel's usual encoder, Nuzky asks for the low-power one, the only one on newer chips.

## What ffmpeg-sys-next actually reads

Inspected `~/.cargo/registry/src/*/ffmpeg-sys-next-9.1.1/build.rs`, particularly `main()` and `link_to_libraries()`:

- `FFMPEG_DIR` selects a prebuilt prefix with `include/` and `lib/` (or `lib/amd64` or `lib/x64` for x86_64). It takes precedence over vcpkg and pkg-config. Use it on Windows.
- Otherwise the crate tries vcpkg, then probes `libavutil`, the enabled components and `libavcodec` through pkg-config. `PKG_CONFIG_PATH` works. `FFMPEG_PKG_CONFIG_PATH` is not read.
- Dynamic linking is the default. The Cargo `static` feature sets `CARGO_FEATURE_STATIC`; do not set that internal variable manually. The `build` feature invokes the crate's FFmpeg source build instead of these prebuilt paths. Nuzky enables neither.
- `LIBCLANG_PATH` locates libclang for bindgen. `BINDGEN_EXTRA_CLANG_ARGS` can supply missing compiler include paths (used by the no-root Linux setup). These are bindgen inputs, not FFmpeg runtime paths.
- Build-time discovery does not arrange runtime loading. AppImage collection, macOS relocation and Windows DLL placement above are separate required steps.

## Patched whisper-rs

The root `Cargo.toml` takes whisper-rs and whisper-rs-sys from the branch `regions-0.15.0` of [nuzkyapp/whisper-rs](https://github.com/nuzkyapp/whisper-rs), pinned by commit, instead of crates.io. That branch is whisper-rs's commit `7558e1b`, from which whisper-rs 0.16.0 and whisper-rs-sys 0.15.0 with whisper.cpp 1.8.3 were published, plus the feature `dynamic-backends` (the branch `nuzky-0.15.0`) and a patch of whisper.cpp for `WhisperState::decode_region`. In whisper-rs-sys it builds whisper.cpp and ggml as shared libraries, every backend with `GGML_BACKEND_DL` and on x86 every CPU variant, installs them into one directory and names it as `DEP_WHISPER_LIB_DIR`; 0.15.0 builds ggml statically with `BUILD_SHARED_LIBS=OFF`, which `GGML_BACKEND_DL` does not allow. In whisper-rs it leaves out `SystemInfo` and the `vulkan` module, which call the CPU and Vulkan backends directly: MSVC refuses to link a program whose code names functions of a library it does not link, even when nothing calls them. Nuzky enables the feature on Linux and Windows (`crates/analysis/Cargo.toml`).

`decode_region` lets `crates/analysis/src/windows.rs` recognise several stretches of speech from one run of Whisper's encoder: the next `full` call decodes one part of the audio encoded before, and the decoder does not hear the parts it is told to leave out. whisper.cpp has nothing like it: `audio_ctx` shortens what the encoder hears, which makes the models loop, and every `whisper_full` encodes anew. whisper-rs-sys's build script applies `sys/patches/decode-region.patch` to its copy of `src/whisper.cpp`, where whisper.cpp stays the upstream submodule. For another whisper.cpp version, apply the patch there, solve what conflicts and write it again with `git -C sys/whisper.cpp diff > sys/patches/decode-region.patch`; `cargo test --workspace -- --ignored phrases_in_one_window` says whether it still works. When a whisper-rs release has both, move to that release and delete the patch.

## Patched wgpu

The root `Cargo.toml` takes wgpu and its crates from the branch `nuzky-30.0.1` of [nuzkyapp/wgpu](https://github.com/nuzkyapp/wgpu), pinned by commit, instead of crates.io. That branch is wgpu's tag `v30.0.1` plus one commit, wgpu's own fix [gfx-rs/wgpu#10124](https://github.com/gfx-rs/wgpu/pull/10124). Every crate from the wgpu repository is patched, because patching wgpu-hal alone brings in a second naga and wgpu-types.

wgpu-core creates an empty bind group layout for every device, and wgpu-hal 30.0.1 gives it a Vulkan descriptor pool with no pool sizes, which Vulkan allows only since 1.3.215. Intel's older Vulkan driver for Core graphics crashes on it: in a user's crash dumps, `igvk64.dll` 31.0.101.2112 with a Pentium G4560 (HD Graphics 610) closed Nuzky a few seconds after every start, before the preview showed anything ([gfx-rs/wgpu#9845](https://github.com/gfx-rs/wgpu/issues/9845)). [gfx-rs/wgpu#10985](https://github.com/gfx-rs/wgpu/pull/10985) asks for the fix in wgpu 30. When a wgpu release has it, move to that release and delete the naga and wgpu entries from `[patch.crates-io]`, keeping whisper-rs's.

## ONNX Runtime

Covers (`crates/vision`) run their models with ONNX Runtime, which Nuzky opens at run time and never links (`ort` with `load-dynamic`). `ort`'s default, pyke's prebuilt static library, needs AVX2: linked into `nuzky-app` it stopped the app before `main` on CPUs without AVX2, checked under `qemu-x86_64-static -cpu Nehalem`. Microsoft's official build picks its CPU kernels at run time and runs there, so that is what ships.

`node scripts/fetch-onnxruntime.mjs` fetches Microsoft's official build into the build dependencies. The Linux and Windows setup scripts, `scripts/check.sh`, `scripts/repro.py`, CI and `build-bundles.mjs` run it; on macOS and Ubuntu run it once after `npm ci`. Debug builds load the library from there, release builds only from their own install.

Microsoft publishes the same versions of its official build as release archives of [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime/releases), which Nuzky downloaded until that repository started answering 404 on 17 November 2026. To return to them, revert the commit that moved `scripts/fetch-onnxruntime.mjs` to NuGet, which brings back a pin per system with its archive's SHA-256 and the extraction with `tar`, then set `VERSION` there and `RUNTIME_VERSION` in `crates/vision/src/runtime.rs` to the release you pin.

The phone app (`mobile/`) is the exception. Microsoft's build for iOS, in the same NuGet package, is a static library and iOS apps do not open libraries of their own at run time, so `ort` links it there (`crates/vision/Cargo.toml`): `node scripts/fetch-onnxruntime.mjs ios` unpacks the framework and `scripts/ios/build-engine.sh` puts it into the engine's library with its `LICENSE` and `ThirdPartyNotices.txt` in the app's `licenses/onnxruntime/`.

`NUZKY_ONNXRUNTIME=<file>` replaces the lookup, for packagers and release builds run outside an install. When the library cannot load, the app works as before and the cover tools answer `VISION_UNAVAILABLE` with the reason, before any model is downloaded. Telemetry, which Microsoft's Windows build turns on by default, is switched off as it loads. The library adds about 4 MB to the NSIS installer, 7–9 MB to the AppImage and deb and 11 MB to the dmg (compressed sizes of the library); the executables do not grow.

Only CI or real hardware shows the macOS relocation and signing with the extra library, the NSIS layout and Windows on a CPU without AVX.

## The nuzky command

Every installer brings `nuzky`, and all of them start the app's own program as `nuzky-app cli`, which runs `crates/cli`. A second program would have added its own copy of the engine, fonts and stickers to each installer and could have been of another version. `crates/cli/src/command.rs` says how it gets into the terminal:

- **`.deb`, `.rpm`, Flatpak, macOS.** `packaging/command/nuzky`, a script that finds the app beside itself: `/usr/bin/nuzky`, `/app/bin/nuzky` and `Nuzky.app/Contents/Resources/bin/nuzky`. In the macOS app it is a resource, as `codesign` keeps the signature of a script beside the program in extended attributes, which the update's archive loses. Homebrew links it, and Settings links it from `/usr/local/bin`.
- **AppImage and Flatpak on the computer.** `~/.local/bin/nuzky`, a script Nuzky writes when asked. AppImages start in their own folder, so Nuzky goes back to the one the user was in, which `PWD` still names, first.
- **Windows.** `bin\nuzky.exe` (`crates/launcher`), since a terminal neither waits for a program made for a window nor shows what it says. It has a folder of its own because everything beside `nuzky-app.exe`, such as FFmpeg's DLLs, would otherwise be on `PATH` too. The installer runs `nuzky-app.exe installed`, which adds that folder to the end of the user's `PATH`, and the uninstaller `nuzky-app.exe uninstalling` (`src-tauri/windows-installer.nsh`). NSIS itself would cut a long `PATH` off. A folder the user took out of `PATH` stays out after an update.
- **AUR, not published yet.** `PKGBUILD` writes `/usr/bin/nuzky`.

Nuzky knows its own scripts by their second line, so keep it the same in all of them. `ci.yml` and `linux-packages.yml` install or unpack every package and run the command with `scripts/check-command.sh`, on Windows also in a real console (`scripts/check-windows-command.ps1`).

## CI, release and remaining platform checks

GitHub scans every pull request that is not a draft for secrets (`secrets.yml`) and runs the Linux checks, the audits of changed dependencies and the check without AVX2 in `checks.yml`. The Rust tests run in the parts of `scripts/test-part.sh` on machines of their own, beside one that does the rest; branch protection waits for the job `Checks`, which passes only when all of them did; the jobs `Phone app` and `Account server`, which a pull request runs only when it changes what they check and `main` always runs, do not hold up a merge. On a pull request that changes only files Rust does not read, as `scripts/rust-affected.sh` lists them, the Rust checks are left out; `main` always runs them. `advisories.yml` audits every dependency daily, so a new advisory does not fail pull requests that leave the packages alone. `scripts/check.sh` adds the tests with media and models and the UI flows, and passes locally on the release tag's commit before the release is published. `ci.yml` builds and tests macOS and Windows on `main`, on Windows with the tests in parts too, one run at a time, where of the merges that come meanwhile only the newest is tested, as in `checks.yml`. It also runs on request (`gh workflow run ci.yml --ref <branch>`) and from `release.yml`. A rerun of `release.yml` replaces both drafts' assets and notes but refuses to modify either if one has been published.

Installed copies read `releases/latest/download/latest.json` at most once a day. GitHub serves that address from the newest published release that is not a prerelease, so publishing the draft is what announces a version; drafts and prereleases are never announced. Anonymous requests to a private repository get 404, so the repository must be public before the first public release, or installed copies never hear of an update. To take back a bad release, turn it back into a draft or mark it as a prerelease; the address then points at the previous one. Then run `homebrew.yml` by hand with the previous release's tag, as the Homebrew tap still names the one taken back. A package manager that updates Nuzky itself can set `NUZKY_NO_UPDATE_CHECK=1`; Nuzky then never checks.

Go back to an earlier version offers the three versions before the installed one that have a file in `src/whats-new/`, and reads `releases/download/v<version>/latest.json` of the one chosen. So keep that file only for published versions, and keep the assets of old releases: a release turned back into a draft or deleted can no longer be gone back to. One marked as a prerelease still can.

`retry.yml` runs the jobs that lost their machine again, each at most twice (`scripts/retry-lost-jobs.mjs`). When other jobs of the run failed by themselves, it runs the lost ones again one after the other, as GitHub reruns either one job or all that failed, and the real failures stay in the run. A failed step, a job over its time limit and a run someone or `concurrency` cancelled are never run again. `node scripts/retry-lost-jobs.mjs <run id> --dry-run` says what it would do.

The CI runs the Rust tests through `scripts/watch-tests.mjs`. A test in which nothing used the processor for 3 minutes is stuck, and so is one that takes over 20 minutes; the slowest working one takes 11 on Windows. It fails with its name and with where every thread of its program and of the programs that one started stands, and the test programs after it still run.

Linux's `ldd` and extraction check cannot substitute for testing the installers (step 4 below); a system nobody tested is named as untested in the release notes. If a target compiler exposes a platform-specific API issue, the owning engineer must fix it before release; CI does not skip failing platforms. CLI commands and tests that spawn the external `ffmpeg` executable still need it on PATH; only its libraries are shipped to end users.

## Releasing a version

Only the maintainer tags and publishes. The drafts stay invisible until they are published, so the local gate and the installer tests run beside the tag's build, not before it, and a release waits only for the longer of them. A release, `v0.1.0-alpha` included, goes in this order:

1. **Version and notes.** A pull request sets the version in `src-tauri/tauri.conf.json` and `Cargo.toml` (then `cargo update --workspace`) and runs `npm version <version> --no-git-tag-version` for `package.json` and its lockfile; `cargo test` fails when one is missed. The phone app has a version of its own, which this leaves alone (see [Releasing the phone app](#releasing-the-phone-app)). It rewrites `scripts/release-notes.md`, which becomes the draft's text, so finish the notes here, and copies their What's new and Fixes into `src/whats-new/<version>.md` under a `date:` line with the day of the release, for What's new in the app; `scripts/whats-new.test.mjs` fails when the two differ. What's new is written in points, never paragraphs: a feature is `- **Name.**` with its points under it as `  - ` lines, each one thing the user can do or should know in at most 150 characters, about four to a feature, and small things share one feature called Also new. Its required checks pass before the merge.
2. **Tag.** As soon as it merges, the maintainer runs `git tag v<version> <merge commit>` and `git push origin v<version>`. `release.yml` stops unless the tag is `v` plus the app version, builds and tests on all three systems and creates both drafts with the files below. Watch the merge commit's checks on `main` as well, and look at the last run of `advisories.yml`: a dependency audit that fails there also fails every pull request that changes the packages.
3. **Local gate.** While the tag builds, `scripts/check.sh` runs on the tag's commit, in the background. When it or a later step finds something the release must not carry, cancel the tag's run (`gh run cancel <run>`) at once, fix it in a pull request, delete the unpublished tag and any drafts it made, and tag the new merge commit.
4. **Installers.** The Linux installers are ready about 15 minutes after the tag, long before the drafts, which wait for the slowest job: take them from the run with `gh run download <run> -n nuzky-ubuntu-24.04`, and the `.rpm` and Flatpak with `-n nuzky-fedora` and `-n nuzky-flatpak`, and test them right away. The maintainer installs the draft's installers on a clean machine of each system and tests importing a phone video, preview with sound, H.264/AAC export and captions, the macOS app with Homebrew absent and Windows with no FFmpeg on PATH. On macOS, a notarized app opens after one question whether to open an app from the internet, and an app that is not notarized opens with Open Anyway. On Windows, More info → Run anyway starts it. Both match the draft's notes, and the foot of the home screen's sidebar shows the new version.
5. **Third-party source.** The `reuse-third-party-source` job copies the archives that did not change to `third-party-source-<version>`, and its run summary names the rest with the build-info lines that changed. The maintainer collects those and attaches them, as Redistribution below describes, so the draft carries all four beside Fedora's, which CI collects itself.
6. **Publish.** Once the local gate has passed, publish the draft as a regular release, with "Set as a pre-release" off and "Set as the latest release" on. Installed copies and `update-notice.yml` read `releases/latest`, which GitHub never points at a prerelease, so an alpha published as a prerelease would never be announced. The `-alpha` in the version already says what it is. At the same time, publish `third-party-source-<version>` with "Set as a pre-release" on; it must never become the latest release.
7. **Announcement.** On publishing, `update-notice.yml` reads `latest.json` as an installed copy does and fails, which GitHub reports by email, unless it shows the new tag. `homebrew.yml` puts the new version into the Homebrew tap and fails the same way when it cannot. `aur.yml` does the same for the AUR, but fails until the package exists there (see [Arch Linux and Omarchy](#arch-linux-and-omarchy)).

A change to the notes alone needs neither a new tag nor another gate: edit the version draft's text (`gh release edit v<version> --notes-file <file>`). A rerun of the release job puts the tag's `scripts/release-notes.md` back.

The updater uses `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Only the release job uses these secrets. The maintainer keeps a backup outside GitHub: losing the key means installed copies can never update themselves again and need a manual reinstall. The public key is in `src-tauri/tauri.conf.json`.

### Release files

The version draft carries these eight files. Their names change only with the version, so the website can link to them:

| File | What |
|---|---|
| `Nuzky_<version>_aarch64.dmg` | macOS 15 or newer, Apple Silicon |
| `Nuzky_<version>_aarch64.app.tar.gz` | the notarized app the macOS updater installs |
| `Nuzky_<version>_x64-setup.exe` | Windows x64 installer |
| `Nuzky_<version>_amd64.AppImage` | Linux x86_64 |
| `Nuzky_<version>_amd64.deb` | Ubuntu 24.04; it needs that release's FFmpeg libraries, such as `libavcodec60`, which Ubuntu 26.04 doesn't have |
| `Nuzky_<version>_x86_64.rpm` | Fedora 45 |
| `Nuzky_<version>_x86_64.flatpak` | any Linux distribution with Flatpak; it gets GNOME's runtime from Flathub |
| `latest.json` | the version and update packages with their signatures |

GitHub shows each file's SHA-256 on the release page and provides Nuzky's own source as the tag's Source code archives. The separate source draft carries `build-info-darwin.txt`, `build-info-linux.txt`, `build-info-fedora.txt` and `build-info-win32.txt`, and the source of the `.rpm`'s FFmpeg, x264 and x265.

Installed copies offer a version when it is newer by semver precedence, so `0.1.1-alpha` follows `0.1.0-alpha`, as `0.1.0-alpha.2` or `0.1.0-beta.1` would. The `.deb` carries the same version, and Debian reads what follows the `-` as a package revision. apt orders the alphas and betas the same way, but takes a plain `0.1.0` for older than `0.1.0-alpha` and installs it over an alpha only with `--allow-downgrades`. Number the first release without a suffix `0.2.0` or later.

## Releasing the phone app

The phone app has its own version and goes to the stores on its own days: a release of the computer app does not raise it, and a release of the phone app needs none on the computer. Both are built from `main` with the same engine. A project file names the engine's version, the workspace's in `Cargo.toml`, on both.

1. **Version and notes.** A pull request sets the same version in `expo.version` in `mobile/app.json` and in `crates/mobile/Cargo.toml` (then `cargo update --workspace`), three numbers without a suffix, as the stores take no other; `scripts/repo-rules.test.mjs` fails when the two differ. A version in a store can only go up. What the version brings to the phone goes into `mobile/whats-new/<version>.md`, written as the files in `src/whats-new/` are: look through the computer's notes since the last phone release for what the phone got too, and say it in the phone's words. `scripts/whats-new.test.mjs` fails when the file is missing.
2. **Tag.** The maintainer tags the merge commit `mobile-v<version>`, which starts no workflow and names the source the build came from. The GitHub release of that tag, which carries the FFmpeg source [STORE.md](mobile/STORE.md) asks for, is published with "Set as a pre-release" on: as the latest release it would hide the computer app's `latest.json`, and installed copies would find no update.
3. **Build and submit.** From that commit, `bash scripts/ios/testflight.sh` and `bash scripts/android/play.sh`, as [mobile/README.md](../mobile/README.md) describes; [STORE.md](mobile/STORE.md) lists what to do before submitting.

## Redistribution

Nuzky is GPL-3.0-or-later. FFmpeg with x264 is a GPL combination; use GPL shared builds, never BtbN's `nonfree` variant or a build with `libfdk_aac`. The export formats add no library to the installers: Ubuntu's, Homebrew's and BtbN's FFmpeg already link x265 (GPL-2.0-or-later) and SVT-AV1 (BSD-3-Clause-Clear with the Alliance for Open Media patent licence), both compatible with GPL-3.0, and ProRes is FFmpeg's own code (LGPL-2.1-or-later). Hardware encoders are reached through the system or the graphics driver, which is never bundled; FFmpeg holds only their headers and loaders under the MIT licence. See [FFmpeg's licensing guidance](https://ffmpeg.org/legal.html). Patent permissions are separate from copyright licences.

Before publishing a draft, preserve the exact FFmpeg and transitive library versions, their licence/copyright notices, and complete corresponding source including patches and build scripts. Attach it to `third-party-source-<version>`; a link to upstream's latest branch or a list of versions is insufficient. Nuzky's own source is the Source code archive of the version tag. Each `build-info-<platform>.txt` names the exact FFmpeg its installer carries with a link to that source, and the ONNX Runtime archive with its source commit.

After the release job, `reuse-third-party-source` (`release.yml`) copies each archive whose build-info matches the latest published `third-party-source-*` release from there unchanged. A copy keeps the earlier version's file name, because its README and folder name that version.

Collect the rest by hand. Collecting the third-party source is a required release-maintainer step, not an automated compliance claim. Check that it corresponds to the build, then attach it to the source draft with `gh release upload third-party-source-<version> <file>` as one archive per system, `Nuzky_<version>_third-party-source-linux.tar.gz`, `-macos.tar.gz` and `-windows.tar.gz`, and ONNX Runtime's, which all three carry, as `Nuzky_<version>_third-party-source-onnxruntime.tar.gz`:

- **Linux.** The AppImage carries Ubuntu 24.04's FFmpeg and every other library linuxdeploy collected; the `.deb` relies on the system's and redistributes none of them. `build-info-linux.txt` lists the Ubuntu source package and version of every library in the AppImage, FFmpeg's among them (about 140). In an empty directory on Ubuntu 24.04 with `ubuntu-dev-tools` installed, for example in `podman run -it ubuntu:24.04`, this downloads each from Launchpad, which keeps older versions too:

  ```sh
  awk '/^Ubuntu source packages/{f=1;next} f&&/\t/{exit} f' build-info-linux.txt |
    while read -r package version; do pull-lp-source --download-only "$package" "$version"; done
  ```

- **Fedora.** Nothing to do: `linux-packages.yml` packs FFmpeg's source, the source packages of x264 and x265 and the script that built FFmpeg into `Nuzky_<version>_third-party-source-fedora.tar.gz`, and the release job attaches it. The Flatpak carries no FFmpeg; its runtime is Flathub's.
- **macOS.** `build-info-darwin.txt` lists every copied dylib with its Homebrew Cellar path, which names the formula and its version, and the FFmpeg release the formula builds. For each formula add the source tarball and patches, which `brew fetch --build-from-source <formula>` downloads while Homebrew still offers that version, the formula file and its licences.
- **Windows.** `build-info-win32.txt` names the BtbN build, the FFmpeg commit it was built from and the FFmpeg-Builds tag whose `scripts.d` pin the source of every library in it. Add FFmpeg at that commit, the build scripts at that tag and each source they pin.
- **ONNX Runtime** is MIT, © Microsoft; the installers carry its `LICENSE` and `ThirdPartyNotices.txt` in `licenses/onnxruntime/`. Add its source at the commit the build-info files name, with the dependencies its `cmake/deps.txt` lists.

nuzky-speaker is audio.cpp (Apache-2.0) with ggml, cJSON, libyaml and utf8proc (MIT) and sentencepiece (Apache-2.0), whose licences every installer carries in `licenses/nuzky-speaker/`. None of them asks for source; `build-info` names the commit, and the patch is in this repository.

whisper.cpp and ggml are MIT. The Linux and Windows installers carry them as separate libraries with their `LICENSE` in `licenses/whisper.cpp/`; their source is the commit of nuzkyapp/whisper-rs that the root `Cargo.toml` pins, with its `sys/whisper.cpp` submodule.

### Bundled sounds

The sound effects and songs in `assets/sounds/` are built into every binary. Each is CC0 1.0 (the legal code is `assets/sounds/CC0-1.0.txt`); `assets/sounds/manifest.json` names its author, source page, the pinned download it came from and what was changed. The sources are Kenney's audio packs, OpenGameArt, BigSoundBank and Freesound, each page stating CC0, and for the songs, by HoliznaCC0, Free Music Archive. A song's `mood` is what `mix_sound` chooses it by. `scripts/build-sounds.py` makes the pack again from those pinned sources; `python3 -I scripts/build-sounds.py <id>` builds only that sound, since another FFmpeg encodes the others to other bytes. CC0 needs no notice; the manifest keeps the provenance. Sounds that people find online in the app are downloaded on their computer, never shipped.

### Bundled emoji and stickers

The emoji and stickers in `assets/stickers/` are built into every binary: `art.pack` holds their SVG drawings, `catalog.json` their names, search words and where each drawing sits in the pack, and `sources` in it names every source with its pinned revision, licence and what was changed. The emoji are Google's [Noto Emoji](https://github.com/googlefonts/noto-emoji) drawings under Apache-2.0 (`LICENSE-Apache-2.0.txt`) and its waved flags, which are public domain (`LICENSE-region-flags.txt`). Their order, groups and skin tones come from Google's [emoji-metadata](https://github.com/googlefonts/emoji-metadata) (Apache-2.0), their English names and search words from [CLDR](https://github.com/unicode-org/cldr-json) and the list of emoji from Unicode's `emoji-test.txt` (Unicode License v3, `LICENSE-Unicode-3.0.txt`). Nuzky's own stickers in `assets/stickers/own/` are CC0 1.0 (`CC0-1.0.txt`). `python3 -I scripts/build-stickers.py` makes the pack again from those pinned sources. The same sources give the same bytes. The installers carry the licence texts in `licenses/stickers/`. A placed emoji is drawn into a PNG on the user's computer; Apache-2.0 and CC0 ask nothing of the videos made with them. Emoji typed into a text or caption come from `assets/fonts/notocoloremoji/NotoColorEmoji.ttf`, Noto's colour emoji font from `2D/fonts` at the same revision, under the SIL Open Font License 1.1 (`OFL.txt` beside it), which asks nothing of the videos either. The installers carry the licence of every font in `assets/fonts/` in `licenses/fonts/`.

### Pronunciation

Read aloud turns text into phonemes with eSpeak NG's rules and dictionaries, in the Rust port [espeak-ng](https://crates.io/crates/espeak-ng) (GPL-3.0-or-later, as eSpeak NG), so no C library has to be built or shipped. The English dictionary is built into the binary (`crates/vision/Cargo.toml`) and written to the cache the first time a text is read. [whatlang](https://crates.io/crates/whatlang) (MIT) tells a text a voice does not speak. The natural voices and the Czech ones read letters, not phonemes; [zyphra-textnorm](https://crates.io/crates/zyphra-textnorm) (MIT or Apache-2.0, with Unicode data) writes numbers, dates and amounts out in words for them, with what it does not know of Czech in `crates/vision/src/speak/letters.rs`.

The natural voices run in `nuzky-speaker`, a program of its own, because its ggml is not the one whisper.cpp brings and ending it gives the 7 GB back at once. `node scripts/build-speaker.mjs` builds it with CMake, on Apple Silicon in about a minute, on Windows and Linux, where ggml's Vulkan shaders are most of the work, in 5 to 20, from [audio.cpp](https://github.com/0xShug0/audio.cpp) (Apache-2.0) at a pinned commit with `packaging/speaker/audio.cpp.patch`, into the build dependencies, where debug builds find it; `NUZKY_SPEAKER` names another one. The patch lets it take a voice's codes in place of a recording, so the part that listens is never loaded, and keeps the decoder in 8 bits: together that takes it from 15 GB of memory to 7. For Ming 3.0, a person's own voice, it lets the numbers of the voice come apart from the clip the speech goes on from, and answers how the voice sounds, so nothing of the recording has to be kept and a sentence unlike the person is said again. `build-bundles.mjs` puts it in the Mac app's `Contents/Frameworks`, in `usr/lib/Nuzky` on Linux and beside `nuzky-app.exe` on Windows, with its licences; GitHub keeps the built program between runs until its sources or the script change.

On Windows and Linux it is one program without libraries of its own: the C++ runtime is linked in, and `packaging/speaker/vulkan_loader.cpp` looks the Vulkan loader up when it is there, so it starts on a computer without a graphics driver too. It is compiled for AVX2, which `speak::unavailable` checks before it starts it. The voices read on the graphics through Vulkan, and a person's own voice on the processor where there are none fit for it; `nuzky-speaker devices` answers what a computer has and how fast its graphics go through a model, by which Nuzky offers them ([measurements](research/2027-01-01-voices-on-pcs.md)). Flatpak builds it without the network from the two sources its manifest pins: change their commits there and in `build-speaker.mjs` together, which `scripts/repo-rules.test.mjs` checks.

The voices' samples in `assets/voices/` are built into every binary; `assets/voices/manifest.json` lists what each says. `python3 -I scripts/build-voices.py <nuzky binary> <models folder>` makes them again. `cs-klara.f32` is what makes Klára's voice, 192 numbers, and the `.codes` files make the natural ones; `assets/voices/CREDITS.txt` says how they came about.

### Downloaded models

Models are not bundled. The app and `nuzky vision-models` download them on request from pinned commits or releases, and a file is used only when its size and SHA-256 match (`crates/vision/src/models.rs`). They can be redistributed under these licences:

| File | Model | Licence | Source |
|---|---|---|---|
| `yunet-2026may.onnx` | YuNet face detector, 2026may export | MIT, © Shiqi Yu | [opencv_zoo @ 26cc381](https://github.com/opencv/opencv_zoo/tree/26cc381e4d2594bb9f47a26eb8fd96c94a13660d/models/face_detection_yunet) |
| `face-landmarks-v2.onnx` | MediaPipe Face Mesh V2 | Apache-2.0, © Google | converted from `face_landmarker.task` float16/1 by `scripts/convert-mediapipe.py`, published with the licence and a NOTICE of the changes at [tomasmach/nuzky-models @ a4f7e3c](https://github.com/tomasmach/nuzky-models/tree/a4f7e3c99e0b1b971d69595a1c3efb64fbc18730) |
| `face-blendshapes-v2.onnx` | MediaPipe Blendshape V2 | Apache-2.0, © Google | as above |
| `selfie-segmenter.onnx` | MediaPipe Selfie Segmenter, 256×256 | Apache-2.0, © Google | as above, from `selfie_segmenter.tflite` float16/1 |
| `rvm-mobilenetv3.onnx` | Robust Video Matting, MobileNetV3, fp32; draws the edge and hair of the person in every frame for clip backgrounds | GPL-3.0, Shanchuan Lin et al., ByteDance | the authors' own ONNX export, `rvm_mobilenetv3_fp32.onnx` of [PeterL1n/RobustVideoMatting release v1.0.0](https://github.com/PeterL1n/RobustVideoMatting/releases/tag/v1.0.0), source at [53d74c6](https://github.com/PeterL1n/RobustVideoMatting/tree/53d74c6826735f01f4406b5ca9075eee27bec094) |
| `rf-detr-seg-nano-int8.onnx` | RF-DETR-Seg Nano, quantised to 8 bits; tells the person from the chair they sit on and the rest of the room for clip backgrounds | Apache-2.0, © Roboflow | [Younicorn/rf-detr-seg-nano-ONNX @ 23de68c](https://huggingface.co/Younicorn/rf-detr-seg-nano-ONNX/tree/23de68c72e31ae35373be9a4f5b582a03097c987), an ONNX export of [Roboflow/rf-detr-seg-nano](https://huggingface.co/Roboflow/rf-detr-seg-nano), trained on COCO |
| `birefnet-lite.onnx` | BiRefNet_lite with native `DeformConv` | MIT, © ZhengPeng | exported from [ZhengPeng7/BiRefNet_lite @ aa62cd8](https://huggingface.co/ZhengPeng7/BiRefNet_lite/tree/aa62cd87eafb9cc43056d08ef3615a14628b831d) by `scripts/convert-birefnet.py`, published with the licence and NOTICE as the release asset [nuzky-models `birefnet-lite-1`](https://github.com/tomasmach/nuzky-models/releases/tag/birefnet-lite-1) |
| `florence-2-base-ft-*-int8.onnx`, `florence-2-base-ft-tokenizer.json` | Florence-2 base, fine-tuned: picture encoder, token embeddings, text encoder and merged decoder quantised to 8 bits, and its tokenizer; describes a clip and finds what words name (`nuzky vision-models scene`) | MIT, © Microsoft | the ONNX export of [microsoft/Florence-2-base-ft](https://huggingface.co/microsoft/Florence-2-base-ft) at [onnx-community/Florence-2-base-ft @ e88a44e](https://huggingface.co/onnx-community/Florence-2-base-ft/tree/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f) |
| `2x-nomosuni-compact-multijpg.safetensors`, `2x-nomosuni-compact-otf-medium.safetensors` | 2xNomosUni_compact_multijpg and 2xNomosUni_compact_otf_medium: enlarge and sharpen clips for Enhance (`nuzky vision-models enhance`) | CC-BY-4.0 for the weights, © Philip Hofmann (Phhofm); Nuzky mixes what the two draw | [Phips/2xNomosUni_compact_multijpg @ 4774921](https://huggingface.co/Phips/2xNomosUni_compact_multijpg/tree/4774921957bcbd222e7e4861728b02ebb3502c31) and [Phips/2xNomosUni_compact_otf_medium @ 3241c87](https://huggingface.co/Phips/2xNomosUni_compact_otf_medium/tree/3241c877a6e09036f9e466c840822bb066f11c44) |
| `duality_student_core_t1100.onnx`, `duality_student_core_t1100.onnx.data` | Mel-Band RoFormer Duality student, fp16: finds the voice for Split voice and background (`nuzky vision-models separation`) | Apache-2.0, © musetric, distilled from Aname's Mel-Band RoFormer Duality (Apache-2.0) | [musetric/mel-band-roformer-duality-student-onnx @ 741b477](https://huggingface.co/musetric/mel-band-roformer-duality-student-onnx/tree/741b477ba585290d0a5ca6310ad44230be544c62), exported from [the PyTorch weights](https://huggingface.co/musetric/mel-band-roformer-duality-student), whose `training-data.csv` lists every song it was distilled on with its licence (CC BY, CC0 and public domain) |
| `edgetam-vision-encoder.onnx`, `edgetam-mask-decoder.onnx`, `edgetam-memory-attention.onnx`, `edgetam-memory-encoder.onnx`, and `crates/vision/src/edgetam-memory.f32` in the binary | EdgeTAM, fp32, in four parts, and two of its small tensors: cuts a marked object out of a clip (`nuzky vision-models object`) | Apache-2.0 for code and weights, © Meta Platforms; it asks nothing of the videos made with it | [clickup/edgetam-video-onnx @ f469add](https://huggingface.co/clickup/edgetam-video-onnx/tree/f469adda8846e60f50e030c6860667d38464bbc8), a copy of the [Jackson Laboratory's ONNX export](https://huggingface.co/jax-image-tools/edgetam-video-onnx/tree/8ca3d3e4169938e65b552cdf14542fde25e8badb) with a decoder that answers all its outlines, from [facebookresearch/EdgeTAM](https://github.com/facebookresearch/EdgeTAM) ([docs/research/2026-12-23-object-cutout.md](research/2026-12-23-object-cutout.md)) |
| `kokoro-82m-v1.0-uint8f16.onnx`, `voice-<language>-<name>.bin` | Kokoro v1.0 with weights in 8 and 16 bits, with the length of every phoneme, and a style vector a voice; reads English aloud (`nuzky voices download <voice>`) | Apache-2.0, © hexgrad; trained on permissive and public domain audio, some of it CC BY (`assets/voices/CREDITS.txt`) | [onnx-community/Kokoro-82M-v1.0-ONNX-timestamped @ dd4401a](https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/tree/dd4401a9add81ac692d20e240d22ec9dda82cc29), exported from [hexgrad/Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) |
| `ming-3.0-tts-0.5b-q8_0.gguf` | Ming 3.0 TTS with 0.5 billion parameters in 8 bits; makes a person's own voice in the app and reads English with it, run by nuzky-speaker with the English word timing model | MIT, © inclusionAI | [audio-cpp/Ming-3.0-TTS-0.5B-GGUF @ 2eb8d37](https://huggingface.co/audio-cpp/Ming-3.0-TTS-0.5B-GGUF/tree/2eb8d37c7f10672e69c8aa33091baa04c461b66c) |
| `moss-tts-local-v1.5-q8_0.gguf` | MOSS-TTS Local 1.5 with MOSS Audio Tokenizer v2 in 8 bits; reads English and Czech aloud as the natural voices (`nuzky voices download <voice>`), run by nuzky-speaker. The word timing model of its language hears whether every word was said | Apache-2.0, © OpenMOSS | [audio-cpp/audio.cpp-gguf @ 11e3c47](https://huggingface.co/audio-cpp/audio.cpp-gguf/tree/11e3c47bb075d56ca5ecce2a71efd10a912188a9/MOSS-TTS-Local-v1.5-GGUF), converted from [OpenMOSS-Team/MOSS-TTS-Local-Transformer-v1.5](https://huggingface.co/OpenMOSS-Team/MOSS-TTS-Local-Transformer-v1.5) |
| `zonos3-mini-backbone-ptq.gguf`, `zonos3-mini-zac-keep2.gguf` | ZONOS3 Mini in 4 and 8 bits, its speaking and its sound part; reads Czech aloud as Klára (`nuzky voices download cs-klara`), run by Nuzky's own code in `crates/vision/src/speak/zonos`, written after the authors' MIT code | Apache-2.0, © Zyphra | [Zyphra/ZONOS3-Mini @ 8843977](https://huggingface.co/Zyphra/ZONOS3-Mini/tree/8843977b1f3340c2bd8d7082692809ad5189e33c) |
| `supertonic-3-*.onnx`, `supertonic-3-letters.json`, `voice-cs-marek.json` | Supertonic 3 and its style M4; reads Czech aloud as Marek (`nuzky voices download cs-marek`) | BigScience Open RAIL-M, © Supertone: commercial use is allowed, with forbidden uses and the duty to say that a machine made the speech, both also for whoever gets the model or its speech further | [Supertone/supertonic-3 @ 3cadd1e](https://huggingface.co/Supertone/supertonic-3/tree/3cadd1ee6394adea1bd021217a0e650ede09a323) |

The model cards state the MediaPipe licences: [Face Mesh V2](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20MediaPipe%20Face%20Mesh%20V2.pdf), [Blendshape V2](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20Blendshape%20V2.pdf), [Selfie Segmentation](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20MediaPipe%20Selfie%20Segmentation.pdf). Models under non-commercial, research-only or AGPL terms are not used, among them RMBG-1.4 and RMBG-2.0, SCRFD and the other InsightFace models, dlib's 68-point predictor and the pyiqa quality models. Nor are Real-ESRGAN's weights: its BSD licence is only said of the code, and its authors have not answered whether it covers them (docs/research/2026-12-23-enhance.md). Supertonic 3 is the one model whose licence binds its users: Nuzky neither ships nor passes it on, but downloads it from its authors' own page once the person has read the duty and the forbidden uses and agreed to them, which `nuzky_mcp::read_aloud::download` checks for the app and its agents and `nuzky voices download` for the command line ([docs/research/2026-12-23-czech-voices.md](research/2026-12-23-czech-voices.md)). Every installer carries `assets/voices/CREDITS.txt` in `licenses/voices/`. For the voice, Demucs is not used either: its author says the weights are outside the repository's MIT licence and for scientific purposes only ([facebookresearch/demucs#327](https://github.com/facebookresearch/demucs/issues/327)).
