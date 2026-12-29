# Porting Nuzky to Blood

Nuzky's desktop app, engine, CLI and MCP server move from Rust and React to [Blood](https://github.com/anomalyco/blood). The Rust app stays in the tree as the reference until the Blood app passes everything below. The phone app (`mobile/`, `crates/mobile`) keeps using the Rust engine: moving it is work of its own that nobody has tried yet.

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
| `nz.mcp`, `nz.cli` | The crates of the same name. `nz.command.main` is the `nuzky` program of a build from source; in the app `nuzky-app cli` runs the same `nz.cli.run`, which `Contents/Resources/bin/nuzky` starts |
| `nz.app` | `crates/core` |
| `nz.shell`, `nz.ui` | `src-tauri` and `src` |
| `nz.nuzky`, `nz.nuzky_dev` | New: the app as it is released, and the one tests drive, which has no window and no sound |
| `nz.preview_stacks` | `crates/preview/examples/preview_stacks.rs`: a program that measures the preview |
| `nz.ui_gallery` | New: a program that draws every control of `nz.ui.kit` in every state into pictures |
| `nz.ui_flows` | New, tests alone: flows of `tests/e2e` that need a real session, such as cutting by the transcript. `desk_tests.blood` answers the window of `nz.ui.rig` with the code of `nz.app` that the shell calls |
| `nz.app_proof` | New: a program with one project whose jobs meet bugs, to see that the app survives them |
| `nz.blackbox` | `crates/cli/tests` |

A Rust module becomes a namespace: `crates/session/src/history.rs` is `blood/session/history.blood` in `nz.session.history`. The types of `model.rs` sit directly in `nz.model`, so other packages write `nz.model.Clip`.

## Rules

- **Toolchain:** Blood 0.0.26, pinned in `workspace.blood`. Read `blood guide language`, `ownership`, `effects`, `ffi`, `testing` and `traps`, and look a function up with `blood map --sig` before you use it.
- **Running tests:** `scripts/blood-test.sh <files> [-k words]` after every small change. It takes about 10 seconds of processor time where a plain `blood test -k` may take minutes, as it lets Blood keep and find what it worked out before. Its text says how. For types and ownership alone `blood check blood/<package>` answers in a second or two.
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

- `nz.ui.Editor` holds everything the interface knows. A message (`nz.ui.Msg`) changes it, `nz.ui.draw` draws it, and `Editor.take_asked` hands the shell what the backend has to do. Nothing in `nz.ui` waits, reads a clock or a file.
- **A screen is one file** that declares `pub struct State`. `node blood/ui/screens.mjs` finds it and writes `screens.blood`, the only place that lists screens; nobody edits that by hand. Two people who add a screen each touch no common line but there: take either side of the conflict and run it again. A test fails while the list is old.
- A screen draws only with `nz.ui.kit`, never with Blood's `ui`, so that the AI lock, the keyboard, tooltips, names for a screen reader and the colours of `DESIGN.md` come with every control. What a control lacks is added to the kit.
- What Blood's `ui` does not know of the system comes from `blood/shell/native`: the shape of the pointer (`Lay.cursor`), a held key (`Cmds.held`), the keyboard in use (`nz.ui.keys.Keyboard`), how the system writes dates, its contrast and motion settings, and what a control is to a screen reader (`voice.m`), a bar that moves the window (`Ui.on_empty` with `.Shell(.BarPressed)`), the preview window's title bar and the rest of the menu bar (`window.m`). The app driven by tests has no window, so none of it runs there; `Driver` in `nz.ui.driver` stands in for it.

`recovery.blood` is a whole screen in 60 lines, `names.blood` one without a drawing. What a file may hold, all but `State` left out when not needed:

| In the file | What it is |
|---|---|
| `pub struct State { .. }` | What only this screen needs, every field with a default. Others read it as `e.screens.recovery`, the namespace after `nz.ui.` with `_` for a dot |
| `pub enum Msg { .. }` | Its messages. A control sends them wrapped, `.To(.Recovery(.Resolve { restore: true }))`, so each file has a short `me(move m: Msg)`; `.Do(act)` is anything the editor itself does (`acts.blood`). Large contents go into a `Box` or a `Vec`, as every control keeps its message |
| `pub const PLACE: nz.ui.Place = .Dialog` | Where it hangs: `Top`, `Rail`, `Library`, `Tab` (in the library, while its tab is open), `Instead` (all of the library's place), `Preview`, `Frame` (over the project's picture, in a box as large as `nz.ui.preview.stage.Fit.shown`), `Inspector`, `Timeline`, `Ai`, `Home`, `Over`, `Dialog`, `Window`; in the top bars `TopStart`, `Export` (a running export in place of the button) and `HomeBar`; in the projects `HomePage` (in place of the cards, by `e.screens.projects.page`), `HomeBeside`, `HomeFoot` and `FirstRun`. `pub const ORDER: i64 = 1` puts it after the others of its place |
| `pub fn shows(e: nz.ui.Editor) -> bool` | Whether it is there now; without it, always |
| `pub fn draw(e: nz.ui.Editor, mut u: nz.ui.kit.Ui<nz.ui.Msg>)` | Draws it |
| `pub fn update(mut e: nz.ui.Editor, move m: Msg)` | Handles a message: changes `e` and calls its methods. `e.cmds` asks the window for the focus, a wait or the clipboard; `e.news`, `e.news_undo` and `e.error` show toasts |
| `pub fn answered(mut e: nz.ui.Editor, move about: Msg, move answer: nz.app.api.Answer)` | Gets the answer to what was asked with this message |
| `pub fn due(e: nz.ui.Editor, m: Msg, epoch: Option<str>) -> nz.ui.Due` | Works out the edits of a message when their turn comes, for `edit_from`, `run_in_turn` and `preview` |
| `pub fn heard(mut e: nz.ui.Editor, news: nz.ui.News)` | Follows what happens: another project, a new revision, playing, a job, an event of the shell |
| `pub fn key(mut e, a: nz.ui.keys.Action, held: bool) -> bool`, `pub fn escape(mut e) -> bool` | Take a key of the editor while the screen shows |
| `pub fn wanted(mut e: nz.ui.Editor, picture: str)` | A picture of the screen's own naming is missing; answer with `e.pictures.give`. Every screen hears of every name, so start yours with a prefix. Thumbnails, filmstrips and the samples of text styles (`nz.ui.swatch`) are asked for by the app itself |
| `pub fn wanted_film(mut e: nz.ui.Editor, film: str)` | The same for the frames of a picture that plays while it is pointed at; answer with `e.pictures.give_film` |
| `pub fn gathered(mut e: nz.ui.Editor)` | After all the `wanted` of a frame, for a screen that asks for many pictures in one request |
| `pub fn lands(e: nz.ui.Editor, x: f32, y: f32, media: Option<nz.ui.drop.Media>) -> Option<nz.ui.drop.Target>` | Where media dropped at this point of the window goes, None when the point is not this screen's |

- **Asking the backend.** `e.ask_for(request, about)` for what is about the open project: the answer is dropped once another one is open. `e.ask_app(request, about)` for everything else, `e.ask(request)` when nobody waits. A request that changes the project carries `e.epoch()`.
- **Changing the project.** `e.edit(cmds, coalesce: .., then: ..)` queues an edit; edits, undo and redo run one at a time. When the edit depends on the project, use `e.edit_from(message, ..)` and work it out in `due`. Another command that answers a snapshot goes through `e.run_in_turn(message)`, never `ask_for`. Edits with one `coalesce` within one drag or one stay in a field are one undo step.
- **Never waiting.** Before such an edit call `e.type_into(key, text)` or `e.drag_to(key, value)` with the same key, and draw `e.typed(key, ..)` or `e.dragged(key, ..)`: the control follows the hand and goes back to the project's value once the edit is in or was refused.
- **Settings and Get set up.** A pane is a file in `blood/ui/settings` with `opened`, which reads what it needs each time it shows, and `pane`; `nz.ui.settings.parts` has its groups and rows. A row that can be asked for gives its name of `nz.ui.settings` as `id`, and then `.Do(.OpenSettings { pane, target })` scrolls to it, lights it up and brings the keyboard. A step of Get set up is a file in `blood/ui/setup` with `body` and `way`, its one button, which the dialog puts in its footer and a pane under the step. `News.Settings` says that another pane or row shows.
- **What the interface keeps** (`e.stored`) has the names and the JSON the React app had in `localStorage`, in `ui-settings.json` of the data folder. The first start without that file takes over what the Tauri app kept in the storage of its page (`blood/shell/page_storage.blood`), from a copy, so that app finds it as it left it.
- **Tests** run a screen over `nz.ui.rig`: `rig.open(rig.sample())` is the app without a window over a stand-in backend, which applies edits with the real rules of `nz.model` and answers the rest from rules given with `backend.on`; `backend.thumbs`, `frame` and `missing` give it pictures and lost files. A flow of `tests/e2e` becomes such a test, or one in `nz.ui_flows` when it needs what the backend really does, such as where a cut lands; `nz.ui.driver` clicks, types and reads what a frame shows.
- **The preview.** The shell gives each drawn frame to `nz.ui.take_frame` and calls `nz.ui.serve_frames` at every turn of the window's loop, both with `stage.runner.now_ns()`, the clock of the frames' `due_ns`. While `serve_frames` answers true a frame waits for its time, so the loop turns again at the next refresh. The shell also keeps `e.pixels` (pixels of a point), `e.window_full` and `e.preview_full` (each window in full screen), and sets `stage.still` when the system asks for less motion.
- **What's new.** `node blood/ui/whats_new.mjs` writes the notes of `src/whats-new` into `blood/ui/whats_new/released.blood`; run it after a release adds its file. A test fails while they differ.
- **What the tour points at.** The tour finds a part of the editor by the name it gives itself with `u.known_as`: `ai-box`, `timeline-shown`, `run-card`, `preview-shown`, `library-shown`, and controls by their keys (`tour.blood`, `target`). Keep these names when such a part is drawn anew.
- **Choosing in the picture.** The crop, the pen of a mask, the brush of an object, the box of Follow and the ring for a screen's colour take the frame for themselves. `e.choosing()` says which is on, `e.choose_only(mode)` ends the others, and playing, another project or an agent's run ends all of them.
- `blood build nz.ui_gallery.main -o gallery && ./gallery <folder>` draws every control; look there before a new one is made.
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
| OpenSSL's `libcrypto`, the one FFmpeg comes with, `-lcrypto` | `nz.shell` | 3.5.10 | Apache-2.0 |
| ONNX Runtime, opened at run time | `nz.vision` | 1.28.0, Microsoft's build | MIT |
| eSpeak NG, static, `-lespeak-ng -lucd`; its English data is built into the program | `nz.vision` | 1.53.0-dev at `ee9fa7cc`, without sound output | GPL-3.0-or-later |
| QuickJS-ng, static, `-lnzquickjs` | `nz.mcp` | 0.18.0, the sources in `rquickjs-sys` 0.15.0 that the Rust app builds | MIT |

All of them may be combined in a program under GPL-3.0-or-later. The folder of each library in the cache holds its notices in `licenses`.

- **One Rust library.** Apple's linker takes at most three routines for unwinding in one program, and C++, Objective-C and Rust are three. A second Rust library with a standard library of its own would be the fourth and clash with the first, so wgpu-native and the crates of `nz.foreign` are built into one archive. `nz.gpu` and `nz.foreign` each get it under their own name, and a program that links both takes it once. Any further Rust code goes into `blood/foreign/native`.
- **A lost GPU.** `wgpuQueueSubmit`, `wgpuQueueSubmitForIndex` and `wgpuDevicePoll` report a failure to the callback for uncaptured errors, or for a lost device, where the published wgpu-native ends the process.
- **ONNX Runtime** is looked for where `NUZKY_ONNXRUNTIME` says, else beside the program (`../Frameworks` on macOS, `../lib/Nuzky` on Linux, its folder on Windows), and by a build without optimisation in `blood/vision/vendor/lib`. An optimised program outside its bundle needs the variable.
- **eSpeak NG** is the commit whose data the Rust app's `espeak-ng` crate carries. The crate is a rewrite that says some words otherwise than the library, such as a weak "and", and gives the sound of a word before "and", "or" or a bracket to the word after it. The release 1.52.0 reads past its buffers on odd text.
- FFmpeg's libraries name each other by `@loader_path` and themselves by their place in the cache, so programs and tests find them without an rpath. An installer copies the `lib` folder of the cache and changes the names.

## The app

The interface is drawn by Blood's `ui`, without a web view. The program is a small C `main` that loads Nuzky as a library, because a trap in an executable ends the process, while in a library it ends only the call: a job that hits a bug must fail with its message, as it does today, and leave the open project alone. Whatever a file, a model, an agent or a person can cause still has to be a failure and not a trap.

- `scripts/blood-app.sh <package> <folder>` builds a package that exports `nuzky_main` and `nuzky_trapped` with the C program of `blood/app/program` around it. A folder called `*.app` becomes a macOS app that needs nothing outside itself: `scripts/blood-app.sh nz.nuzky <folder>/Nuzky.app --release`. It is signed only ad hoc. Without `--release` it leaves out the optimisation of the whole program at link time, so the app is there in 10 to 20 seconds after a small change instead of about a minute; `--release --lto off` does the same for a release to try.
- `NUZKY_APART=nuzky-blood` before that command makes a copy to try beside the installed Nuzky. `main.c` gives it `NUZKY_DATA_DIR` and `NUZKY_CACHE_DIR` in folders of that name under `~/Library`, turns its updates off, and it does not register `.nuzky` files. The microphone and other permissions are asked for again. A sign-in in the keychain belongs to a data folder, so it has its own.
- A request of the interface (`nz.app.api.Request`) is a line in `blood/shell/table.blood`. Those `at_once` lists run on the thread of the window in the order they were made, everything else on a thread of its own (`beside.blood`).
- A job is a variant of `nz.shell.Work` with a line in `App.work` (`blood/shell/work.blood`), started with `App.start_job`, which registers it, reports it, catches its bugs and frees its place. A thread that is no job is an `Errand` (`jobs.blood`). What stops without being a job, such as a download of the sound library, runs in `App.errand` (`panels.blood`). The lock of `App.open` is held for a whole edit and for nothing slow.
- A layer that leans on layers with state cannot be reached from a thread, wherever it is provided. Its calls take the state with them, as `nz.app.style.Videos` does.
- **Never start `nz.nuzky` on somebody's desktop to test.** `nz.nuzky_dev` starts only with a secret in `NUZKY_TEST_BRIDGE` and then draws without a window; `blood/shell/drive.blood` lists what it can be asked over its socket; `ask` makes any request of the panels by its name (`drive_ask.blood`). Its file dialogs answer the paths in the file `NUZKY_TEST_PICK` names, one a line and read anew each time, and nothing without it. `python3 tests/blood/run.py <folder>/Nuzky.app` goes through the whole app that way, over real media, with a home and a data folder of its own for every journey; `tests/blood/README.md` says how, and where each flow of `tests/e2e` is covered.
- `nz.shell.Dev` holds what a development build takes in place of the world outside: `NUZKY_CHATGPT_ISSUER`, `NUZKY_TEST_KEYCHAIN`, `NUZKY_TEST_BROWSER`, `NUZKY_OPENED_URLS`, `NUZKY_UPDATE_URL`, `NUZKY_UPDATE_PUBKEY`, `NUZKY_UPDATE_INSTALL` and `NUZKY_COMMAND_DIRS`, as in the Rust debug build, and `NUZKY_TEST_BUGS`. Tests open nothing on the desktop: without `NUZKY_OPENED_URLS` opening a page fails.
- Work of the shell that lasts, such as a turn of the AI panel or a phone's request, is a `Chore` (`blood/shell/chores.blood`), started with `App.go`. `App.quit` has to end it.
- `nz.shell.Whole` in `blood/shell/helpers_tests.blood` is a whole app for a test, without a window and a preview: `w.ask(request)` does what the interface asks, `w.inbox.take()` is what the interface hears.
- A program that is a library does not see its arguments in `std.os.args()`: use `nz.shell.arguments()`.
- Work that may meet a bug runs in `nz.sys.traps.caught`, on a thread of its own: the preview's renderer (`blood/preview/painter.blood`), which says so and starts again, an agent's tool, which answers `TOOL_FAILED: worker panicked`, and the work of an agent's job, `JOB_FAILED: worker panicked`. `NUZKY_TEST_BUGS` names a file for `nz.nuzky_dev`; `preview`, `tool` or `job` written into it is a bug met once there (`tests/blood/bugs.py`).
- A job of the app runs in `nz.app.jobs.catching`, which does the same. A trap there becomes `CRASHED: ...`, a line in the log and an event for Help improve Nuzky. What the job held under a lock is lost with it, as with a poisoned mutex in Rust: every later use of that lock traps too.
- A trap on the thread of the window ends the app with 101. `nuzky_trapped` writes it into the log and into the file that marks the app as running, where the next start finds it.
- The text of a trap on a thread is read after the runtime cleared it (`thread_ends` in `blood/sys/native/nz_traps.c`), which holds for the pinned toolchain only. After a new one run `nz.app_proof`: a job that ends in `CRASHED: unknown error` shows that it no longer does.

Every program that runs plugins answers `plugin-sandbox` with `nz.mcp.plugins.sandbox_main()`: a plugin runs in the same program started again, so its memory, its time and a crash of the script engine stay out of the app.

## Known limits of Blood, met in 0.0.25

- `blood check` accepts code that `blood build` and `blood test` refuse. Build what you finish.
- An enum's payload cannot be changed in place: `match` and `is` only look. The variants of `ClipContent` hold structs, and a clip changes through `clip.edit_media { mut m => .. }`.

- Only a package with `ffi` can `provide` an `extern service` outside `main` and tests. A `shareable` one needs no second `provide` on a thread: the closure of `Thread.spawn` calls it as it stands.
- `@loader_path` in an `-rpath` is refused under `ffi.common`; put it under `ffi.macos`.
- Blood remembers a finished build only when it can vouch for every C source. One of over 64 MB after its `#embed`s it cannot, and then links the whole program again in every build, so large files are spread over several sources (`blood/mcp/native`).
- A package other packages depend on cannot be a program since 0.0.26: its `main` may provide nothing. So `nz.command` stands apart from `nz.cli`.
- Every `@export` name must be listed in `ffi.symbols`, although `blood check` passes without it and only `blood build` refuses.
- The language is pre-alpha and its ownership checker has known gaps. A crash in code without FFI is worth a minimal reproduction.
