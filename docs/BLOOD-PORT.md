# Porting Nuzky to Blood

Nuzky's desktop app, engine, CLI and MCP server move from Rust and React to [Blood](https://github.com/anomalyco/blood). The Rust app stays in the tree as the reference until the Blood app passes everything below. The phone app (`mobile/`, `crates/mobile`) keeps using the Rust engine: Blood 0.0.25 cannot build a static library for Android.

The port changes the language, not the product. Project files, sidecars, caches, settings, the MCP tools and their answers, the CLI and its output, and what a frame or an export looks and sounds like all stay as they are. A user must be able to open today's projects in the Blood app and go back.

## Order

1. Tests that drive the finished program from outside (`crates/cli/tests`) move first. They take the program from `NUZKY_BIN` and must pass against the Rust build before anything is measured against them.
2. Each package then starts with its own tests and the signatures they need, followed by the code that makes them pass.
3. Packages go bottom up: model, bindings, engine, session, analysis and vision, MCP and CLI, app logic, shell, UI.

A package is done when its tests are ported and pass, and its output matches the Rust build on the same input. A test that cannot be ported is listed with the reason in the pull request; it is never dropped quietly, weakened or skipped.

## Packages

Blood code lives in `blood/<name>/`, one package per folder, with `workspace.blood` in the root of the repository. Names start with `nz.`, because Blood's own packages already use names such as `mcp` and `core`.

| Package | From |
|---|---|
| `nz.serde` | New: `serde` and `serde_json` as Nuzky uses them, a deriver over `std.Json`. Pure |
| `nz.unicode` | New: normalisation, full case mapping, line breaking, bidi, scripts and language detection. Pure |
| `nz.sys` | New: HTTPS, keychain, variables, notices and what else several packages ask of the system |
| `nz.model` | The pure part of `crates/engine`: `model`, `edit`, `timelines`, `format`, `chapters`, `retime`, and the pure functions of `effects`, `speech`, `layout`, `render` and `graphics` that edits need. `caps: []`, no FFI |
| `nz.ff` | FFmpeg behind a small C layer in `native/` |
| `nz.gpu` | `wgpu-native`, which takes the same WGSL as the Rust engine |
| `nz.foreign` | C interfaces of the Rust libraries that stay: naga, usvg and resvg, zyphra-textnorm, i_overlay. `nz.foreign.shaders` holds the checks of `plugin_effects.rs` for effects and materials |
| `nz.skia` | New: the parts of tiny-skia, kurbo and earcut that Nuzky draws with. Pure |
| `nz.text` | Fonts, shaping and glyphs, over HarfBuzz and FreeType |
| `nz.graphics` | `crates/engine/src/graphics` |
| `nz.engine` | The rest of `crates/engine` |
| `nz.session`, `nz.interchange`, `nz.preview` | The crates of the same name |
| `nz.analysis`, `nz.vision` | The crates of the same name, over the C interfaces of whisper.cpp and ONNX Runtime |
| `nz.analyze` | `crates/analysis/src/main.rs`, the program `nuzky-analyze` |
| `nz.agent`, `nz.account` | `crates/agent`; `crates/account`, `crates/oauth` and `crates/chatgpt` |
| `nz.mcp`, `nz.cli` | The crates of the same name |
| `nz.app` | `crates/core` |
| `nz.shell`, `nz.ui` | `src-tauri` and `src` |
| `nz.ui_gallery` | New: a program that draws every control of `nz.ui.kit` in every state into pictures |
| `nz.app_proof` | New: a program with one project whose jobs meet bugs, to see that the app survives them |
| `nz.blackbox` | `crates/cli/tests` |

A Rust module becomes a namespace: `crates/session/src/history.rs` is `blood/session/history.blood` in `nz.session.history`. The types of `model.rs` sit directly in `nz.model`, so other packages write `nz.model.Clip`.

## Rules

- **Toolchain:** Blood 0.0.25, pinned in `workspace.blood`. Read `blood guide language`, `ownership`, `effects`, `ffi`, `testing` and `traps`, and look a function up with `blood map --sig` before you use it.
- **Names** stay the same as in Rust: `split_clip` is `split_clip`, a method `Project::format` is `Project.format`. Someone who knows the Rust file finds their way in the Blood file.
- **JSON** of anything serde writes today goes through the deriver of `nz.serde`; `@derive(std.Json)` alone cannot skip a default or tell `null` from a missing field. Field names, their order, omitted fields, defaults, tags and unknown fields behave as serde does today. Check it against real files written by the Rust build, not only by a round trip.
- **Numbers:** arithmetic traps on overflow in Blood, also in release. Where Rust uses `wrapping_*`, `saturating_*` or a cast that truncates, write the same behaviour out. Integer conversions wrap silently, so clamp first where Rust would.
- **Failures:** every package has one public error type that carries the message a person reads. Messages keep their exact text, since tools and tests match on codes such as `PROJECT_BUSY`. Rust's `unwrap` on something a user can cause becomes a failure, never a trap.
- **Errors:** `nz.model.Error { message, causes }` is the error of every package above `nz.model`, unless callers tell kinds apart. `message` is what `{}` printed in Rust and `Error.full` what `{:#}` printed.
- **State:** Blood has no mutable globals, and no closure that captures can be stored. A Rust `static` with a value lives in the package's `Kept` service over a shared handle, which a thread provides again for itself (`Kept.Over`). A stored callback becomes a `std.sync.Sink` of events. Every service that a job needs is `shareable`.
- **Threads:** a job runs on a thread of its own from `std.sys.Thread.spawn`, not in the task pool, which has only as many places as the computer has processors.
- **Host access** goes through `needs`. Pure code declares none. `main` and tests `provide`.
- **Libraries** that Nuzky does not write stay libraries: FFmpeg, wgpu-native, whisper.cpp, ONNX Runtime, eSpeak NG, HarfBuzz, FreeType and those of `nz.foreign`. All of them are fetched or built by `scripts/blood-deps.sh` into a folder outside git.
- **C code** only calls a library that has no Blood counterpart and keeps no logic of its own. It never decides, retries or formats text. Pointers do not leave the binding package.
- **TLS and cryptography:** Blood's own are unaudited. Network traffic uses the system's TLS through a binding, and secrets stay in the system's keychain.
- **Comments:** doc comments of a public API, and nothing else beyond what `AGENTS.md` allows. Carry over a Rust comment only if it is one of these.
- **Never** run a program of either version against the user's real data. Use `scripts/isolated.sh` or `NUZKY_DATA_DIR` with a folder of your own.

## Interface

- A screen is a function `fn screen(s: State, mut u: nz.ui.kit.Ui<Msg>)` and an `update` that changes the state for a message. It draws only with `nz.ui.kit`, never with Blood's `ui`, so that the AI lock, the keyboard, tooltips, names for a screen reader and the colours of `DESIGN.md` come with every control. What a control lacks is added to the kit.
- `blood build nz.ui_gallery.main -o gallery && ./gallery <folder>` draws every control; look there before a new one is made.
- A flow of `tests/e2e` becomes a test with `nz.ui.driver`, which clicks, types and reads what a frame shows without a window.
- The icons are the font of Lucide 1.52.0 (ISC), `blood/ui/fonts`.

## Native libraries

`scripts/blood-deps.sh` fetches or builds them once, from sources pinned by checksum, into `~/.cache/nuzky-blood/deps`, which all checkouts share, and copies them into `blood/<package>/vendor` (`include`, `lib`, `share`), which git ignores. Run it in a new checkout and after a merge that changed it; when all is there it does nothing. A package folder that does not exist yet is passed over. It needs Xcode's command line tools, cmake and cargo, and knows only macOS on Apple silicon so far.

| Library | Package | Version | Licence |
|---|---|---|---|
| FFmpeg, shared, with dav1d, LAME, mpg123, libvpx, OpenSSL, Opus, SVT-AV1, x264 and x265 | `nz.ff` | 8.1.3, Homebrew's build for macOS 15 of the release the Rust app links | GPL-3.0-or-later; BSD-2-Clause, LGPL-2.0-or-later, LGPL-2.1, BSD-3-Clause, Apache-2.0, BSD-3-Clause, BSD-3-Clause-Clear, GPL-2.0-or-later, GPL-2.0-or-later |
| wgpu-native, `-lwgpu_native` | `nz.gpu` | 29.0.1.1 with `scripts/blood-deps/wgpu-native.patch` | MIT or Apache-2.0 |
| naga, usvg and resvg, zyphra-textnorm, i_overlay, `-lnuzky_foreign` | `nz.foreign` | 30.0.1 of `nuzkyapp/wgpu`, 0.48.1, 0.3.2, 9.4.0, as in `Cargo.lock` | MIT or Apache-2.0; the same; MIT, Apache-2.0 and Unicode-3.0; MIT or Apache-2.0 |
| HarfBuzz and FreeType, static | `nz.text` | 12.3.0 with `scripts/blood-deps/harfbuzz.patch`; 2.14.3 with `scripts/blood-deps/freetype.patch` | MIT (old style); FTL or GPL-2.0 |
| whisper.cpp with ggml, static | `nz.analysis` | 1.8.3 with the patch of `nuzkyapp/whisper-rs` | MIT |
| ONNX Runtime, opened at run time | `nz.vision` | 1.28.0, Microsoft's build | MIT |
| eSpeak NG, static, `-lespeak-ng -lucd`, with its English data in `share` | `nz.vision` | 1.52.0 without sound output | GPL-3.0-or-later |

All of them may be combined in a program under GPL-3.0-or-later. The folder of each library in the cache holds its notices in `licenses`.

- **One Rust library.** Apple's linker takes at most three routines for unwinding in one program, and C++, Objective-C and Rust are three. A second Rust library with a standard library of its own would be the fourth and clash with the first, so wgpu-native and the crates of `nz.foreign` are built into one archive. `nz.gpu` and `nz.foreign` each get it under their own name, and a program that links both takes it once. Any further Rust code goes into `blood/foreign/native`.
- **A lost GPU.** `wgpuQueueSubmit`, `wgpuQueueSubmitForIndex` and `wgpuDevicePoll` report a failure to the callback for uncaptured errors, or for a lost device, where the published wgpu-native ends the process.
- **ONNX Runtime** is looked for where `NUZKY_ONNXRUNTIME` says, else beside the program (`../Frameworks` on macOS, `../lib/Nuzky` on Linux, its folder on Windows), and by a build without optimisation in `blood/vision/vendor/lib`. An optimised program outside its bundle needs the variable.
- FFmpeg's libraries name each other by `@loader_path` and themselves by their place in the cache, so programs and tests find them without an rpath. An installer copies the `lib` folder of the cache and changes the names.

## The app

The interface is drawn by Blood's `ui`, without a web view. The program is a small C `main` that loads Nuzky as a library, because a trap in an executable ends the process, while in a library it ends only the call: a job that hits a bug must fail with its message, as it does today, and leave the open project alone. Whatever a file, a model, an agent or a person can cause still has to be a failure and not a trap.

- `scripts/blood-app.sh <package> <folder>` builds a package that exports `nuzky_main` and `nuzky_trapped` with the C program of `blood/app/program` around it.
- A job runs in `nz.app.jobs.catching`, on a thread of its own. A trap there becomes `CRASHED: ...`, a line in the log and an event for Help improve Nuzky. What the job held under a lock is lost with it, as with a poisoned mutex in Rust: every later use of that lock traps too.
- A trap on the thread of the window ends the app with 101. `nuzky_trapped` writes it into the log and into the file that marks the app as running, where the next start finds it.
- The text of a trap on a thread is read after the runtime cleared it (`thread_ends` in `blood/app/native/traps.c`), which holds for the pinned toolchain only. After a new one run `nz.app_proof`: a job that ends in `CRASHED: unknown error` shows that it no longer does.

## Known limits of Blood 0.0.25

- `blood check` accepts code that `blood build` and `blood test` refuse. Build what you finish.
- An enum's payload cannot be changed in place: `match` and `is` only look. The variants of `ClipContent` hold structs, and a clip changes through `clip.edit_media { mut m => .. }`.

- Only a package with `ffi` can `provide` an `extern service` outside `main` and tests. A `shareable` one needs no second `provide` on a thread: the closure of `Thread.spawn` calls it as it stands.
- `@loader_path` in an `-rpath` is refused under `ffi.common`; put it under `ffi.macos`.
- Every `@export` name must be listed in `ffi.symbols`, although `blood check` passes without it and only `blood build` refuses.
- The language is pre-alpha and its ownership checker has known gaps. A crash in code without FFI is worth a minimal reproduction.
