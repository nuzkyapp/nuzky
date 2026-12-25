---
name: nuzky-plugin
description: Write, try and fix a Nuzky plugin, a small script that adds an edit Nuzky lacks, through Nuzky MCP.
---

# Write a Nuzky plugin

A plugin is a small JavaScript file that reads the project and returns edits, or, with full access, does whatever a program on the user's computer can, such as exporting the timeline as XML or uploading the video. The user asks for an edit Nuzky does not have ("delete every clip shorter than a second", "put my end card on every video"), you write it once, and it becomes a button in the app's Plugins panel that they can run on any project, with inputs they set. A plugin can also add looks, such as VHS, that the user puts on clips (Effects below). Plugins live in Nuzky's own data folder, so they survive updates, and a project a plugin edited opens anywhere without it.

## What a plugin can and cannot do

- It reads: the project, with its clips as `get_state(clip_ids)` gives them, the clips the user selected, the playhead, the values of its inputs and, when it asks for them, the words of the transcript and the silences, loudness and beats Nuzky finds in the sound.
- It returns edits, the same EditCmd JSON as `apply_edits`. Nuzky applies them as ONE batch: all of them or none. The user undoes them in one step.
- After its edits it may ask for three of Nuzky's own tools: captions, zooms and motion (Nuzky's tools below). They join the same batch and the same undo step.
- Without full access it cannot read or write files, reach the network or start processes. With `"fullAccess": true` it can, through `nuzky.fs`, `nuzky.fetch` and `nuzky.exec` (Full access below), once the user allowed it. Either way it cannot use timers or import modules: there is no `require`, `import`, `setTimeout` or `process`. `Math`, `Date`, `JSON`, strings, arrays and regular expressions work. `run` must return its result, not a Promise.
- It cannot add media of its own choosing: `addAssets` is refused, so are reel candidates pointing at a new project file. It works with the assets the project already has (`addClip`, `replaceClip` with an existing `assetId`) and with its own pictures and sounds, such as a logo or a beep (Pictures and sounds below).
- The user can turn it on to run by itself after every import they make in the app, or before every export, with the inputs they last set. Only the user turns that on, in the app; you and the plugin cannot. Such a run gets no selection and the playhead at 0, and may meet the same project again, after another import or the next export. Write a plugin meant for that to change nothing when its work is already done, such as a logo already in the corner, and say so in `message`.
- Its effects, if it has any, are WGSL functions Nuzky checks and draws per pixel of a clip; a plugin that only adds effects has no plugin.js, no button and nothing to run (Effects below).
- It runs at most 60 seconds, 10 minutes with full access, with 256 MB of memory for the script. It runs in a process of its own, where Nuzky also applies its edits to a copy of the project first; that process may take at most 1 GB. plugin.js is at most 1 MB and a run returns at most 5000 edits.

## Files

`save_plugin` writes them into `plugins/<id>/` of Nuzky's data folder: `plugin.json` (the manifest), `plugin.js`, an optional `README.md` the app shows, and `effects/<id>.wgsl` for each effect. Never write them yourself.

```json
{
  "nuzkyPlugin": 2,
  "id": "remove-short-clips",
  "name": "Remove short clips",
  "description": "Deletes clips shorter than a length you choose, such as stray frames left between cuts.",
  "version": "1.0.0",
  "action": "Remove clips",
  "needs": [],
  "inputs": [
    { "type": "number", "id": "minSeconds", "label": "Shorter than", "min": 0.1, "max": 10, "step": 0.1, "default": 1, "unit": "s" }
  ]
}
```

- `nuzkyPlugin` is the plugin API, 4; plugins made for 1 to 3 still run, but one that ships files or effects, or needs silences, loudness or beats, needs 2, one with `fullAccess` needs 3, and one with an effect's `kind`, `author` or `license` needs 4. `list_plugins` gives the `api` this Nuzky runs, and an older Nuzky refuses a plugin for a newer API with PLUGIN_API_NEWER.
- `id`: 1 to 40 lowercase letters, digits and dashes, not `nuzky`, which names Nuzky's own effects; also the folder's name. Saving with the same id replaces the plugin and keeps the old files as plugin.prev.json, plugin.prev.js and effects/<id>.prev.wgsl.
- `name` (at most 40 characters), `description` (300), `version` (20) and `action`, the verb on its button (24, "Run" when left out), or `actions` for several buttons (A richer panel below). Write them in the user's language, plainly, saying what will happen.
- `needs`: what the plugin reads beyond the project, any of `"words"` (the transcript), `"silences"`, `"loudness"` and `"beats"` (found in the sound; these three need `nuzkyPlugin` 2). Ask only for what `run` uses: finding them in a long video takes a while the first time.
- `inputs`, at most 20, each with `id` (letters, digits and `_`), `label` (at most 40 characters), `type` and `default`:
  - `number`: `min`, `max`, `step`, `default`, optional `unit` such as `"s"` or `"%"`.
  - `toggle`: `default` true or false.
  - `choice`: `options` `[{"value": "main", "label": "Main track"}]`, `default` one of the values.
  - `text`: `default`, at most 500 characters.
  - `color`: `default` such as `"#FFCC00"`.
  - `multi` (API 2): checkboxes, `options` as for `choice` and `default` a list of the values checked, such as `[]`. Its value is that list.
- `files`: the plugin's own pictures and sounds by file name, such as `["logo.png"]` (Pictures and sounds below).
- `tools`: Nuzky's tools `run` may ask for, any of `"build_captions"`, `"apply_zooms"` and `"apply_motion"`, with `"nuzkyPlugin": 2` (Nuzky's tools below). The first two read the transcript, so they need `"needs": ["words"]`. List only the ones `run` uses: the app tells the user what the plugin does from them.
- `fullAccess`: `true` with `"nuzkyPlugin": 3` lets `run` reach the user's files, the internet and other programs (Full access below). Ask for it only when the plugin needs it: the user has to allow it, and the Gallery warns about it.

Ask the user only for what changes between runs. A value the plugin can work out from the project is not an input.

### A richer panel

With `"nuzkyPlugin": 2` a plugin with many inputs can group them, show some only when they matter, offer rows it finds in the project and have more than one button. The panel is data: Nuzky draws it with its own controls and shows every text as plain text, so markup, links and styles in a label show as the characters they are. There is no HTML and no script in the panel, and an unknown field such as `html` makes plugin.json invalid.

```json
{
  "nuzkyPlugin": 2,
  "id": "title-cards",
  "name": "Title cards",
  "description": "Puts a title card before the clips you choose.",
  "version": "1.0.0",
  "actions": [{ "id": "add", "label": "Add cards" }, { "id": "remove", "label": "Remove cards" }],
  "inputs": [
    { "type": "choice", "id": "clip", "label": "Before", "options": "dynamic" },
    { "type": "toggle", "id": "custom", "label": "Own text", "default": false },
    { "type": "text", "id": "text", "label": "Text", "default": "Part 1", "when": { "input": "custom", "equals": true } },
    { "type": "multi", "id": "look", "label": "Look", "options": [{ "value": "bold", "label": "Bold" }, { "value": "shadow", "label": "Shadow" }], "default": ["bold"] }
  ],
  "sections": [{ "label": "Text", "inputs": ["custom", "text"] }, { "label": "Style", "inputs": ["look"] }]
}
```

- `actions`: 1 to 4 buttons `{id, label}`, the first the prominent one. They replace `action`. `ctx.action` is the `id` of the one the user pressed, so `run` can do something else for each, such as add or remove. The preview shows what the first one would do. A plugin without `actions` has one, `run`, with `action` as its label. `id` is 1 to 40 letters, digits, `-` and `_`; `label` at most 24 characters.
- `sections`: at most 10 groups `{label, inputs}` with a heading of at most 40 characters, in this order, each input in at most one. Inputs in no section come first, without a heading.
- `when: {input, equals}` on an input shows it only while an earlier `toggle` or `choice` with listed options has that value, or one of a list of values (`"equals": ["fast", "faster"]`). A hidden input still has its value in `ctx.inputs`, so check the same condition in `run`.
- `"options": "dynamic"` on a `choice` or `multi`: the rows come from the project, such as its clips or texts. Leave out `default`; the choice starts with none, `""`, and the checkboxes with `[]`. Return the rows from `run` in `items`, every time it runs: `{edits, message, items: {clip: [{value: "clip-2", label: "Interview"}]}}`, at most 500 rows an input, `value` and `label` plain text of at most 100 characters without line breaks, values distinct. The preview's run gives the panel its rows. The real run gets them again from `run`, and a value that is no longer one of them, such as a clip deleted since, fails with INVALID_INPUT and changes nothing.

## plugin.js

```js
function run(ctx) {
  nuzky.progress(0.5);
  nuzky.log("clips:", ctx.project.tracks[0].clips.length);
  return { edits: [{ type: "renameProject", name: ctx.inputs.title }], message: "Renamed the project." };
}
```

`run(ctx)` returns an array of edits, or `{edits, message, items, tools}`, where `message` is one sentence for the user, at most 500 characters, such as "Removed 6 clips.", `items` the rows of dynamic inputs (A richer panel above) and `tools` the calls of Nuzky's tools to make after the edits (Nuzky's tools below). Return no edits and a message saying why when there is nothing to do.

`ctx`:

- `api`: 3.
- `preview`: true while Nuzky shows what the plugin would do, as `run_plugin` with `dry_run` does; false when it really runs. A plugin with full access returns before it touches a file, the network or a program while it is true.
- `project`: the project whole, with every clip as `get_state(clip_ids)` gives it, not the rows `get_state` answers by itself: `canvas`, `assets`, `tracks` (bottom to top; `tracks[0]` is the main track, id `"main"`), each with `clips` `{id, startUs, durationUs, content, animIn, animOut, keyframes, transitionIn}`, `duration_us`, `thumbnails`, `selection`, `playhead_us`. `content.type` is `"media"` (`assetId`, `sourceInUs`, `speed`, `volume`, `transform`…) or `"text"` (`text`, `style`, `transform`).
- `inputs`: every input's value by id, checked against the manifest; those the user did not set have their default.
- `action`: the `id` of the button pressed, `"run"` for a plugin without `actions`.
- `selection`: ids of the clips the user selected, maybe none.
- `playheadUs`: where the playhead is.
- `files`: each of the manifest's files by name, `{assetId, kind, width, height, durationUs}`, such as `ctx.files["logo.png"].assetId`. `kind` is `"image"` or `"audio"`; a picture has `durationUs` 0, a sound `width` and `height` 0.
- `words`: only with `"needs": ["words"]`, the timeline's words, numbered as `get_transcript` numbers them: `{i, start_us, end_us, text, p}`. Without a transcript the run fails with TRANSCRIPT_MISSING, so the user transcribes first.
- `transcriptKey`: with `words`, the `transcript_key` that numbers them, for `apply_zooms`.
- `silences`, `loudness`, `beats`: only when `needs` names them. Nuzky finds them in the sound of every media clip whose file has sound, on every track, muted or not, and places them on the timeline through the clip: times are timeline microseconds within the clip, a sped-up clip's are shorter, and the part of the file a clip does not play is left out. Each entry names its `clip_id`, `track_id` and `asset_id`, so keep the clips you want, such as `track_id === "main"` for the main track's own sound. The levels are the file's, before the clip's volume and fades.
  - `silences`: `[{clip_id, track_id, asset_id, start_us, end_us}]` in timeline order, every quiet stretch of at least 0.1 s of the file, unpadded. Quiet is at most 6 dB above the level the quietest tenth of the file stays under, and never above -35 dBFS, so it follows the room's own noise. Choose your own minimum length, and keep a margin on each side so speech does not start abruptly.
  - `loudness`: one `{clip_id, track_id, asset_id, start_us, end_us, times_us, dbfs}` per clip, in track and clip order. `dbfs[i]` is the RMS level in dBFS of the window starting at `times_us[i]` and lasting until `times_us[i + 1]`, the last one until `end_us`; -120 is digital silence. A window is 0.1 s of the file, longer for files of many hours, counted from where the clip starts playing it, so the first and last measure what the clip plays to within a tenth of a window.
  - `beats`: one `{clip_id, track_id, asset_id, start_us, end_us, bpm, confidence, beats_us, downbeats_us, steady_from_us, drops, sections}` per clip, as `analyze` finds the beat. `bpm` is the tempo heard on the timeline. Under a `confidence` of 0.3 there is no beat worth cutting to, as in speech. `beats_us` is every beat in the clip, `downbeats_us` those that start a 4/4 bar; beats before `steady_from_us` continue the beat's grid back to the start without being heard. `drops` `[{at_us, rise_db}]` are bars where the music gets at least 6 dB louder; `sections` `[{at_us, level_db}]` start where the level changes by 6 dB, the first at the clip's start when it began before.

Host functions: `nuzky.progress(fraction)` reports 0..1 for a long run; `nuzky.log(...values)` keeps a line (objects as JSON), at most the last 200, which come back to you with the result and with an error.

## Full access

With `"fullAccess": true` and `"nuzkyPlugin": 3`, a plugin can do what the user could: export the project in another editor's format, send it to a service, run FFmpeg or another program the user has. The project still changes only through the edits it returns.

- The user allows it in the app before it first runs, and again whenever plugin.json or plugin.js changes, so every version you save waits for them. Only the user runs it, from its button or its automatic runs: `run_plugin` refuses to run it for you with PLUGIN_FULL_ACCESS, though `dry_run` works. Tell the user to open it in Plugins and press its button.
- A preview never reaches anything: while `ctx.preview` is true every function below throws PLUGIN_PREVIEW. Start `run` with `if (ctx.preview) return [];`, or return the edits it would make without touching anything. The app then says it works outside the project, and its button stays on.
- A button can ask where to work: `"actions": [{"id": "save", "label": "Export XML", "ask": {"kind": "save", "extensions": ["xml"], "name": "{project}.xml"}}]`. Pressing it opens the system's dialog, `save` to choose a new file (the dialog asks before replacing one), `open` to choose a file or `folder` a folder, and `ctx.file` is the absolute path chosen; Cancel runs nothing. `name` is what a save dialog suggests, `{project}` standing for the project's name. Its automatic runs cannot ask, so a plugin whose first button asks fails them with PLUGIN_NEEDS_FILE.
- `ctx.paths`: `project` (the .nuzky file), `projectDir`, `media` (each asset's absolute path by its id), `plugin` (its own folder), `home`, `documents`, `downloads`, `desktop`, `videos` and `temp`; a folder this system does not have is null. `ctx.file` is null when the button asks for nothing.

Functions, each synchronous, throwing an Error that says what failed:

- `nuzky.fs.read(path)` returns UTF-8 text; `nuzky.fs.readBytes(path)` a Uint8Array. At most 128 MB at once.
- `nuzky.fs.write(path, data)` creates or replaces the file, `nuzky.fs.append(path, data)` adds to it; `data` is a string, a Uint8Array or an ArrayBuffer. The folder must exist.
- `nuzky.fs.list(dir)` returns `[{name, path, isDir, size}]` by name; `nuzky.fs.stat(path)` returns `{isDir, isFile, size, modifiedMs}`, or null when nothing is there.
- `nuzky.fs.mkdir(path)` makes it with its parents; `nuzky.fs.remove(path)` deletes a file, or a folder with everything in it; `nuzky.fs.rename(from, to)` and `nuzky.fs.copy(from, to)`.
- `nuzky.fetch(url, {method, headers, body, binary})` makes an HTTP request and returns `{status, ok, headers, body}`; `body` is text, or a Uint8Array with `binary: true`. A status such as 404 does not throw; a failed connection does.
- `nuzky.exec(program, args, {cwd, env, input})` runs a program, found on the user's PATH, waits for it and returns `{code, stdout, stderr}`; `input` goes to its standard input. Stop ends it and the programs it started.

Never delete or overwrite the user's media or projects: write next to them, or where the user chose with `ask`. The Export XML example (`examples/export-xml`) writes the timeline as Final Cut Pro 7 XML where the user chose:

```js
function run(ctx) {
  if (ctx.preview) return [];
  const xml = toXml(ctx.project, ctx.paths.media);
  nuzky.fs.write(ctx.file, xml);
  return { edits: [], message: "Saved the XML." };
}
```

## Times and edits

Every time is an integer number of microseconds: one second is `1000000`. Round what you compute with `Math.round`. Timeline times count from the start of the video, source times (`sourceInUs`) from the start of the file.

The edits apply in order, each to the project the edits before it left:

- The main track is magnetic: its clips sit back to back from 0. Deleting, trimming or splitting a main-track clip moves every later clip, and what lies over it on other tracks moves with it. Plan from the project in `ctx` and work from the end of the timeline backwards, or use one edit that takes all the times at once (`deleteClips` with every id, `rippleDeleteRanges` with every range).
- An edit cannot name a clip another edit of the same batch makes: a split's second half, an added text and a pasted clip get ids of their own. An added text takes its length, place and animations with it (`durationUs`, `transform`, `animIn`, `animOut`); to add any other clip with settings of its own, paste it whole (`pasteClips`).

The edits plugins use most, as JSON:

Delete clips; on the main track the gaps close.

```json
{"type": "deleteClips", "clipIds": ["clip-1", "clip-2"]}
```

Cut timeline ranges out of every track and close the gaps, so the picture, sound and captions stay together.

```json
{"type": "rippleDeleteRanges", "ranges": [{"startUs": 2000000, "endUs": 2500000}, {"startUs": 8000000, "endUs": 9000000}]}
```

Split a clip at a timeline time, and trim one: `startUs` and `durationUs` on the timeline, `sourceInUs` where in its file it starts.

```json
{"type": "splitClip", "clipId": "clip-1", "atUs": 1500000}
```

```json
{"type": "trimClip", "clipId": "clip-1", "startUs": 0, "durationUs": 1200000, "sourceInUs": 300000}
```

Move a clip to a time, optionally on another track.

```json
{"type": "moveClip", "clipId": "clip-3", "startUs": 4000000}
```

Change a clip: any of `transform`, `volume`, `text`, `style`, `speed`, `reverse`, `ramp`, `adjust`, `fadeInUs`, `fadeOutUs`, `cleanVoice`, `normalize`…; what you leave out stays.

```json
{"type": "updateClip", "clipId": "clip-1", "volume": 0.5, "fadeOutUs": 500000}
```

```json
{"type": "updateClip", "clipId": "title-1", "text": "New title", "transform": {"x": 0, "y": -0.3, "scale": 1, "rotation": 0, "opacity": 1}}
```

Add a text for `durationUs`, 3 seconds without it, or paste a whole text clip with its own length onto a free text track at `atUs`. A pasted clip needs `id`, `startUs` and `durationUs`, but gets a new id and lands at `atUs`.

```json
{"type": "addText", "startUs": 0, "text": "Hook", "style": {"fontSize": 120, "color": "#FFCC00", "bold": true}}
```

```json
{"type": "pasteClips", "atUs": 12000000, "clips": [{"trackId": "card", "trackKind": "text", "clip": {"id": "card", "startUs": 0, "durationUs": 3000000, "content": {"type": "text", "text": "Follow for more", "style": {"fontSize": 96, "color": "#FFFFFF", "bold": true}, "transform": {"x": 0, "y": 0.3, "scale": 1, "rotation": 0, "opacity": 1}}}}]}
```

Captions with exact times, one text track named Captions; `build_captions` makes them from the words better, so use this only for text the transcript does not have.

```json
{"type": "addCaptions", "segments": [{"startUs": 0, "endUs": 1200000, "text": "Wait for it"}], "style": {"fontSize": 80, "color": "#FFFFFF", "bold": true}}
```

Put a project asset on the timeline: on the main track by default, or at `startUs` on `trackId`.

```json
{"type": "addClip", "assetId": "asset-1", "startUs": 0, "trackId": "track-2"}
```

Animate: an entrance or exit, a transition into a main-track clip from the one before it, keyframes relative to the clip's start.

```json
{"type": "setAnimation", "clipId": "title-1", "slot": "in", "animation": {"kind": "pop", "durationUs": 300000}}
```

```json
{"type": "setTransition", "clipId": "clip-2", "transition": {"kind": "dissolve", "durationUs": 500000}}
```

```json
{"type": "setKeyframes", "clipId": "clip-1", "keyframes": [{"tUs": 0, "transform": {"x": 0, "y": 0, "scale": 1, "rotation": 0, "opacity": 1}}, {"tUs": 2000000, "transform": {"x": 0, "y": 0, "scale": 1.2, "rotation": 0, "opacity": 1}, "ease": "smooth"}]}
```

Mute or hide a track, and rename the project.

```json
{"type": "updateTrack", "trackId": "track-2", "muted": true}
```

```json
{"type": "renameProject", "name": "Final cut"}
```

`apply_edits`'s schema (`nuzky://schema` for the project) lists every edit and field. Only `apply_edits` takes `stylePreset`: a plugin sends the whole `style`, as `text_styles(names: ["Poster"])` gives it.

## Pictures and sounds

A plugin can ship its own pictures and sounds, such as a logo for the corner or a beep over a swear word. List them in the manifest's `files` with `"nuzkyPlugin": 2`, and give them to `save_plugin` in `files`, each name to the absolute path of a file on this computer, such as a picture `import_web_image` downloaded; Nuzky copies them into the plugin's folder. Leave out a file the folder already has.

- A name is 1 to 60 letters, digits, dots, dashes and `_`, without a folder, not a name Windows keeps for a device (`CON`, `NUL`, `COM1`…), not another name's in other capitals, and ends in `.png`, `.jpg`, `.jpeg` or `.webp` for a picture, or `.mp3`, `.wav`, `.m4a`, `.aac` or `.flac` for a sound. At most 20 files of at most 20 MB each; a picture at most 8192 px a side and 25 megapixels.
- Each must be a plain file, never a link, and what its name says: Nuzky reads it as it reads any media. A sound holds no picture, such as an MP3's cover.
- The script never reads the files. Place one by its `assetId` from `ctx.files` with `addSticker`, `addClip`, `addPictureInPicture`, `addOverlay` or `replaceClip`. Nuzky copies it into its own folder and adds it to the project's media in the same batch, only when an edit names it, so the run is still one undo step. The project never refers to the plugin's folder, so it keeps working after the plugin is deleted. A dry run answers the names it would add in `adds`; a run answers them in `added`. Run again, the plugin places the copy the project already has.

A logo in the top right corner for the whole video:

```json
{"type": "addSticker", "assetId": "<ctx.files[\"logo.png\"].assetId>", "startUs": 0, "durationUs": 12000000, "transform": {"x": 0.35, "y": -0.4, "scale": 0.2, "rotation": 0, "opacity": 1}}
```

## Nuzky's tools

A plugin can use three of the tools you have, so it need not work out captions or zooms itself:

- `build_captions`: captions from the transcript, in the creator's style or a `style_preset`.
- `apply_zooms`: punch-ins on word ranges of `ctx.words`, with `transcript_key: ctx.transcriptKey`.
- `apply_motion`: a push-in, pull-out or Ken Burns move on a clip or a range.

Name them in the manifest's `tools`, then return the calls in `tools`, each `{tool, args}` with the same arguments as the MCP tool, but without `run_id` and `request_id`, which join the calls to the plugin's run, and without `project_name`, since a plugin does not name the project. Nuzky makes them after the plugin's edits, in order, each on the project the ones before left, and applies everything as one batch, so the user undoes it in one step. When any call fails, nothing applies, the plugin's own edits included. At most 20 calls.

- None of them transcribes, downloads or prepares sound. Without a transcript, a plugin that needs words fails with TRANSCRIPT_MISSING before it runs, so the user transcribes first.
- Word numbers are those of `ctx.words`, so `apply_zooms` needs the plugin's own edits to leave the words where they are. After a cut on the main track it fails with SPEECH_CHANGED.
- A call the manifest's `tools` does not name is refused with PLUGIN_FORBIDDEN_TOOL, and so is every tool not listed here.
- `run_plugin` with `dry_run` makes the calls on the copy, so `valid` and `error` cover them too. The app's preview only names them ("Then adds captions and zooms"); they run when the user runs the plugin.

```js
function run(ctx) {
  const loud = ctx.words.filter((w) => w.text.endsWith("!")).map((w) => ({ from: w.i, to: w.i, scale: 1.2 }));
  const tools = [{ tool: "build_captions", args: { style_preset: "hormozi" } }];
  if (loud.length) tools.push({ tool: "apply_zooms", args: { transcript_key: ctx.transcriptKey, zooms: loud } });
  return { edits: [], tools, message: "Added captions and zoomed in on every exclamation." };
}
```

## Effects

A plugin can also add a look, such as VHS or a glitch, that the user puts on a video or image clip in the Adjust tab under Effects. An effect is one WGSL function in `effects/<id>.wgsl` that Nuzky calls for every pixel of the clip's picture before it places the clip; its result replaces the picture, so the clip's position, crop, shape, background, Adjust, animations and transitions work as without it. The project keeps only the effect's name, version and settings: on a computer without the plugin the clip is drawn and exported without it, and Nuzky says so and offers to look in the Gallery. With another version installed than the project was made with, the effect draws and Nuzky says that it may look different, so raise `version` whenever the look changes.

The manifest lists them in `effects`, at most 8, each with `id` (lowercase letters, digits and dashes, also the file's name), `name` (at most 40 characters) and `params`: `number`, `toggle` and `color` entries written as inputs are. A plugin that only adds effects needs no plugin.js, so it has no button and cannot run after import or before export, and its manifest has no `needs`, `inputs`, `sections`, `actions`, `files` or `tools`, as the VHS example:

```json
{
  "nuzkyPlugin": 2,
  "id": "vhs",
  "name": "VHS",
  "description": "Makes a clip look like a worn video tape: bleeding colour, scanlines and grain.",
  "version": "1.0.0",
  "effects": [
    {
      "id": "vhs",
      "name": "VHS",
      "params": [
        { "type": "number", "id": "amount", "label": "Amount", "min": 0, "max": 1, "step": 0.05, "default": 0.6 },
        { "type": "toggle", "id": "lines", "label": "Scanlines", "default": true },
        { "type": "color", "id": "tint", "label": "Tint", "default": "#FFC890" }
      ]
    }
  ]
}
```

The function is `fn effect(p: Pixel) -> vec4<f32>` and returns straight-alpha RGBA, 0 to 1; Nuzky clamps it and makes NaN transparent. `Pixel` has:

- `uv`: where in the clip, 0..1 from its top left, upright as the clip shows, also on a rotated or mirrored phone video.
- `color`: the clip's colour there, straight alpha, already converted from HDR.
- `size`: the clip's size in canvas pixels, the same in the preview and the export. The effect draws on that grid in both (finer for a clip scaled up), and a smaller preview shrinks the result, so work in `p.uv * p.size` for anything measured in pixels and the preview shows the export's lines and grain from further away.
- `time`: seconds since the clip started, on the timeline, so playback, scrubbing and export agree.
- `seed`: a number of the clip's own, the same wherever it is drawn.
- `params`: 16 floats, the params in manifest order: a number or toggle (0 or 1) takes one slot, a colour three (red, green, blue, 0..1). Nuzky keeps each value within the manifest's bounds.

Nuzky's helpers: `nuzky_source(uv)` reads the clip's picture at any point, clamped to its edges; `nuzky_hash(vec3<u32>) -> u32`, `nuzky_random(vec3<u32>) -> f32` (0..1) and `nuzky_noise(p: vec2<f32>, seed: u32) -> f32` (smooth, 0..1, one cell per unit) give noise that is the same on every GPU. Use them, not `sin` tricks, for grain. `nuzky_duration() -> f32` is the clip's length on the timeline in seconds (an adjustment layer's own length), so an effect can die away by the clip's end: `let left = 1.0 - clamp(p.time / max(nuzky_duration(), 0.001), 0.0, 1.0);`. `nuzky_frame() -> vec4<f32>` is the part of the clip's picture the video's frame shows, as left, top, width and height in `uv`: a wide clip filling a vertical video shows only its middle, so measure anything that belongs to the screen, such as a lens, dark corners or the size of grain, in it: `let f = nuzky_frame(); let at = (p.uv - f.xy) / f.zw;`.

What Nuzky refuses, so no effect can stall or crash the preview:

- Loops (`for`, `while`, `loop`): write the few steps out, or call a function for each.
- Textures, buffers, uniforms and every global but `var<private>`; read the picture only through `nuzky_source`, at most 16 times per pixel, counting the calls inside your own functions.
- More than 4096 operations per pixel with what it calls, any value over 1 KB (a variable, a `let`, an argument or a result), `discard`, derivatives (`dpdx`), barriers, atomics, `override` and entry points of its own.
- Names that start with `nuzky_`, and a struct named `Pixel`: they are Nuzky's. Of its functions, call only the five helpers above.
- A file over 16 KB.

An effect that passes and still takes the GPU longer than 2 s for a frame of the preview is left out of the preview and of `inspect_frames` for the rest of the session; an export waits for it and has it. Whole-frame effects, such as one over every clip at once, and wide blurs are out of reach.

The VHS example (`examples/vhs` beside this guide):

```wgsl
// A worn video tape: red and blue drift apart, every other row is darker, and grain changes every frame.
// params: 0 amount, 1 scanlines (0 or 1), 2..4 tint (red, green, blue).
fn effect(p: Pixel) -> vec4<f32> {
    let amount = p.params[0];
    let tint = vec3<f32>(p.params[2], p.params[3], p.params[4]);
    // Up to 4 canvas pixels sideways, so the preview and the export drift alike.
    let shift = vec2<f32>(4.0 * amount / p.size.x, 0.0);
    var rgb = vec3<f32>(nuzky_source(p.uv + shift).r, p.color.g, nuzky_source(p.uv - shift).b);
    // Bands 6 canvas pixels high across the picture as shown.
    let row = u32(floor(p.uv.y * p.size.y / 6.0));
    rgb *= 1.0 - p.params[1] * amount * 0.45 * f32(row % 2u);
    // Grain from the clip's seed and the frame, the same on every GPU.
    let frame = u32(p.time * 30.0);
    let cell = vec2<u32>(p.uv * p.size / 2.0);
    rgb += (nuzky_random(vec3<u32>(cell, frame ^ p.seed)) - 0.5) * 0.15 * amount;
    rgb = mix(rgb, rgb * tint, 0.4 * amount);
    return vec4<f32>(rgb, p.color.a);
}
```

Save the effects with the manifest: `save_plugin(manifest, effects: {"vhs": "<the WGSL>"})`. PLUGIN_BROKEN names the file, line and column (`effects/vhs.wgsl:12:5: an effect cannot use loops…`). Then put it on a clip in your run and look at it:

```json
{"type": "setEffects", "clipId": "clip-1", "effects": [{"plugin": "vhs", "effect": "vhs", "name": "VHS", "version": "1.0.0", "params": {"amount": 0.8, "lines": true, "tint": "#FFC890"}}]}
```

`setEffects` replaces the clip's effects, at most four, drawn in order; an empty list removes them. `inspect_frames` shows the result; `get_state` lists in `effect_issues` an effect the project is drawn without, with why, also one that only the preview goes without.

### Transitions and colours

With `"nuzkyPlugin": 4` an effect's `kind` says where it goes: `"effect"` (the default) on a clip, `"color"` on a clip too but listed under Filters, `"transition"` on a cut. Everything above holds for each kind: the file `effects/<id>.wgsl`, `params`, the helpers and the limits.

A colour is `fn effect(p: Pixel) -> vec4<f32>` that works from `p.color` alone: it may not call `nuzky_source`.

A transition is `fn transition(p: Pixel) -> vec4<f32>`, called for every pixel of the frame, not of a clip. `nuzky_from(uv)` reads the picture before the cut and `nuzky_to(uv)` the one after it, together at most 16 times per pixel. Its `Pixel` has `progress`, 0 to 1 over the transition, in place of `color`; `uv` runs over the frame, `size` is the frame in canvas pixels, and `time` and `nuzky_duration()` count the transition. Return exactly `nuzky_from(p.uv)` at `progress` 0 and `nuzky_to(p.uv)` at 1, or the picture jumps where it starts or ends. In an HDR export 1 is the white of SDR and highlights are brighter, up to about 2, so do not clamp what you pass on. A colour a transition makes itself, or takes from a param, comes out more saturated there the stronger it is; near-white and grey stay the same. `nuzky_frame` is not there.

```wgsl
fn transition(p: Pixel) -> vec4<f32> {
    let soft = 0.05;
    let edge = p.progress * (1.0 + soft);
    return mix(nuzky_from(p.uv), nuzky_to(p.uv), smoothstep(0.0, soft, edge - p.uv.x));
}
```

`setTransition` puts it on the cut before a clip. `kind` is the plain transition a computer without the plugin shows, so choose `dissolve`:

```json
{"type": "setTransition", "clipId": "clip-2", "transition": {"kind": "dissolve", "durationUs": 600000, "look": {"plugin": "paper-tear", "effect": "paper-tear", "name": "Paper tear", "version": "1.0.0", "params": {"rough": 0.6}}}}
```

Three whole examples beside this guide: `examples/rain-on-glass` (an effect), `examples/paper-tear` (a transition) and `examples/dusk` (a colour).

## Try it

1. Read `get_state`, and a few of its clips with `clip_ids`, so you know the project the plugin will meet, and write the plugin for any project, not only this one.
2. `save_plugin(manifest, script, readme, files)`. PLUGIN_BROKEN names the field of plugin.json, or the line and column of plugin.js (`plugin.js:3:1: SyntaxError: …`). Fix it and save again.
3. `run_plugin(id, inputs, dry_run: true)` changes nothing. Check `edits`, `adds`, `tools`, `message`, `logs` and `items`; `valid: false` with `error` says which edit or tool call would fail. Give `action` to try another of its buttons. Try the inputs the user will use, and an edge such as no selection.
4. `begin_run`, then `run_plugin(id, inputs, run_id)`. Its edits join your run. A long run answers with a job: wait with `job` action `wait`. A plugin that needs silences, loudness or beats first prepares the sound of each file Nuzky has not prepared yet, as part of that job.
5. `inspect_frames` where it changed something, and `get_state`. If it is wrong, `end_run` with discard, or keep and `undo_run`, fix the plugin and try again.
6. Tell the user the plugin is in their Plugins panel, what it does and what its inputs mean. When they want it every time, tell them to turn on Run after import or Run before export there.

## Share it

People find shared plugins in the Gallery of the Plugins tab, and shared effects, transitions and colours also in the Effects, Transitions and Filters tabs. The list is github.com/nuzkyapp/nuzky-plugins; its maintainer reviews every plugin.

1. Put `"nuzkyPlugin": 4`, `author` and `license` into plugin.json, each at most 60 characters. `license` is an SPDX id such as `MIT` or `GPL-3.0-or-later`, and it has to be your own work or allow sharing.
2. Run `nuzky gallery prepare <folder>`. It draws the picture of each effect, `effects/<id>.jpg`, and then checks the folder exactly as the Gallery does. `--picture <image>` draws over your own picture instead of Nuzky's landscape; give it twice for a transition, from the first to the second.
3. Open a pull request that adds the folder as `plugins/<id>/`.

A picture is a JPEG 320 pixels wide of frames 180 pixels high one under another, at most 16 and 256 KB: an effect or a transition plays them, a colour has exactly two, without it and with it. The Gallery takes only `plugin.json`, `plugin.js` (which a plugin that only adds effects leaves out), a `README.md` beside them, the files the manifest's `files` names, and `effects/<id>.wgsl` and `effects/<id>.jpg` for each of its effects, each name in lowercase letters, digits, dots, dashes and `_`. It refuses an effect whose WGSL does not pass the check `save_plugin` makes. The Gallery tells people what the plugin reads and does from its `needs`, `files`, `effects`, `actions` and `fullAccess`, so list exactly what `run` uses.

A change needs a higher `version`: projects remember the one they used. Installing from the Gallery turns off the plugin's Run after import and Run before export. A plugin with a script is never installed with one click or by an agent: the user reads what it does in the Gallery first.

## Errors

- PLUGIN_NOT_FOUND: no plugin with that id; `list_plugins`.
- PLUGIN_BROKEN: plugin.json, plugin.js or an effect's WGSL is invalid, or one of its files is missing, a link or not the picture or sound its name says; the message says where.
- PLUGIN_NO_SCRIPT: the plugin only adds effects, so there is nothing to run; put its effects on a clip with `setEffects`.
- PLUGIN_API_NEWER: it needs a newer Nuzky. PLUGIN_API_OLD: it was made for an older one.
- INVALID_INPUT: `<input> must be …`, outside its bounds or options, or not an input of the plugin; `"<label>": the one you chose is gone. Choose another.`, a dynamic row gone since the preview, named by the input's label; or an action the plugin does not have.
- TRANSCRIPT_MISSING: it needs the words; `transcribe` first.
- MEDIA_MISSING: it needs the sound of a file that is missing; the user relinks it.
- PLUGIN_FAILED: the script threw, with `plugin.js:<line>:<column>`, or returned something that is not edits; the last lines of its log follow.
- PLUGIN_TIMEOUT: it ran longer than 60 seconds, or 10 minutes with full access. CANCELLED or RUN_STOPPED: the user stopped it.
- PLUGIN_OUT_OF_MEMORY: the script took more than its 256 MB, or its edits applied to the copy of the project took more than 1 GB. Make it keep and change less at once, such as fewer clips or fewer keyframes per clip. A script that runs out of memory while QuickJS makes its error fails with `the script threw null` instead.
- PLUGIN_TOO_MANY_EDITS: more than 5000 edits.
- PLUGIN_FORBIDDEN_EDIT: `edit <index> (<type>)` would add a file; place the plugin's own files by their `assetId` in `ctx.files`.
- PLUGIN_BAD_EDIT: `edit <index> (<type>): …` is not a valid edit or does not apply (index counts from 0), or the edits together leave the project invalid.
- PLUGIN_FORBIDDEN_TOOL: `tools[<index>] (<tool>)` is not in the manifest's `tools`, or not a tool plugins can use.
- PLUGIN_BAD_TOOL: `tools[<index>] (<tool>): …` has arguments the tool does not take or longer than 16 KB, a text in them over 200 characters, or its result does not apply; `build_captions` makes captions once a run, so a second call, or one after the plugin's own `addCaptions`, is refused. A call that fails inside the tool keeps the tool's own code first, such as `SPEECH_CHANGED: tools[1] (apply_zooms): …`.
- PLUGIN_FULL_ACCESS: the plugin has full access, so only the user runs it; `dry_run` still works. PLUGIN_NOT_ALLOWED: the user has not allowed this version of it yet. PLUGIN_NEEDS_FILE: its button asks for a file, so it runs only when pressed. PLUGIN_PREVIEW: a preview called `nuzky.fs`, `nuzky.fetch` or `nuzky.exec`; return before them while `ctx.preview` is true.
- PLUGIN_TOO_MANY_TOOLS: more than 20 calls. PLUGIN_TOO_BIG: a tool's result would make the project too large. The tools are planned in the plugin's own process, so they count toward its 1 GB, its 60 seconds and Stop.

After any error nothing was applied.
