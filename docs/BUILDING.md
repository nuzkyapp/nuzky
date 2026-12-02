# Building and distributing Nuzky

Use current stable Rust (minimum 1.94, which `candle-core` needs for its NEON code on Apple Silicon), Node.js 22.12+ and the committed Cargo/npm lockfiles. Pull requests run lint, types, the app and website builds, clippy, `cargo test --workspace --locked`, the dependency audits and the check without AVX2 on `ubuntu-24.04` (`.github/workflows/checks.yml`) for every pull request that is not a draft and every push to `main`. A release tag runs the tests and a release Tauri build on `ubuntu-24.04` (x86_64), `macos-15` (arm64) and `windows-2022` (x64). It needs no secrets; with the Apple secrets set, the macOS build is also signed with a Developer ID and notarized (macOS, Signing and notarization). This build pipeline is not evidence that editing, playback or export has been tested on all three systems.

## Worktree dependency builds

`scripts/seed-target.sh` seeds a new checkout's own `target/` from another worktree of this repository, preferring matching Cargo lockfiles and profiles. It uses copy-on-write clones (`cp --reflink=always` on Linux btrfs/XFS, `cp -c` on macOS APFS), holds Cargo's donor lock while copying and excludes every workspace-crate fingerprint. Each checkout still has its own target directory. Linux setup runs it automatically; on macOS run it after the exports below, and `scripts/check.sh` and `scripts/repro.py` also run it before building. Reuse requires the same toolchain, features and native build environment as the donor.

## Linux

Ubuntu 24.04:

```sh
bash scripts/setup-ubuntu-deps.sh
npm ci
npm run tauri dev
```

The script installs the packages CI uses, so its list is the one known to work.

Ubuntu 24.04 ships [FFmpeg 6.1](https://packages.ubuntu.com/noble/libavcodec-dev). `ffmpeg-next 9.0.0` supports older FFmpeg releases, including 6.1, through build-time version detection; its crate version does not require FFmpeg 9. CI deliberately uses distribution packages here. [Upstream build notes](https://github.com/zmwangx/rust-ffmpeg/wiki/Notes-on-building) describe the native-library requirement. Local Fedora/Nobara development uses FFmpeg 8. Both routes must keep headers and runtime SONAMEs matched.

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

The setup script extracts RPM headers and, if neither system Vulkan development packages nor `VULKAN_SDK` are available, downloads the SHA-256-pinned LunarG SDK 1.4.363.0 into `~/.cache/nuzky/deps/vulkan-sdk` (override the dependency root with `NUZKY_DEPS`). This download supports x86_64 Linux. It links against the existing system `libvulkan.so.1`; install a working Vulkan driver separately. It generates ignored, machine-specific `.cargo/config.toml` with `VULKAN_SDK`, SDK tools on `PATH`, and `LIBRARY_PATH` for linking. Rerun setup after changing your shell paths. No sudo or replacement of system libraries is involved. Do not copy that config onto another machine. Export requires an FFmpeg build with the `libx264` encoder; Fedora's available codecs depend on installed packages. Check `ffmpeg -hide_banner -encoders` for `libx264` and `aac`.

### Speech recognition on the GPU

On Linux and Windows, Whisper runs on the GPU through Vulkan and falls back to the CPU when ggml finds no graphics card or no GPU context can be created. On Linux, building needs `glslc`, the Vulkan headers and the loader library (`libvulkan-dev glslc` on Ubuntu, `vulkan-loader-devel vulkan-headers glslc` on Fedora); without root, the setup script downloads a checksum-pinned LunarG SDK instead. The app uses Vulkan FP32 (`GGML_VK_DISABLE_F16=1`) because FP16 moved word times by up to 330 ms in our tests. On macOS, Whisper runs on the GPU through Metal, whose shaders whisper.cpp embeds in the binary. On an M4 Pro a 5:48 Czech recording took 45 s to recognise instead of 135 s on the CPU, with the same 522 words and word times within 35 ms. Windows has the Vulkan loader only with a graphics driver. ggml's Vulkan backend is a library of its own that links it, and ggml skips a backend that does not load: without `vulkan-1.dll`, in a virtual machine or on Microsoft Basic Display Adapter, Nuzky still starts and recognises on the CPU. On a Core Ultra 7 155H with Intel Arc graphics the same recording took 95–104 s instead of 1317 s on the CPU. 514 of the 522 words came out the same and in the same order, the text differed in three places, and 95 % of word times were within 80 ms. The Mac's result is about as far from this laptop's CPU.

On Linux and Windows whisper.cpp and ggml are shared libraries, and every ggml backend is a library ggml loads at run time (`GGML_BACKEND_DL`, Patched whisper-rs below). ggml's CPU code is built once per instruction set, from plain x86-64 and SSE4.2 to AVX2 and AVX-512 (`GGML_CPU_ALL_VARIANTS`), and ggml loads the fastest variant the processor runs. Before, ggml was built into the binary with AVX2: the 0.1.9-alpha draft, built on a runner with AVX-512, crashed with SIGILL at the first transcript on a Ryzen 7 5800X3D, and 0.1.11-alpha, built for AVX2, crashed as soon as Get set up asked ggml for its devices on a Pentium G4560 without AVX. A build for the oldest CPUs alone would have been about eight times slower: on a Core Ultra 7 155H the small model took about 180 s instead of 23.5 s for 61 s of sound on the processor.

`crates/analysis/src/ggml.rs` loads the backends from the libraries' directory before anything calls into whisper.cpp: on Linux `usr/lib/Nuzky`, Tauri's resource directory, where the app's run path also finds `libwhisper.so.1`, `libggml.so.0` and `libggml-base.so.0`; on Windows beside `nuzky-app.exe`, where the binaries load `whisper.dll`, `ggml.dll` and `ggml-base.dll` on first use (`/DELAYLOAD`, `crates/analysis/link_ggml.rs`), so a binary started from the build loads them from the build. Only debug builds look in the build's own directory, `DEP_WHISPER_LIB_DIR` of whisper-rs-sys. `scripts/build-bundles.mjs` builds the app first and then bundles the newest whisper-rs-sys install directory under `target/release`, which it names in `target/release/nuzky-ggml-dir.txt`. `scripts/verify-linux-bundle.sh` fails when an installer lacks one, when the app does not find `libwhisper.so.1` by its own run path, or when whisper.cpp's or ggml's own libraries use AVX. The required `Checks` run recognises speech under an emulated Nehalem, which has no AVX. whisper-rs-sys does not build again when a `GGML_*` variable changes, so a target that already holds a whisper.cpp build keeps it.

Build Ubuntu installers with:

```sh
node scripts/build-bundles.mjs
bash scripts/verify-linux-bundle.sh
```

This creates `target/release/bundle/appimage/*.AppImage` and `deb/*.deb`. The AppImage bundles FFmpeg and the native libraries collected by linuxdeploy. The `.deb` uses system FFmpeg, ALSA, GTK and WebKitGTK and declares the FFmpeg ABI package names from `pkg-config`. The script's Debian package names target Ubuntu 24.04; do not produce a distributable Ubuntu `.deb` on Fedora. Install the Ubuntu package with `sudo apt install ./Nuzky_*.deb` so apt resolves dependencies.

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

Mageia packages rustfmt and clippy apart from Rust; a pull request needs them for `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`, which `checks.yml` runs:

```sh
urpmi rustfmt clippy
```

The UI flows of `scripts/repro.py` also need headless gamescope and python-xlib, and `scripts/fixtures.sh`, which prepares the media of the ignored tests, needs espeak-ng:

```sh
urpmi gamescope python3-xlib espeak-ng
```

Six engine tests cannot make their fixtures with Mageia 10's FFmpeg and fail: its `libx265` encodes only 8-bit pictures and its `scale` filter has no `out_color_matrix=bt2020nc`, which `qa_describe`, `qa_proxy` and the HDR tests of `qa_video` use, and FFmpeg 7.1 counts the average frame rate of `qa_describe`'s VFR fixture as 900/41, not the 21.43 the test expects; Nuzky reports what `ffprobe` reports. The HDR and 10-bit paths are therefore not tested on Mageia. The `heic` flow fails there too: it makes an HLG photo, and its reference is `ffmpeg`'s own picture of the file, which FFmpeg 7.1 draws as one tile. Nuzky joins the tiles with FFmpeg 7.1 but shows a rotated or mirrored HEIC photo as stored, because FFmpeg reads the rotation and mirroring of a tile grid only from 8.0 on.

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

On Omarchy 4.5 with an AMD Radeon RX 6800 XT, the debug build and the `home`, `edit`, `export`, `orientation` and `first-run` flows passed, and with WebKitGTK 2.54 also `setup_captions`, `share`, `share-editor`, `names`, `toolbar` and `corrections`. Arch installs only the locales enabled in `/etc/locale.gen`, so `setup_captions`, which starts Nuzky in Czech, makes `cs_CZ.UTF-8` for its run with `localedef`. The ignored tests have not been run on Arch.

Users install `nuzky-bin` from the AUR: `yay -S nuzky-bin`, or Install › AUR in Omarchy's menu. `packaging/aur/nuzky-bin/PKGBUILD` unpacks the release's AppImage into `/opt/nuzky`, with its own FFmpeg, WebKitGTK and ONNX Runtime, and adds `/usr/bin/nuzky-app`, which starts it through `AppRun` with `NUZKY_NO_UPDATE_CHECK=1`, because pacman updates it. The desktop file is `nuzky-app.desktop`, the window's Wayland app_id. Agents get `/opt/nuzky/usr/bin/nuzky-app` as the MCP command, which stays the same across updates.

`.github/workflows/aur.yml` runs when a release is published. Its `build` job builds the package in an `archlinux:base-devel` container from the release's AppImage, writes the checksum, checks that every folder is readable by everyone and that the binary, `AppRun`, ONNX Runtime and the desktop file are there, and keeps `PKGBUILD` and `.SRCINFO`. The `publish` job, on a fresh machine and alone with the `AUR_SSH_PRIVATE_KEY` secret, pushes those two files to `ssh://aur@aur.archlinux.org/nuzky-bin.git` against AUR's pinned host key. A release sets `pkgrel` to 1. To fix the PKGBUILD for a version already out, raise `pkgrel` in a pull request and, once it is merged, run the workflow by hand with that release's tag. The secret is the private half of an SSH key whose public half is in the AUR account that maintains `nuzky-bin` (My Account › SSH Public Key).

On a host with `rpm` whose `/etc/os-release` names neither Debian nor Ubuntu, `build-bundles.mjs` builds only `target/release/bundle/rpm/*.rpm`, linked against the system's FFmpeg like the `.deb`. It bundles ONNX Runtime and the licence notices in `/usr/lib/Nuzky` and no FFmpeg. Its requirements are SONAMEs (`libavcodec.so.61()(64bit)` and the like) taken from `pkg-config`, so it installs only where the FFmpeg it was linked against is, whatever the distribution calls its packages. The verifier checks every bundle it finds in `target/release/bundle`, and on Debian and Ubuntu requires the AppImage and the `.deb`. For the `.rpm` it checks that the package holds the binary and ONNX Runtime as regular files, that it requires every FFmpeg, GTK, WebKitGTK and ALSA library the binary links plus the Vulkan loader, and that this system provides each requirement. It wants one package of each kind; remove an old one the bundler left beside the new. The release builds no `.rpm`, and `latest.json` names none, so an installed `.rpm` does not update itself: Update says to download the new version, and you build it again.

For a local Fedora/Nobara AppImage, or a separate build directory:

```sh
export PATH="$HOME/.local/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target-release"
node scripts/build-bundles.mjs appimage
bash scripts/verify-linux-bundle.sh
```

`build-bundles.mjs` adds whisper.cpp's and ggml's libraries and ONNX Runtime, which the app needs, and lets AppImage build tools run without FUSE. The verifier checks `ldd`, then only the bundles it finds, so here the AppImage: it extracts the AppImage without launching the GUI, checks the embedded binary's libraries and asserts the five linked FFmpeg libraries are included. It is not a GUI startup test. A Nobara-built image inherits Nobara's glibc baseline and is not the release artifact for Ubuntu. Release images are built on Ubuntu 24.04; older distributions are not supported. Drivers/display services still come from the host.

## macOS, Apple Silicon

Install Xcode command-line tools (`xcode-select --install`), Rust and Node, then:

```sh
brew install ffmpeg@8 ffmpeg-full pkg-config cmake flock
export PKG_CONFIG_PATH="$(brew --prefix ffmpeg@8)/lib/pkgconfig"
export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
export PATH="$(brew --prefix ffmpeg-full)/bin:$PATH"
bash scripts/seed-target.sh
npm ci
npm run tauri dev
```

These exports match the Darwin environment used by `scripts/check.sh` and `scripts/repro.py`: link against `ffmpeg@8`, use the selected Xcode SDK, and run FFmpeg fixtures with `ffmpeg-full` for `drawtext`. Keep them in the terminal for manual workspace builds and tests.

Use the [versioned Homebrew formula](https://formulae.brew.sh/formula/ffmpeg@8) so a future `brew ffmpeg` upgrade does not silently change the FFmpeg major version. CI installs plain `ffmpeg` from the Homebrew metadata of the `macos-15` runner image, FFmpeg 9.0.2 on 7 November 2026. Current Homebrew has no bottles for macOS 15, so updating Homebrew on that runner would build FFmpeg and its dependencies from source. GitHub retired the arm64 `macos-14` runner in November 2026. The engine tests in CI take `drawtext` from `ffmpeg-full`, as below. The [GitHub runner catalog](https://github.com/actions/runner-images) maps `macos-15` to arm64; CI also asserts `uname -m` is `arm64`.

If every C link fails with `ld: tapi error: malformed file … libSystem.tbd … unknown architecture arm64e.x1-macos`, the selected Xcode is older than the Command Line Tools SDK the compiler picks (Xcode 26 on macOS 27). Update Xcode, or give the toolchain its own SDK: `export SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"`. Switching to the Command Line Tools 27 instead builds in debug, but its `strip` with the macOS 27 SDK and the 14.0 deployment target writes proc-macro libraries that dyld rejects (`mis-aligned LINKEDIT string pool`), so release builds fail.

For tests and fixtures: `brew install espeak-ng` for `scripts/fixtures.sh`. The engine tests draw frame numbers with FFmpeg's `drawtext`, which Homebrew's `ffmpeg` and `ffmpeg@8` lack. `brew install ffmpeg-full` (keg-only) and put it first only for test runs: `PATH="$(brew --prefix ffmpeg-full)/bin:$PATH" cargo test --workspace`. Installing it upgrades shared Homebrew libraries such as x265; run `brew linkage --test` afterwards and `brew upgrade` any formula it reports, then rebuild Nuzky. On macOS the app keeps data in `~/Library/Application Support/nuzky` and cache in `~/Library/Caches/nuzky` regardless of `XDG_DATA_HOME`/`XDG_CACHE_HOME`; isolate a manual run with `HOME=<test dir>` plus `XDG_RUNTIME_DIR`. `scripts/check.sh` puts `ffmpeg-full` first and gives the tests their own home through `scripts/isolated.sh`.

```sh
node scripts/build-bundles.mjs
```

The script first builds `target/release/bundle/macos/Nuzky.app`. `bundle-macos-libs.py` walks the executable's `otool -L` dependencies recursively, copies non-system dylibs to `Contents/Frameworks`, rewrites references using `install_name_tool`, and ad-hoc signs the modified libraries and app. It rejects unresolved libraries and basename collisions. It checks `codesign --verify --deep --strict` and creates `dmg/Nuzky_<version>_aarch64.dmg`. Finder lays out the dmg's window, the background from `src-tauri/dmg` with Nuzky and an Applications link beside it, so the build needs a logged-in macOS session and asks once for permission to control Finder; it stops while another disk named Nuzky is mounted, because Finder would lay out that one instead. Copy the app out of the mounted image into Applications. End users do not need Homebrew for these prepared bundles. A raw `npm run tauri build` does not run this relocation step and still requires the build machine's Homebrew libraries.

The deployment minimum is macOS 15: the Homebrew bottles CI bundles on the `macos-15` runner are built for macOS 15, and dyld refuses them on an older system.

### Signing and notarization

`build-bundles.mjs` signs ad-hoc and never notarizes; its `build-info-darwin.txt` says `macOS signature: ad-hoc, not notarized`. Gatekeeper blocks such a download until the user clicks Open Anyway in System Settings → Privacy & Security, as the release notes then say.

```sh
node scripts/sign-macos.mjs
```

With the Apple variables below, `sign-macos.mjs` takes the app out of the dmg that `build-bundles.mjs` made and signs it again: every library in `Contents/Frameworks` and the app, with the Developer ID, the hardened runtime and a secure timestamp. Then it makes the dmg again, signs it, sends it to Apple's notary service with `notarytool`, waits for the answer, staples the ticket to the app and dmg, validates both with `stapler validate` and checks the dmg with `spctl`. It then packages the app as `macos/Nuzky_<version>_aarch64.app.tar.gz` for the updater. When Apple does not accept the dmg, the log shows Apple's reasons and the script fails. It writes the result on the `macOS signature:` line of `build-info-darwin.txt`. Without the variables, it changes nothing and says that the dmg is not notarized, as a warning in GitHub Actions. Never change a signed or notarized app afterwards.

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

`APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD` go together, and so do `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD`. Both groups need `APPLE_SIGNING_IDENTITY`. When a group is incomplete, the script stops and names the missing secret. Without the notarization group, the dmg is signed but not notarized, and Gatekeeper still blocks it. Locally, export the variables and run the script after `build-bundles.mjs`. Without `APPLE_CERTIFICATE`, it uses the identity from your own keychain.

Sign the builds you use yourself with the Developer ID too. Nuzky keeps the Sign in with ChatGPT tokens in the login keychain, and macOS lets an app read an item without asking only when it has the signature of an app the item already allows. An ad-hoc signature is the hash of one build, so every new ad-hoc build asks for the keychain password the first time it reads the tokens. A Developer ID signature names the team, so the next Developer ID build reads them without asking. The first Developer ID build after an ad-hoc one asks once; Always Allow ends that.

```sh
node scripts/build-bundles.mjs
APPLE_SIGNING_IDENTITY="Developer ID Application: <name> (<team ID>)" node scripts/sign-macos.mjs
```

`codesign` takes the key from the login keychain and asks once for access to it; Always Allow ends that too. Without the notarization variables the dmg stays not notarized, which does not matter for your own copy: macOS checks notarization only for downloaded files. Quit Nuzky, move the old copy in Applications to the Trash and copy the new one from the dmg. `codesign -dv /Applications/Nuzky.app` shows `TeamIdentifier=<team ID>`.

`ci.yml` runs `sign-macos.mjs` in the `sign-macos` job, on a fresh machine after the build job, and passes the secrets only to its signing step; `release.yml` hands them to `ci.yml`. The job downloads the macOS artifact, runs no `npm ci`, cargo or other dependency code, and replaces the artifact with the signed dmg and its build-info. The build job runs the build code of every Rust and npm dependency. Such code could read the environment of another process of the same user, or leave behind a process, a changed `PATH` or a changed script for a later step, so the secrets never reach the build's machine. Keep them out of `build-bundles.mjs` for a second reason: the Tauri CLI reads the same names and would sign and notarize the app itself before the libraries are relocated. `sign-macos.mjs` imports the certificate into a temporary keychain, adds it to the user's keychain search list while it signs, because `codesign` on macOS 14 finds no identity outside that list, and afterwards restores the list and deletes the keychain, also after a failure. With the secrets set, every macOS build is signed and notarized, including the build on each push to `main`. A wrong certificate or an expired password then fails `main` before it can fail a release.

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

`release.yml` reads that line. When it says `Developer ID, notarized and stapled`, the draft's notes leave out the macOS line about Open Anyway. A rerun writes the draft's notes again and drops edits made on GitHub, so change the text in `scripts/release-notes.md`. `node --test 'scripts/*.test.mjs'` fails when `scripts/release-notes.md` no longer has exactly one such line. The README is not generated and says the dmg is notarized, so a release whose dmg is not notarized also changes what the README says about macOS.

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

Every PowerShell that builds or runs Nuzky needs the variables the setup script sets, so run it again in a new terminal. GitHub's Windows 2022 image already provides LLVM, CMake and MSVC. The setup script verifies LLVM/CMake, downloads the [BtbN month-end GPL shared build](https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-09-30-13-08), verifies its pinned SHA-256, and sets `FFMPEG_DIR`, `LIBCLANG_PATH` and `PATH`. It includes headers and MSVC import libraries. For Whisper on the GPU it downloads the LunarG Vulkan SDK 1.4.363.0 installer, verifies its pinned SHA-256 and installs it with `copy_only=1` into the build dependencies, where it sets no environment variables and registers no layers; Windows lists it under the user's installed apps as Vulkan SDK 1.4.363.0. The script sets `VULKAN_SDK` to it, and `CMAKE_PROJECT_INCLUDE` to `scripts/whisper-paths.cmake`, which keeps ggml's nested shader build within the 260 characters MSBuild can write even with long paths enabled. Outside CI it also fetches the Microsoft Edge WebDriver of the installed WebView2 version into the build dependencies and checks Microsoft's signature on it.

The UI flows run on Windows too, with Python 3, `python -m pip install pillow numpy`, eSpeak NG (`winget install eSpeak-NG.eSpeak-NG`, its folder on `PATH`), which the style flows speak with, and the media from `scripts/fixtures.sh` (run it in Git Bash, or copy `tmp-test` from another machine): `python scripts/repro.py <flow>` in the PowerShell where the setup script ran. Edge WebDriver drives the app's WebView2, and the app's window opens on the desktop, so run them where nobody works. Each flow gives the app its own home folder (`USERPROFILE`) with its own `AppData`, so its data, cache and webview storage are never yours. BtbN retains month-end assets for two years; renew this pin before September 2028. Do not replace it with a floating `latest` URL.

```powershell
node scripts/build-bundles.mjs
```

The script generates a Tauri resource map with each FFmpeg DLL at the installer resource root, next to `nuzky-app.exe`, and builds `target/release/bundle/nsis/*-setup.exe`. This lets the Windows loader resolve FFmpeg before Rust starts, without a runtime PATH change or a machine-wide FFmpeg installation. The FFmpeg licence and readme are copied when present. Tauri also bundles the Visual C++ runtime; its default WebView2 installer downloads the runtime if missing, so first installation may require internet. The installer is not Authenticode signed and can trigger SmartScreen.

## What ffmpeg-sys-next actually reads

Inspected `~/.cargo/registry/src/*/ffmpeg-sys-next-9.0.0/build.rs`, particularly `main()` and `link_to_libraries()`:

- `FFMPEG_DIR` selects a prebuilt prefix with `include/` and `lib/` (or `lib/amd64` for x86_64). It takes precedence over vcpkg and pkg-config. Use it on Windows.
- Otherwise the crate tries vcpkg, then probes `libavutil`, the enabled components and `libavcodec` through pkg-config. `PKG_CONFIG_PATH` works. `FFMPEG_PKG_CONFIG_PATH` is not read.
- Dynamic linking is the default. The Cargo `static` feature sets `CARGO_FEATURE_STATIC`; do not set that internal variable manually. The `build` feature invokes the crate's FFmpeg source build instead of these prebuilt paths. Nuzky enables neither.
- `LIBCLANG_PATH` locates libclang for bindgen. `BINDGEN_EXTRA_CLANG_ARGS` can supply missing compiler include paths (used by the no-root Linux setup). These are bindgen inputs, not FFmpeg runtime paths.
- Build-time discovery does not arrange runtime loading. AppImage collection, macOS relocation and Windows DLL placement above are separate required steps.

## Patched whisper-rs

The root `Cargo.toml` takes whisper-rs and whisper-rs-sys from the branch `nuzky-0.15.0` of [nuzkyapp/whisper-rs](https://github.com/nuzkyapp/whisper-rs), pinned by commit, instead of crates.io. That branch is whisper-rs's commit `7558e1b`, from which whisper-rs 0.16.0 and whisper-rs-sys 0.15.0 with whisper.cpp 1.8.3 were published, plus the feature `dynamic-backends`. In whisper-rs-sys it builds whisper.cpp and ggml as shared libraries, every backend with `GGML_BACKEND_DL` and on x86 every CPU variant, installs them into one directory and names it as `DEP_WHISPER_LIB_DIR`; 0.15.0 builds ggml statically with `BUILD_SHARED_LIBS=OFF`, which `GGML_BACKEND_DL` does not allow. In whisper-rs it leaves out `SystemInfo` and the `vulkan` module, which call the CPU and Vulkan backends directly: MSVC refuses to link a program whose code names functions of a library it does not link, even when nothing calls them. Nuzky enables the feature on Linux and Windows (`crates/analysis/Cargo.toml`). When a whisper-rs release has it, move to that release and delete the patch.

## Patched wgpu

The root `Cargo.toml` takes wgpu and its crates from the branch `nuzky-30.0.1` of [nuzkyapp/wgpu](https://github.com/nuzkyapp/wgpu), pinned by commit, instead of crates.io. That branch is wgpu's tag `v30.0.1` plus one commit, wgpu's own fix [gfx-rs/wgpu#10124](https://github.com/gfx-rs/wgpu/pull/10124). Every crate from the wgpu repository is patched, because patching wgpu-hal alone brings in a second naga and wgpu-types.

wgpu-core creates an empty bind group layout for every device, and wgpu-hal 30.0.1 gives it a Vulkan descriptor pool with no pool sizes, which Vulkan allows only since 1.3.215. Intel's older Vulkan driver for Core graphics crashes on it: in a user's crash dumps, `igvk64.dll` 31.0.101.2112 with a Pentium G4560 (HD Graphics 610) closed Nuzky a few seconds after every start, before the preview showed anything ([gfx-rs/wgpu#9845](https://github.com/gfx-rs/wgpu/issues/9845)). [gfx-rs/wgpu#10985](https://github.com/gfx-rs/wgpu/pull/10985) asks for the fix in wgpu 30. When a wgpu release has it, move to that release and delete the naga and wgpu entries from `[patch.crates-io]`, keeping whisper-rs's.

## ONNX Runtime

Covers (`crates/vision`) run their models with ONNX Runtime, which Nuzky opens at run time and never links (`ort` with `load-dynamic`). `ort`'s default, pyke's prebuilt static library, needs AVX2: linked into `nuzky-app` it stopped the app before `main` on CPUs without AVX2, checked under `qemu-x86_64-static -cpu Nehalem`. Microsoft's official build picks its CPU kernels at run time and runs there, so that is what ships.

`node scripts/fetch-onnxruntime.mjs` downloads Microsoft's NuGet package [Microsoft.ML.OnnxRuntime 1.28.0](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.28.0) from `api.nuget.org`, checks its pinned SHA-256 and keeps only this system's library from its `runtimes/<system>/native/`, `LICENSE` and `ThirdPartyNotices.txt` in `<deps>/onnxruntime-1.28.0/` (`~/.cache/nuzky/deps`, `%LOCALAPPDATA%\Nuzky\build-deps` on Windows, or `NUZKY_DEPS`). The Linux and Windows setup scripts, `scripts/check.sh`, `scripts/repro.py`, CI and `build-bundles.mjs` run it; on macOS and Ubuntu run it once after `npm ci`. Debug builds load the library from there, release builds only from their own install:

| Install | Library |
|---|---|
| AppImage and deb | `usr/lib/Nuzky/libonnxruntime.so.1`, Tauri's resource directory, named after `productName` |
| .app | `Contents/Frameworks/libonnxruntime.1.dylib`, copied and signed by `bundle-macos-libs.py` |
| NSIS | `onnxruntime.dll` beside `nuzky-app.exe`, next to the VC++ runtime Tauri already bundles |

Microsoft publishes the same versions of its official build as release archives of [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime/releases), which Nuzky downloaded until that repository started answering 404 on 17 November 2026. To return to them, revert the commit that moved `scripts/fetch-onnxruntime.mjs` to NuGet, which brings back a pin per system with its archive's SHA-256 and the extraction with `tar`, then set `VERSION` there and `RUNTIME_VERSION` in `crates/vision/src/runtime.rs` to the release you pin.

`NUZKY_ONNXRUNTIME=<file>` replaces the lookup, for packagers and release builds run outside an install. When the library cannot load, the app works as before and the cover tools answer `VISION_UNAVAILABLE` with the reason, before any model is downloaded. Telemetry, which Microsoft's Windows build turns on by default, is switched off as it loads. The library adds about 4 MB to the NSIS installer, 7–9 MB to the AppImage and deb and 11 MB to the dmg (compressed sizes of the library); the executables do not grow.

`.github/workflows/checks.yml` starts `nuzky-app` and `nuzky` under an emulated Nehalem and runs the face models there, so a change that brings back an AVX2 requirement fails the required `Checks` run. Only CI or real hardware shows the macOS relocation and signing with the extra library, the NSIS layout and Windows on a CPU without AVX.

## CI, release and remaining platform checks

GitHub scans every pull request for secrets (`secrets.yml`) and runs the Linux checks, the dependency audits and the check without AVX2 in `checks.yml`. `scripts/check.sh` adds the tests with media and models and the UI flows, and passes locally on the release tag's commit before the release is published. `ci.yml` builds and tests macOS and Windows on every push to `main` and runs on request (`gh workflow run ci.yml --ref <branch>`) and from `release.yml`. It caches npm and Cargo, tests all three systems, then builds and uploads installers and build-info files for 14 days; on each system, clippy, the tests and the installers run on three machines at once. Only `main` saves Cargo caches, and pull requests and tags restore main's, so a release tag starts from the macOS and Windows builds of the last push to `main` and no pull request pushes main's caches out of the repository's 10 GB; the `sign-macos` job then signs and notarizes the dmg when the Apple secrets are set. A `v*` tag runs the same build/test matrix; all its jobs must pass before the version draft receives the four installers, the macOS updater package and `latest.json`. A separate draft pre-release, `third-party-source-<version>`, targets the same commit and receives the build-info files; its tag does not start with `v`, so it does not trigger another build. The tag must equal `v` plus `src-tauri/tauri.conf.json`'s version, and `cargo test` fails when that version differs from `Cargo.toml`'s, `package.json`'s or `package-lock.json`'s (`every_package_has_the_same_version` in `src-tauri/src/updates.rs`). The release job uses the repository's automatic `GITHUB_TOKEN` with `contents: write`; no personal token is needed. A rerun replaces both drafts' assets and notes but refuses to modify either if one has been published.

The version release carries `latest.json` with its version, update package URLs and signatures. The release job still signs the packages and reads the resulting `.sig` files into the `signature` fields; it does not attach those files separately. Installed copies read it from `https://github.com/nuzkyapp/nuzky/releases/latest/download/latest.json` at most once a day and show "Update available" on the home screen. GitHub serves that address from the newest published release that is not a prerelease, so publishing the draft is what announces a version; drafts and prereleases are never announced. Anonymous requests to a private repository get 404, so the repository must be public before the first public release, or installed copies never hear of an update. After a release is published, `update-notice.yml` reads the address like an installed copy and fails, which GitHub reports by email, when it does not show the published tag. To take back a bad release, turn it back into a draft or mark it as a prerelease; the address then points at the previous one. Nothing installs by itself: Update in the app downloads the package `latest.json` names for that kind of install (`darwin-aarch64-app`, `windows-x86_64-nsis`, `linux-x86_64-appimage` or `linux-x86_64-deb`; `src-tauri/src/updates.rs`), only from an address under `https://github.com/nuzkyapp/nuzky/releases/download/`, and keeps it only when its signature matches the public key in `src-tauri/tauri.conf.json` and names the version `latest.json` announces (`requireSignedVersion`, which is why the release job signs with `--app-version`). It installs the package and restarts only when the user chooses Restart to update, never while an export or other work runs. The file uses the Tauri updater's static JSON with signed `platforms`; older copies read only `version`. A package manager that updates Nuzky itself can set `NUZKY_NO_UPDATE_CHECK=1`; Nuzky then never checks.

On GitHub Actions, `setup-ubuntu-deps.sh` gives each Ubuntu mirror a few minutes to download the packages and tries the next of three before it fails; it installs only once everything is downloaded. `retry.yml` reruns the failed jobs of a run, at most twice, when every failed or cancelled job lost its runner: never got one, lost the connection to it, or saw it shut down. A failed step, a job over its time limit and a run someone or `concurrency` cancelled stay failed.

GitHub must still establish compilation and test success on Ubuntu/Apple Silicon/Windows, NSIS DLL placement, macOS relocation/signature correctness and successful installation on clean hosts. Linux's `ldd` and extraction check cannot substitute for testing the installers (step 4 below); a system nobody tested is named as untested in the release notes.

No Rust/TypeScript changes are part of this build work. Current audio output uses `cpal::default_host()` and does not need a speculative Windows ALSA cfg. If a target compiler exposes a platform-specific API issue, the owning engineer must fix it before release; CI does not skip failing platforms. No runtime FFmpeg path code should be needed with the prepared bundle layout. CLI commands and tests that spawn the external `ffmpeg` executable still need it on PATH; only its libraries are shipped to end users.

## Releasing a version

Only the maintainer tags and publishes. The drafts stay invisible until they are published, so the local gate and the installer tests run beside the tag's build, not before it, and a release waits only for the longer of them. A release, `v0.1.0-alpha` included, goes in this order:

1. **Version and notes.** A pull request sets the version in `src-tauri/tauri.conf.json` and `Cargo.toml` (then `cargo update --workspace`) and runs `npm version <version> --no-git-tag-version` for `package.json` and its lockfile; `cargo test` fails when one is missed. It rewrites `scripts/release-notes.md`, which becomes the draft's text, so finish the notes here. Its required checks pass before the merge.
2. **Tag.** As soon as it merges, the maintainer runs `git tag v<version> <merge commit>` and `git push origin v<version>`. `release.yml` stops unless the tag is `v` plus the app version, builds and tests on all three systems and creates both drafts with the files below. Watch the merge commit's checks on `main` as well: a dependency audit that fails there fails every later pull request, a fix for this release included.
3. **Local gate.** While the tag builds, `scripts/check.sh` runs on the tag's commit, in the background. When it or a later step finds something the release must not carry, cancel the tag's run (`gh run cancel <run>`) at once, fix it in a pull request, delete the unpublished tag and any drafts it made, and tag the new merge commit.
4. **Installers.** The Linux installers are ready about 15 minutes after the tag, long before the drafts, which wait for the slowest job: take them from the run with `gh run download <run> -n nuzky-ubuntu-24.04` and test them right away. The maintainer installs the draft's installers on a clean machine of each system and tests importing a phone video, preview with sound, H.264/AAC export and captions, the macOS app with Homebrew absent and Windows with no FFmpeg on PATH. On macOS, a notarized app opens after one question whether to open an app from the internet, and an app that is not notarized opens with Open Anyway. On Windows, More info → Run anyway starts it. Both match the draft's notes, and the foot of the home screen's sidebar shows the new version.
5. **Third-party source.** The `reuse-third-party-source` job copies the archives that did not change to `third-party-source-<version>`, and its run summary names the rest with the build-info lines that changed. The maintainer collects those and attaches them, as Redistribution below describes, so the draft carries all four.
6. **Publish.** Once the local gate has passed, publish the draft as a regular release, with "Set as a pre-release" off and "Set as the latest release" on. Installed copies and `update-notice.yml` read `releases/latest`, which GitHub never points at a prerelease, so an alpha published as a prerelease would never be announced. The `-alpha` in the version already says what it is. At the same time, publish `third-party-source-<version>` with "Set as a pre-release" on; it must never become the latest release.
7. **Announcement.** On publishing, `update-notice.yml` reads `latest.json` as an installed copy does and fails, which GitHub reports by email, unless it shows the new tag. `aur.yml` puts the new version into the AUR's `nuzky-bin` and fails the same way when it cannot.

A change to the notes alone needs neither a new tag nor another gate: edit the version draft's text (`gh release edit v<version> --notes-file <file>`). A rerun of the release job puts the tag's `scripts/release-notes.md` back.

The updater uses `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Only the release job uses these secrets. The maintainer keeps a backup outside GitHub: losing the key means installed copies can never update themselves again and need a manual reinstall. The public key is in `src-tauri/tauri.conf.json`.

The version draft carries these six files. Their names change only with the version, so the website can link to them:

| File | What |
|---|---|
| `Nuzky_<version>_aarch64.dmg` | macOS 15 or newer, Apple Silicon |
| `Nuzky_<version>_aarch64.app.tar.gz` | the notarized app the macOS updater installs |
| `Nuzky_<version>_x64-setup.exe` | Windows x64 installer |
| `Nuzky_<version>_amd64.AppImage` | Linux x86_64 |
| `Nuzky_<version>_amd64.deb` | Ubuntu 24.04 or newer |
| `latest.json` | the version and update packages with their signatures |

GitHub shows each file's SHA-256 on the release page and provides Nuzky's own source as the tag's Source code archives. The separate source draft carries `build-info-darwin.txt`, `build-info-linux.txt` and `build-info-win32.txt`; the source reuse job copies unchanged third-party source archives there, and the maintainer adds the remaining ones before publishing both releases.

Installed copies offer a version when it is newer by semver precedence, so `0.1.1-alpha` follows `0.1.0-alpha`, as `0.1.0-alpha.2` or `0.1.0-beta.1` would. The `.deb` carries the same version, and Debian reads what follows the `-` as a package revision. apt orders the alphas and betas the same way, but takes a plain `0.1.0` for older than `0.1.0-alpha` and installs it over an alpha only with `--allow-downgrades`. Number the first release without a suffix `0.2.0` or later.

## Redistribution

Nuzky is GPL-3.0-or-later. FFmpeg with x264 is a GPL combination; use GPL shared builds, never BtbN's `nonfree` variant or a build with `libfdk_aac`. See [FFmpeg's licensing guidance](https://ffmpeg.org/legal.html). Patent permissions are separate from copyright licences.

Before publishing a draft, preserve the exact FFmpeg and transitive library versions, their licence/copyright notices, and complete corresponding source including patches and build scripts. Attach it to `third-party-source-<version>`; a link to upstream's latest branch or a list of versions is insufficient. The release job attaches the build-info files there and fills in `scripts/third-party-source-notes.md` with the version. Nuzky's own source is the Source code archive of the version tag. Each `build-info-<platform>.txt` names the exact FFmpeg its installer carries with a link to that source, and the ONNX Runtime archive with its source commit.

After the release job, `reuse-third-party-source` compares each build-info file with the one in the latest published `third-party-source-*` release. When they match line for line, apart from Nuzky's own first line, the `rustc` line and the `macOS signature:` line, it copies that system's archive from there unchanged; ONNX Runtime's is copied when the `ONNX Runtime` lines of all three match. A copy keeps the earlier version's file name, because its README and folder name that version. The job changes only the draft, where a rerun also removes a copy an earlier run made once it no longer matches, and never changes the earlier release.

Collect the rest by hand. Collecting the third-party source is a required release-maintainer step, not an automated compliance claim. Check that it corresponds to the build, then attach it to the source draft with `gh release upload third-party-source-<version> <file>` as one archive per system, `Nuzky_<version>_third-party-source-linux.tar.gz`, `-macos.tar.gz` and `-windows.tar.gz`, and ONNX Runtime's, which all three carry, as `Nuzky_<version>_third-party-source-onnxruntime.tar.gz`:

- **Linux.** The AppImage carries Ubuntu 24.04's FFmpeg and every other library linuxdeploy collected; the `.deb` relies on the system's and redistributes none of them. `build-info-linux.txt` lists the Ubuntu source package and version of every library in the AppImage, FFmpeg's among them (about 140). In an empty directory on Ubuntu 24.04 with `ubuntu-dev-tools` installed, for example in `podman run -it ubuntu:24.04`, this downloads each from Launchpad, which keeps older versions too:

  ```sh
  awk '/^Ubuntu source packages/{f=1;next} f&&/\t/{exit} f' build-info-linux.txt |
    while read -r package version; do pull-lp-source --download-only "$package" "$version"; done
  ```

- **macOS.** `build-info-darwin.txt` lists every copied dylib with its Homebrew Cellar path, which names the formula and its version, and the FFmpeg release the formula builds. For each formula add the source tarball and patches, which `brew fetch --build-from-source <formula>` downloads while Homebrew still offers that version, the formula file and its licences.
- **Windows.** `build-info-win32.txt` names the BtbN build, the FFmpeg commit it was built from and the FFmpeg-Builds tag whose `scripts.d` pin the source of every library in it. Add FFmpeg at that commit, the build scripts at that tag and each source they pin.
- **ONNX Runtime** is MIT, © Microsoft; the installers carry its `LICENSE` and `ThirdPartyNotices.txt` in `licenses/onnxruntime/`. Add the 1.28.0 source (commit `da9b5e364c465de65c49d91e696cd6485270757f`, which the NuGet package's nuspec names) with the dependencies its `cmake/deps.txt` lists.

whisper.cpp and ggml are MIT. The Linux and Windows installers carry them as separate libraries with their `LICENSE` in `licenses/whisper.cpp/`; their source is the commit of nuzkyapp/whisper-rs that the root `Cargo.toml` pins, with its `sys/whisper.cpp` submodule.

### Bundled sounds

The sound effects and songs in `assets/sounds/` are built into every binary. Each is CC0 1.0 (the legal code is `assets/sounds/CC0-1.0.txt`); `assets/sounds/manifest.json` names its kind (effect or music), author, source page, the pinned download it came from and what was changed (silence trimmed at the edges, levelled to a −2 dBFS peak, encoded as Ogg Opus, a few shortened). The sources are Kenney's audio packs, OpenGameArt, BigSoundBank and Freesound, each page stating CC0, and for the song "Dancing" by HoliznaCC0, Free Music Archive. `scripts/build-sounds.py` makes the pack again from those pinned sources; `python3 -I scripts/build-sounds.py <id>` builds only that sound, since another FFmpeg encodes the others to other bytes. CC0 needs no notice; the manifest keeps the provenance. Sounds that people find online in the app are downloaded on their computer, never shipped.

### Bundled sample video

The tour for new users opens `assets/sample/spotlight-effect.mp4`, which is built into every binary: a minute of "Stop Performing and Unlock Confidence, Creativity & Calm (Solo Table Theory)" by Dianne Glavaš on YouTube, under CC BY 3.0 (the legal code is `assets/sample/CC-BY-3.0.txt`). `assets/sample/manifest.json` names the source, the pinned download, the attribution line and what was changed (cut to one minute, re-encoded at 1080p), and `assets/sample/ATTRIBUTION.txt` holds that line. The installers carry both files in `licenses/sample/`, and the video's project credits its author, so Copy credits and the credits beside an export name her. `python3 -I scripts/build-sample.py` makes the video again from its pinned source with yt-dlp and FFmpeg. `assets/sample/transcript.json` is what Nuzky's transcribe tool recognised in exactly these bytes, so the tour cuts and captions without a speech model; it is made with the models, not by the script, and a Rust test fails while it does not match the video.

### Bundled emoji and stickers

The emoji and stickers in `assets/stickers/` are built into every binary: `art.pack` holds their SVG drawings, `catalog.json` their names, search words and where each drawing sits in the pack, and `sources` in it names every source with its pinned revision, licence and what was changed. The emoji are Google's [Noto Emoji](https://github.com/googlefonts/noto-emoji) drawings under Apache-2.0 (`LICENSE-Apache-2.0.txt`) and its waved flags, which are public domain (`LICENSE-region-flags.txt`). Their order, groups and skin tones come from Google's [emoji-metadata](https://github.com/googlefonts/emoji-metadata) (Apache-2.0), their English names and search words from [CLDR](https://github.com/unicode-org/cldr-json) and the list of emoji from Unicode's `emoji-test.txt` (Unicode License v3, `LICENSE-Unicode-3.0.txt`). Nuzky's own stickers in `assets/stickers/own/` are CC0 1.0 (`CC0-1.0.txt`). `python3 -I scripts/build-stickers.py` makes the pack again from those pinned sources: it copies a gradient's inherited `gradientTransform` onto it, which usvg 0.48.1 would otherwise drop, and minifies each drawing with usvg through `scripts/sticker-pack`, which also packs them into independent zstd frames. The same sources give the same bytes. The installers carry the licence texts in `licenses/stickers/`. A placed emoji is drawn into a PNG on the user's computer; Apache-2.0 and CC0 ask nothing of the videos made with them. Emoji typed into a text or caption come from `assets/fonts/notocoloremoji/NotoColorEmoji.ttf`, Noto's colour emoji font from `2D/fonts` at the same revision, under the SIL Open Font License 1.1 (`OFL.txt` beside it), which asks nothing of the videos either. The installers carry the licence of every font in `assets/fonts/` in `licenses/fonts/`.

### Downloaded models

Models are not bundled. The app and `nuzky vision-models` download them on request from pinned commits or releases, and a file is used only when its size and SHA-256 match (`crates/vision/src/models.rs`). They can be redistributed under these licences:

| File | Model | Licence | Source |
|---|---|---|---|
| `yunet-2026may.onnx` | YuNet face detector, 2026may export | MIT, © Shiqi Yu | [opencv_zoo @ 26cc381](https://github.com/opencv/opencv_zoo/tree/26cc381e4d2594bb9f47a26eb8fd96c94a13660d/models/face_detection_yunet) |
| `face-landmarks-v2.onnx` | MediaPipe Face Mesh V2 | Apache-2.0, © Google | converted from `face_landmarker.task` float16/1 by `scripts/convert-mediapipe.py`, published with the licence and a NOTICE of the changes at [tomasmach/nuzky-models @ a4f7e3c](https://github.com/tomasmach/nuzky-models/tree/a4f7e3c99e0b1b971d69595a1c3efb64fbc18730) |
| `face-blendshapes-v2.onnx` | MediaPipe Blendshape V2 | Apache-2.0, © Google | as above |
| `selfie-segmenter.onnx` | MediaPipe Selfie Segmenter, 256×256 | Apache-2.0, © Google | as above, from `selfie_segmenter.tflite` float16/1 |
| `rvm-mobilenetv3.onnx` | Robust Video Matting, MobileNetV3, fp32; cuts the person out of every frame for clip backgrounds | GPL-3.0, Shanchuan Lin et al., ByteDance | the authors' own ONNX export, `rvm_mobilenetv3_fp32.onnx` of [PeterL1n/RobustVideoMatting release v1.0.0](https://github.com/PeterL1n/RobustVideoMatting/releases/tag/v1.0.0), source at [53d74c6](https://github.com/PeterL1n/RobustVideoMatting/tree/53d74c6826735f01f4406b5ca9075eee27bec094) |
| `birefnet-lite.onnx` | BiRefNet_lite with native `DeformConv` | MIT, © ZhengPeng | exported from [ZhengPeng7/BiRefNet_lite @ aa62cd8](https://huggingface.co/ZhengPeng7/BiRefNet_lite/tree/aa62cd87eafb9cc43056d08ef3615a14628b831d) by `scripts/convert-birefnet.py`, published with the licence and NOTICE as the release asset [nuzky-models `birefnet-lite-1`](https://github.com/tomasmach/nuzky-models/releases/tag/birefnet-lite-1) |
| `florence-2-base-ft-*-int8.onnx`, `florence-2-base-ft-tokenizer.json` | Florence-2 base, fine-tuned: picture encoder, token embeddings, text encoder and merged decoder quantised to 8 bits, and its tokenizer; describes a clip and finds what words name (`nuzky vision-models scene`) | MIT, © Microsoft | the ONNX export of [microsoft/Florence-2-base-ft](https://huggingface.co/microsoft/Florence-2-base-ft) at [onnx-community/Florence-2-base-ft @ e88a44e](https://huggingface.co/onnx-community/Florence-2-base-ft/tree/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f) |

The model cards state the MediaPipe licences: [Face Mesh V2](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20MediaPipe%20Face%20Mesh%20V2.pdf), [Blendshape V2](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20Blendshape%20V2.pdf), [Selfie Segmentation](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20MediaPipe%20Selfie%20Segmentation.pdf). Models under non-commercial, research-only or AGPL terms are not used, among them RMBG-1.4 and RMBG-2.0, SCRFD and the other InsightFace models, dlib's 68-point predictor and the pyiqa quality models.
