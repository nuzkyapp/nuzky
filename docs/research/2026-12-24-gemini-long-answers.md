# What reaches Gemini of a long tool answer (24 Dec 2026)

Measured by Claude Opus 5.6 on Antigravity CLI 1.6.3 (`agy`), Linux, for the AI panel, which runs it as in [the earlier research](2026-12-01-antigravity-panel.md). agy on this computer was not signed in to Google, so every run used a stand-in for the Gemini API on 127.0.0.1 (`GEMINI_API_KEY`, `GOOGLE_GEMINI_BASE_URL` and `"modelProvider": "gemini"` in a home folder of the run) that logs each request. **Not verified: the real Gemini API and a Google sign-in.** The answer is cut inside agy, before it asks the model.

## What agy does

- **An MCP tool's answer of up to 10,240 bytes reaches the model whole; from 10,241 bytes the model gets only** `The output was large and was saved to: file:///…/.gemini/antigravity-cli/brain/<conversation>/.system_generated/steps/<step>/output.txt`. The bytes are UTF-8 and of all the answer's text blocks together. The panel's agent has no tool that opens a file, so the answer is lost to it.
- **A slow answer** (11 s in the run) starts with a line such as `Duration: 11s`, which counts: 10,240 bytes then came cut short, after `The tool's output was truncated due to being too long.` 9,740 bytes came whole, so Nuzky's parts keep 500 bytes free.
- **A resource** has the same limit, `[Resource offloaded to file:///…]`. One whose text fits but whose JSON around it does not (quotes are escaped) comes cut short in the same way.
- **Structured content** alone reaches the model as an empty answer; agy hands on only the text.
- **Several answers** do not add up: 24 answers of 10,200 bytes in one turn all came whole.
- **No setting found.** agy has a `max_output_bytes` for MCP tools inside, but `maxOutputBytes` or `max_output_bytes` on the server, under its `tools` or in a `toolConfig` of the agent's file changed nothing.
- **The output does not tell.** stream-json names a finished call without its answer. agy's own record of the conversation, `.system_generated/logs/transcript.jsonl` beside `steps`, holds what the model got, one line a step.

## What Nuzky does about it

The panel's bridge gets the limit in `NUZKY_ANSWER_BYTES` and hands a longer answer on in parts that fit, which the model reads with `read_more`; the agent still opens no file. Considered and left out: agy's own `view_file`, which would give the agent the user's files, held back only by agy's permission rules.
