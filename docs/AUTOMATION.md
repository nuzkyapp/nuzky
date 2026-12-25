# Automate Nuzky

Nuzky can be driven by an AI agent or by a script. An agent such as Claude Code or Codex edits the video you have open while you watch, or a project file with no window at all. A script does the same through the same tools, or with a command line program.

This page connects an agent and goes through three whole edits. The two references list everything:

- [MCP tools](MCP.md): every tool an agent or a script can call, with its inputs, answer, errors and an example.
- [Command line](CLI.md): every command of the `nuzky` program.

Both are generated from the program, and CI fails when they fall behind it. They describe the `main` branch; the version you installed may lack the newest tools.

| You want to | Use |
| --- | --- |
| Tell an AI what to do with the open video | The AI panel in Nuzky. It needs nothing from this page. |
| Do that from Claude Code, Codex or another agent | [Connect an agent](#connect-an-agent) |
| Let an agent edit while Nuzky is closed | [Edit without the app](#edit-without-the-app) |
| Write your own script or tool | [Write your own client](#write-your-own-client) |
| Work in a terminal without any AI | [The command line](#the-command-line) |

## Connect an agent

You need [Nuzky installed](../README.md#install). Open a project in it.

The quickest way: in Nuzky open **Settings › AI**, find **Agents outside Nuzky** and press **Connect** next to Claude Code, Codex or Gemini. Nuzky adds itself to that agent's settings, after a backup, and turns **Agent access** on. For Claude Desktop, Cursor, OpenCode and others the same place copies the setup for you to paste.

Then start the agent and ask: *What is in my Nuzky project?* It should name your clips.

### By hand

Agents start the installed app's own program with `mcp`:

| System | Program |
| --- | --- |
| macOS | `/Applications/Nuzky.app/Contents/MacOS/nuzky-app` |
| Linux, `.deb` | `/usr/bin/nuzky-app` |
| Linux, AUR | `/opt/nuzky/usr/bin/nuzky-app` |
| Linux, AppImage | the AppImage itself |
| Any of them, with [the `nuzky` command](#the-command-line) | `nuzky` |
| Windows, or if you are not sure | In Settings › AI, copy the setup for **Other agent**. It has the right path in it. |

**Claude Code**

```sh
claude mcp add --scope user nuzky -- /Applications/Nuzky.app/Contents/MacOS/nuzky-app mcp --current --allow-write
```

**Codex**

```sh
codex mcp add nuzky -- /Applications/Nuzky.app/Contents/MacOS/nuzky-app mcp --current --allow-write
```

On Linux also add `env_vars = ["XDG_RUNTIME_DIR"]` under `[mcp_servers.nuzky]` in `~/.codex/config.toml`. Codex leaves that variable out otherwise, and the server then does not find the open app.

**Any other MCP client** starts a local (stdio) server. Most read this form:

```json
{
  "mcpServers": {
    "nuzky": {
      "command": "/Applications/Nuzky.app/Contents/MacOS/nuzky-app",
      "args": ["mcp", "--current", "--allow-write"]
    }
  }
}
```

After connecting by hand, turn on **Agent access** in Settings › AI. Until you do, every call but `get_guide` answers `AGENT_ACCESS_OFF`.

### What the options mean

| Option | Meaning |
| --- | --- |
| `--current` | Work on whatever project is open in Nuzky. One setup serves every project, and the agent needs no restart when you open another. |
| `--project <path>` | Work on this project file. If Nuzky has it open, the edits show there live; if not, the server edits the file itself. |
| `--allow-write` | Let the agent change things. Without it, it can only look. |

## Edit without the app

With `--project` and Nuzky closed, the server does everything itself: it cuts, adds captions and exports. You need two things first:

- **A project file.** Make one in Nuzky and close it, or with `nuzky new`.
- **A speech model**, for anything that works with words. Transcribe any video once in Nuzky's Transcript tab and it is there, or run `nuzky speech-models download large-v3-turbo-q5_0 en` with the language you speak. Without the app nobody can be asked about a download, so tools that lack a model answer `MODEL_MISSING` and say how to get it. The tools that recognise speech, `transcribe` and `measure_template`, do download one thing without asking, with or without the app: the model that times English or Czech words (207 or 373 MB), unless it is there.

While the server runs, it holds the project. Opening it for writing a second time fails with `PROJECT_BUSY`.

## Three whole examples

All three were run on a 43-second talking video and a 6-second clip; the times and lengths are from those runs. Replace the paths with yours. `nuzky-app` stands for the program from the table above.

### 1. One sentence to an agent

`interview.nuzky` has one recording on its main track, with a repeated sentence and long pauses. Put this into `nuzky.json`:

```json
{
  "mcpServers": {
    "nuzky": {
      "command": "/Applications/Nuzky.app/Contents/MacOS/nuzky-app",
      "args": ["mcp", "--project", "/Users/me/Movies/interview.nuzky", "--allow-write"]
    }
  }
}
```

and tell Claude Code what you want:

```sh
claude -p "Cut the repeated sentences and long pauses out of this video, add captions and export it for Reels as interview-reel.mp4." \
  --mcp-config nuzky.json --strict-mcp-config --allowedTools mcp__nuzky
```

It took about a minute. The video went from 43.1 to 37.6 seconds, got captions and landed beside the project. `--allowedTools mcp__nuzky` lets Claude Code use Nuzky's tools without asking you before each one.

The same with Codex:

```sh
codex exec --skip-git-repo-check \
  -c 'mcp_servers.nuzky.command="/Applications/Nuzky.app/Contents/MacOS/nuzky-app"' \
  -c 'mcp_servers.nuzky.args=["mcp", "--project", "/Users/me/Movies/interview.nuzky", "--allow-write"]' \
  -c 'mcp_servers.nuzky.default_tools_approval_mode="approve"' \
  "Cut the repeated sentences and long pauses out of this video, add captions and export it for Reels as interview-reel.mp4."
```

Keep the third setting: `codex exec` cannot ask you anything, so without it Codex cancels tools that change something. Codex cut the same video to 36.9 seconds.

Not happy with the result? Open the project in Nuzky, click the clock button (**Versions**) in the top bar and restore the version before the edit. The whole edit is one version. Undo itself works only while the project stays open in Nuzky.

### 2. A script that makes the same cut every time

[`examples/rough_cut.py`](examples/rough_cut.py) does it without any AI model: it recognises the speech, cuts the repeated sentences and pauses, adds captions and exports. It uses the official MCP package for Python and [uv](https://docs.astral.sh/uv/), which fetches it.

```sh
uv run --with "mcp>=2,<3" docs/examples/rough_cut.py nuzky-app ~/Movies/interview.nuzky reel.mp4
```

```text
Recognising speech
Cutting retakes and pauses, adding captions
43.1 s became 37.5 s
Exporting
Wrote /Users/me/Movies/reel.mp4
```

These are the calls it makes, in order. Each links to its reference:

1. [`transcribe`](MCP.md#transcribe), then [`job`](MCP.md#job) with `wait` until it is done.
2. [`analyze`](MCP.md#analyze) with `kind: "retakes"`. It answers with `suggested_delete`, the words to cut.
3. [`begin_run`](MCP.md#begin_run).
4. [`edit_transcript`](MCP.md#edit_transcript) with those words.
5. [`build_captions`](MCP.md#build_captions).
6. [`end_run`](MCP.md#end_run) with `keep`, or with `discard` if anything failed, which leaves the project as it was.
7. [`export_video`](MCP.md#export_video) with a new file name, then `job` again.

### 3. Only the command line

[`examples/commentary_reel.sh`](examples/commentary_reel.sh) turns a clip into a reel with a spoken commentary and its captions. It needs the [`nuzky` program](#the-command-line).

```sh
bash docs/examples/commentary_reel.sh clip.mp4 "This is the view from my window. It rained all morning." window.nuzky window.mp4
```

It runs four commands:

```sh
nuzky new window.nuzky clip.mp4
nuzky read-aloud window.nuzky "This is the view from my window. It rained all morning." --voice en-heart --at 0.5 --captions
nuzky frame window.nuzky 1.5 window-check.png 540
nuzky render window.nuzky window.mp4 --preset reels
```

Look at `window-check.png` before you share the video: it is one frame, drawn the way the export draws it.

## What an agent may do without asking

Nuzky does not ask you before each edit. You decide once, when you connect the agent.

**Always.** Look at the project, its frames, sound and transcript. This works without `--allow-write` too. What Nuzky prepares for it, such as sound or outlines of people, stays in its own folders, and measuring a video with `measure_template` may download the model that times words.

**With `--allow-write`, without asking again:**

- Change the project. Everything between `begin_run` and `end_run` is one undo step in the open app, and one version you can go back from later. A single change by Claude Code needs neither and is a step of its own.
- Write new files, such as an export, beside the project, in your Videos folder when the project is in Nuzky's own, or where its path says. It never replaces a file that is there.
- Download a picture, a free sound from the sound library, or a YouTube video you gave the link to.
- Change what Nuzky keeps for all your projects: your editing style, templates, plugins and how tight pauses are cut. Its instructions say to agree each change of your style with you first.

**Only you, in the app.** Nuzky's MCP tools refuse an agent these:

- Turn on Agent access.
- Agree to a download of any other model, or to the terms of a voice.
- Run a plugin that has full access to your computer.
- Install a gallery plugin that has a script.

An agent that can also run commands in your terminal could still do some of it there, for example with `nuzky voices download`. That is for your agent's own permissions to stop.

**The agent has to ask you, but Nuzky cannot check that it did:** that you have the rights to a YouTube video or song, that you agree with a change of your style, that a template may be replaced, and what to do with a run a crash left unfinished.

Your agent has rules of its own on top. Claude Code asks before it first uses a tool unless you allowed it. Every tool also says whether it only reads and whether it can remove something, so a client can decide by that. [What a tool may touch](MCP.md#what-a-tool-may-touch) sorts all of them.

Nuzky works on your computer, but the agent does not have to: what it reads, such as the transcript and the frames it looks at, goes to the company behind its model. Your video files do not.

## What changes on your disk

| What | When |
| --- | --- |
| Your videos, sounds and pictures | Never |
| The project file, and its history beside it (`.history.jsonl`) | After every edit |
| `.lock` and `.checkpoint.json` beside the project | While it is being edited. Do not delete them. |
| Exports, covers, timelines, captions as `.srt` | When asked for. The tools always write a new file. On the command line it depends on the command, such as `nuzky render`, which replaces a file you name, and `nuzky timeline`, which does not. [Each command](CLI.md) says so under **Writes**. |
| New projects | `make_reels`, `nuzky new`, `nuzky template use` |
| Nuzky's own folder: transcripts, models, downloaded sounds, pictures and videos, stickers, speech read aloud, style, templates, plugins | When a tool needs it |

Do not write into a project file yourself while an agent or Nuzky has it open. Use the tools: they check every edit and keep undo working.

## What can still change

Nuzky is in alpha. Any release may rename a tool, an input or a field of an answer, without an old name staying for a while. To stay on the safe side:

- Ask the server for its tools (`tools/list`) instead of keeping a copy of them.
- Read the fields you need by name and ignore those you do not know.
- Decide by the error code, such as `SPEECH_CHANGED`. The words after it change.
- Parse only the JSON a command prints. The lines about progress change.
- Keep one version of Nuzky for a script that has to work every day.

The parts most likely to change are marked **Not settled yet** in both references. Most are tools newer than Nuzky 0.1.21, tools that rely on a small model that can be wrong, and plugins. The `nuzky` command comes with the installers from 0.1.22 on.

## Write your own client

Any MCP library works; start the server over stdio as above. What the tools expect of you:

- **Times are whole microseconds**, and a range includes its start but not its end. One second is `1000000`.
- **Words are numbered from 0**, and a range of words includes both ends. The numbers belong to one `transcript_key`. After a cut, read the transcript again.
- **Changes go into a run.** Call `begin_run`, pass its `run_id` to every change, and close it with `end_run`. Only one run is open at a time. After five minutes without a call Nuzky closes it and keeps the edits.
- **Slow work is a job.** The answer has a `job_id` and `status: "running"`. Call `job` with `action: "wait"` until the status is `done`; the outcome is in `result`.
- **Answers** are in `structuredContent`. Tools that show a picture answer with a text and a PNG instead.
- **A failed call** has `isError: true` and says `CODE: what happened`. [Errors](MCP.md#errors) explains the codes. Bad arguments are named: ``INVALID_ARGUMENTS: missing field `job_id` ``.
- **A `request_id`** makes a retry safe: the same id with the same arguments never makes the edit twice.

The server also has resources to read (`nuzky://guide`, the editing guide; `nuzky://schema`, the project format; `nuzky://plugin-guide`) and prompts (`rough_cut`, `thumbnail`, `edit_selected`) that some clients offer as commands.

## The command line

From 0.1.22 on, every Nuzky brings the `nuzky` command. It starts the installed app without its window, so it is always the same version and has the same models, style and templates.

| You installed | How you get `nuzky` | How it goes away |
| --- | --- | --- |
| Windows `-setup.exe` | It is there. Open a new terminal. | With Nuzky |
| `.deb`, `.rpm` or AUR | It is there. | With Nuzky |
| Homebrew | It is there. If you installed Nuzky before 0.1.22 and it updated itself since, press **Add** as below. | With `brew uninstall nuzky`. If you pressed **Add**, press **Remove** first. |
| macOS `.dmg` | In Nuzky open **Settings › General › Terminal** and press **Add**. macOS asks for your password, as the command goes to `/usr/local/bin`. | Press **Remove** there before you delete Nuzky, or run `sudo rm /usr/local/bin/nuzky` |
| AppImage | In the same place, press **Add**. The command goes to `~/.local/bin`. | Press **Remove** there, or run `rm ~/.local/bin/nuzky` |
| Flatpak | Run the command below once; the same place in Settings has it too. | `rm ~/.local/bin/nuzky` |

```sh
flatpak run --filesystem=~/.local/bin:create --command=nuzky app.nuzky.Nuzky command add
```

Open a new terminal and check it:

```sh
nuzky version
```

- **It says `command not found`.** On some Linux systems terminals look in `~/.local/bin` only after you log out and back in, or once you add that folder to your `PATH`. Nuzky does not change your shell's settings.
- **You have another program called `nuzky`.** Nuzky never replaces it. On Windows, yours stays first and Settings says so. Homebrew stops the install and names the file; move it away first.
- **You moved Nuzky or use two copies.** Settings says which copy `nuzky` runs, and **Use this Nuzky** changes it. An AppImage does that by itself when you open it.
- **You go back to a version before 0.1.22.** That version has no command. Press **Remove** in Settings before you go back. Otherwise `nuzky` on Windows or with an AppImage opens that version's window, and on Windows `nuzky.exe` and its folder in your `PATH` stay when you uninstall it.

With the Flatpak, `nuzky` reads and writes the files you name in your home folder, on other disks and in `/tmp`, which `nuzky mcp` leaves out. The app itself still sees only what you open in it.

`nuzky` without arguments prints its help, and [the reference](CLI.md) explains each command. `nuzky mcp` is the same server as `nuzky-app mcp`, so you can use it everywhere on this page.

To use the newest `main` instead, build it from this repository, with [the tools BUILDING.md lists](BUILDING.md) installed:

```sh
cargo build --workspace --bin nuzky
target/debug/nuzky probe clip.mov
```

## When something goes wrong

| What you see | What to do |
| --- | --- |
| `APP_NOT_RUNNING` | Open a project in Nuzky, or start the server with `--project`. |
| `AGENT_ACCESS_OFF` | Turn on Agent access in Settings › AI. |
| `APP_CLOSED` | You closed the project or opened another. With `--current` the agent's next call works on the one open now. With `--project`, restart the agent or its MCP server. |
| `READ_ONLY` | Add `--allow-write`. |
| `PROJECT_BUSY` | Close the project in Nuzky, or stop the other agent or script. |
| `RUN_BUSY` | Another agent is editing, or yours forgot `end_run`. |
| `MODEL_MISSING` | The message says which model and how to get it. For speech, transcribe a video once in Nuzky or run `nuzky speech-models download large-v3-turbo-q5_0 en`. |
| `OUTPUT_EXISTS` | Choose another file name. |
| A tool from the reference is missing | Your Nuzky is older than `main`. Update it, or build it from source. |
