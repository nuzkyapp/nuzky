# Nuzky

Nuzky is an open-source desktop video editor (GPL-3.0-or-later). The Rust workspace is in `crates/` (engine, session, mcp, cli, analysis, vision, agent and others), the Tauri 2 shell in `src-tauri/` and the React + zustand UI in `src/`. Everything in the repository is in English.

`DESIGN.md` (how the app looks) and `docs/INTERACTION.md` (how it behaves) are the law for the UI: read the part your change touches. Update `docs/INTERACTION.md` in the same PR when behaviour changes. Update `DESIGN.md` only when a general rule changes, one that holds across screens; never describe a single element, screen or value in it, the code already does. `skills/nuzky-edit/` is the guide Nuzky serves to agents that edit videos (`nuzky://guide`), not instructions for you.

- Rust tests: `cargo test --workspace <name>`, with `--lib` or `--test <file>` to start fewer binaries; `cargo test -p <crate>` builds whisper.cpp and FFmpeg again. Frontend: `npm run lint` and `npm run build`. CI runs `.github/workflows/checks.yml`.
- Keep the test suite small: most changes need no new test. Add one only for a failure a user would feel (lost work, a wrong preview or export, a crash, a security hole) that no existing test catches, and extend an existing test before you write another. A new UI flow is only for a new user journey. Wording, looks and rare combinations get no test.
- Never run the app, the CLI or `nuzky mcp` against the user's real data folders: it would open their last project or attach to their running app. `scripts/repro.py` and `scripts/isolated.sh` isolate themselves. Do not delete `~/.cache/nuzky/deps`.

## Hazards no check catches

- Drive the app only through `scripts/repro.py`: it isolates the user's data and, except on Windows, keeps windows off their desktop. Runs of several checkouts go side by side on ports of their own, and one more waits for its turn by itself; stop only your own processes.
- Use your checkout's own `target/`; never point two checkouts at one. `scripts/seed-target.sh` starts a new checkout's `target/` from another worktree's build; without it, the first build is a full one of several gigabytes.
- A new network destination, or new data sent to one, is the maintainer's decision. `scripts/repo-rules.test.mjs` catches only a new Rust file that uses a known network library, not TypeScript or JavaScript, a new address or new data in a file it already lists.
- Rebase before you open a pull request. After that only a conflict needs a rebase, clippy and the affected tests again; otherwise merge even when `main` changed the same files. GitHub runs the whole suite when a pull request changes something Rust reads, so locally run only the affected tests.

## Reach every surface

The UI, the engine, the MCP tools, the CLI and the export share one project, and the most common defect is a change that works only on the path you tried. Plan every backend change for the phone app too (`mobile/`, `crates/mobile`): put the logic in a shared crate such as `crates/core`, not in `src-tauri/`. Tests and lints catch the mechanical part; they do not catch:

- A new model field or `EditCmd` without validation in `crates/session/src/validate.rs`, or one that looks different in the preview, thumbnails (`crates/core/src/thumbs.rs`), the export or the CLI `frame`.
- A new `EditCmd` that agents can send but `skills/nuzky-edit/SKILL.md` does not explain, or that the frontend (`src/lib/api.ts`, `src/lib/store.ts`) does not handle.
- A new control that ignores the AI lock (`useLockReason`, `lockedProps` in `src/components/ui.tsx`), has no keyboard path or does not say why it is disabled.
- An async operation tied to a project that does not carry the project epoch (`sessionEpoch` in the frontend, `expected_epoch` in Tauri commands and jobs) and check it before it writes and again before the frontend uses the answer; the same for an account switch.
- A tool or command whose answer changed while its entry in `docs/reference/` still shows the old one. `docs/MCP.md` and `docs/CLI.md` are generated from the tools, their access rules and the CLI help, and CI fails when they are out of date. After changing any of those, write them again and commit them:

  ```sh
  NUZKY_WRITE_REFERENCE=1 cargo test --workspace --locked --test cli reference
  ```

  A new tool or command first needs an entry in `docs/reference/mcp.json` or `docs/reference/cli.json`; the command prints one to fill in. Run its example for real, with data from `scripts/isolated.sh`, and put in what it answered. When these pages conflict in a merge, take either side and run the command.
- New media reading without a test on phone media (rotation, VFR, HEVC) against an FFmpeg reference.

## Code review rules

These apply to automated PR review. Report only P0 and P1 findings a user would feel: lost or overwritten media or projects, a project that no longer opens, a preview that differs from the export, a cut or sound that drifts, a crash or hang on ordinary phone media, an untrusted file that reaches the network or foreign files, an AI agent that bypasses the lock or undo, a job that cannot be stopped, a failure swallowed without telling the user, and stutter or waiting the user notices. Every finding needs a reachable scenario and an impact. Leave out missing tests alone, theoretical races, exotic inputs, style and anything outside the PR. In a repeated review, look only at the commits since the last round.
