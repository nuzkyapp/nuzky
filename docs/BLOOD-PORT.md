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
| `nz.model` | The pure part of `crates/engine`: `model`, `edit`, `timelines`, `format`, `chapters`, `retime`. `caps: []`, no FFI |
| `nz.ff` | FFmpeg behind a small C layer in `native/` |
| `nz.gpu` | `wgpu-native`, which takes the same WGSL as the Rust engine |
| `nz.text` | Fonts, shaping and glyphs |
| `nz.graphics` | `crates/engine/src/graphics` |
| `nz.engine` | The rest of `crates/engine` |
| `nz.session`, `nz.interchange`, `nz.preview` | The crates of the same name |
| `nz.analysis`, `nz.vision` | The crates of the same name, over the C interfaces of whisper.cpp and ONNX Runtime |
| `nz.agent`, `nz.account` | `crates/agent`; `crates/account`, `crates/oauth` and `crates/chatgpt` |
| `nz.mcp`, `nz.cli` | The crates of the same name |
| `nz.app` | `crates/core` |
| `nz.shell`, `nz.ui` | `src-tauri` and `src` |
| `nz.blackbox` | `crates/cli/tests` |

A Rust module becomes a namespace: `crates/session/src/history.rs` is `blood/session/history.blood` in `nz.session.history`. The types of `model.rs` sit directly in `nz.model`, so other packages write `nz.model.Clip`.

## Rules

- **Toolchain:** Blood 0.0.25, pinned in `workspace.blood`. Read `blood guide language`, `ownership`, `effects`, `ffi`, `testing` and `traps`, and look a function up with `blood map --sig` before you use it.
- **Names** stay the same as in Rust: `split_clip` is `split_clip`, a method `Project::format` is `Project.format`. Someone who knows the Rust file finds their way in the Blood file.
- **JSON** goes through `@derive(std.Json)`. Field names, their order, omitted fields, defaults, tags and unknown fields behave as serde does today. Check it against real files written by the Rust build, not only by a round trip.
- **Numbers:** arithmetic traps on overflow in Blood, also in release. Where Rust uses `wrapping_*`, `saturating_*` or a cast that truncates, write the same behaviour out. Integer conversions wrap silently, so clamp first where Rust would.
- **Failures:** every package has one public error type that carries the message a person reads. Messages keep their exact text, since tools and tests match on codes such as `PROJECT_BUSY`. Rust's `unwrap` on something a user can cause becomes a failure, never a trap.
- **Host access** goes through `needs`. Pure code declares none. `main` and tests `provide`.
- **C code** only calls a library that has no Blood counterpart and keeps no logic of its own. It never decides, retries or formats text. Pointers do not leave the binding package.
- **TLS and cryptography:** Blood's own are unaudited. Network traffic uses the system's TLS through a binding, and secrets stay in the system's keychain.
- **Comments:** doc comments of a public API, and nothing else beyond what `AGENTS.md` allows. Carry over a Rust comment only if it is one of these.
- **Never** run a program of either version against the user's real data. Use `scripts/isolated.sh` or `NUZKY_DATA_DIR` with a folder of your own.

## Known limits of Blood 0.0.25

- `@loader_path` in an `-rpath` is refused under `ffi.common`; put it under `ffi.macos`.
- Every `@export` name must be listed in `ffi.symbols`, although `blood check` passes without it and only `blood build` refuses.
- The language is pre-alpha and its ownership checker has known gaps. A crash in code without FFI is worth a minimal reproduction.
