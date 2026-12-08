# Plan: motion graphics the agent programs (v5, 8 Dec 2026)

Status: plan, nothing built in Nuzky. Three council rounds (GPT-6.2 Sol and Claude Opus 5.5): 7 and 6, 7 and 7, 7 and 8 out of 10; v4 took in round 3 and was not reviewed again. v5 adds what a prototype outside the app found (below); the maintainer was happy with its results. Changes since v4 are listed at the end.

## Prototype

A standalone renderer of a subset of this scene format (tiny-skia, bundled fonts, ffmpeg for footage) and a guide with four example scenes. Ten briefs, five close to an example and five not (a bar chart of three prices, a ticker of named tools, a pull quote, a route map card, myth versus reality), each went to a fresh Claude Opus 5.5 agent that saw only the guide, the brief, the transcript and the prototype's commands, and iterated on contact sheets, findings and motion numbers. Footage: the bundled talking head, a bright outdoor shot, a screen recording; 16:9 and 9:16.

- All ten agents would ship their graphic; the prototype's author judged 8 or 9 of 10 shippable, the ticker borderline (clean but plain and small).
- Re-rendered without an agent with longer names and bigger numbers, 8 of 10 held. The bar chart kept its old proportions after a price changed, and the ticker cut "Amazon Web Services" (a finding reported it). All ten held in the other orientation; the counter's plate covered chart labels in the footage on 9:16.
- Weak: every graphic sat on a plate, mostly near-black, so ten clean graphics read as one template pack; graphics on 9:16 came out small because roles are sized for 16:9; plates sometimes showed empty before their content.
- Helped: the presets (`wipe`, `rise` with clip, `grow`, `draw`, `count`, word reveal), `plate` padding, roles and `maxLines`, the findings (safe area including a pop's overshoot, reading time, cut text, fast moves), motion numbers, and rendering with other values and the other canvas, which every agent did on its own.
- Drawing time, one core, median per frame over each scene, 5 interleaved runs within 2 %: 0.5 to 2.0 ms at 1080p, 2.0 to 7.9 ms at 4K; the heaviest scene, a full-screen quote, reached p95 13.8 ms and max 18.3 ms at 4K. Cost follows the graphic's area: compositing pixels and clearing layers for opacity, wipes and clips. Not included: straight-alpha conversion (6.3 ms at 4K over a whole canvas, less over an artboard) and GPU upload.
- Not checked: audio; timing came from transcript word times.

The prototype lives in `tmp-test/motion-graphics-prototype/` of its own worktree and is not part of this repository.

## Goal

While editing, the user asks their agent for a small animated graphic that belongs in this video and gets one that looks designed: a lower third with the speaker's name, "0 → 10 000" counting up when they say the number, a checklist whose items tick as they are named, an underline that draws itself under a word, an end card. The maintainer wants it to open far more looks than fixed templates would, and it must look good.

Done means:

1. The agent adds a graphic in a run, checks it in frames and in numbers that describe its motion, fixes it, and the user undoes it in one step like any agent edit.
2. The graphic looks the same in the preview, the export, `inspect_frames` and CLI `frame`.
3. A project with a graphic opens and exports on another computer with nothing installed; opening it runs no code, and a broken or newer graphic never stops the project from opening.
4. The user changes its words, colours and final number in the Inspector without code, and moves, trims, splits, copies and deletes it like a clip; cutting words under it keeps it one clip.
5. A longer name, a bigger number or the other orientation still looks right without the agent.

## What Nuzky has today

- One renderer for preview, export and frames: `render.rs` turns clips into `Layer`s that `gpu.rs` draws one by one with their own opacity, in straight alpha (`gpu.rs:371`). `quad` centres a layer's picture on its transform (`render.rs:1349`). The GPU keeps a texture per picture `Arc` (`gpu.rs:1497`), so a new picture is a new upload. Text clips are drawn at a power-of-two scale so a scale animation keeps one raster (`render.rs:226`).
- Text: cosmic-text layout with the installed and bundled fonts (`text.rs:139`) and swash coverage placed on whole pixels (`text.rs:720`); karaoke recolours words of one layout with masks (`text.rs:288-333`). The bundled emoji font has bitmap tables only (CBDT), no outlines.
- Clips: `Media`, `Text`, `Adjustment`, `Shape`. Transitions exist only between main-track clips (`edit.rs:2316`); effects only on picture media (`edit.rs:2329`); `SetAnimation` takes any clip (`edit.rs:2300`). Split drops the first half's exit and the second half's entrance (`edit.rs:1044`); ripple delete splits every clip it crosses (`edit.rs:1097`); ripple insert grows a still clip (`edit.rs:1139`).
- Opening a project deserialises and validates it whole (`crates/session/src/lib.rs:452`), so one clip that fails either stops the project from opening.
- Plugin scripts run in rquickjs in a watched `plugin-sandbox` process with memory and time limits (`crates/mcp/src/plugins.rs:1452-1562`), and their edits apply against a matched revision (`plugins.rs:1312`). tiny-skia 0.12 is in the build through resvg (`crates/mcp/src/stickers.rs:201`).
- `Canvas::safe_area` covers only vertical canvases (`model.rs:337`) and has 21 callers. Covers drop text tracks only (`thumbnail.rs:33`). `crates/interchange` only imports CapCut and OTIO.
- Measured outside the repo, median of 5 runs each, release builds, Apple Silicon with 5 of 12 cores busy:
  - A QuickJS `draw()` of 33 primitives costs 0.07 ms per frame, 293 primitives 0.19 ms. Script speed is not why scripts stay out of the renderer; running a stranger's code at open, in a dozen render call sites, is.
  - tiny-skia drawing a lower third (plate, two lines of Inter, an underline drawn by a dash) into a full canvas: 2.3 ms at 4K, 0.5 ms at 1280×720. A full-screen graphic with a counter and five lines: 16.5 ms at 4K, 2.9 ms at 1280×720. Not included: straight-alpha conversion and GPU upload; not profiled.

## Criteria

1. Looks good by default, with an ordinary model and no designer.
2. Expressive enough for graphics nobody listed.
3. Same picture on every surface, deterministic for a given time.
4. Safe with an untrusted project.
5. Editable afterwards without code.
6. Small enough to ship in a few PRs on the existing renderer.

HTML in a browser (HyperFrames, Remotion) fails 3, 4 and 6. A WGSL generator draws no text. Lottie is written badly by models and its Rust renderer would have to match the patched wgpu. resvg does not animate SVG.

## Recommendation: the agent programs a scene; Nuzky draws the scene

The agent writes the scene as JSON, or a short JS `build(ctx)` that returns it. The script runs once, when the agent adds or replaces the graphic, in the existing `plugin-sandbox` process with no host API. The project stores only the scene, plain data that Nuzky validates and draws. Loops make a chart of 20 bars or a staggered checklist easy to write; nothing runs while the user plays, exports or opens a project.

### Model

```rust
ClipContent::Graphic {
    name: String,              // "Lower third", shown in the timeline and Inspector
    api: u32,                  // freezes presets and components
    scene: Scene,              // a newer api, or a scene that fails its checks, is kept as it was saved and drawn as nothing
    inputs: Vec<GraphicInput>, // text, colour, number; bound to node ids, a number also to sizes (below)
    values: BTreeMap<String, GraphicValue>,
    theme: Theme,              // the creator's colours and a bundled font, copied in when added
    cues: Vec<Cue>,            // named moments bound to transcript words
    scene_us: i64,             // the scene's length
    offset_us: i64,            // scene time at the clip's start
    transform: Transform,      // an offset from the anchor; scale and opacity as on any clip
}
```

Only on video tracks above the main track, like shapes. The clip's transform, keyframes, crop and mask apply to the whole graphic. Graphics take no `anim_in`/`anim_out` and no effects: validation rejects them, as do `SetAnimation` and `pasteAttributes`.

### Scene

- **Artboard.** A size in `u` (1/1080 of the shorter side) and an `anchor` to a corner, edge or the centre of the safe area: `safe_area()` on vertical canvases, a new `Canvas::title_safe()` on the others, so the 21 callers of `safe_area` stay as they are. The artboard's width and height are clamped to that area. Roles are larger on vertical canvases, by a factor tuned with the templates, and a scene may give a `portrait` artboard, anchor and layout for vertical canvases. Text wraps up to its node's `maxLines`, then shrinks to its role's minimum, then ends in an ellipsis and a finding; `maxLines: 1` makes a name shrink first. The settled size is computed once per scene, values and canvas, not per frame, so nothing jumps while nodes enter; the clip's position is the anchor plus its transform offset. The renderer and `layer_bounds` use the same function.
- **Nodes.** `text` (role `title`, `label`, `body` from a type scale; accent spans; outline and shadow from the theme), `number` (a value that animates, explicit separators, decimals, prefix and suffix, tabular figures reserved at the width of its final value), `box` (radius, fill, stroke), `ellipse`, `path` (SVG `d`, stroke, fill, `trim`). Strokes may be dashed or dotted.
- **Inputs.** A text input replaces a node's text and keeps its accent spans on the words that remain; an underline or mark whose words an edit removed disappears with a finding, and the scene stays valid. A number input sets a number's final value, or a size through a linear map or as its share of the largest of a group of inputs, so a bar chart or a progress bar keeps true proportions after an Inspector edit.
- **Layout,** resolved before motion: `stack` and `row` with `gap` and `align`; `plate` hugs its child with padding from cap height and baseline; `sameWidth` makes siblings as wide as the widest; `clip: true` on a box, plate or stack hides what moves outside it, so text can rise from behind a bar.
- **Motion.** Per node `x`, `y`, `scale`, `rotation` and `opacity` with a `pivot`, applied after layout as offsets; sizes from layout do not animate. Also animatable: `trim`, colours, a number's value, a text's `reveal` by word, which can follow the transcript's word times. Keyframes `{at, value, ease}`; eases `out`, `in`, `inOut` (cubic), `outQuint`, `outExpo`, `outBack`, `spring`. Presets `enter` (`rise`, `fade`, `pop`, `wipe`, `draw`) and `exit`, and `stagger` on a stack's children.
- **Bounds,** so an untrusted file cannot hang the app or allocate without limit: 200 nodes, 4 levels, 2000 characters of text, 8 KB of path data and 64 keyframes per property per scene; strokes, outlines and shadows up to 100 u; graphic pictures cached up to 128 MB.

Left out of v1: reveal by letter (shaped clusters), images (a logo on an end card stays a sticker clip over the graphic), gradients, blend modes, motion blur, morphing.

### Time

One clock: scene time is `offset_us` plus the time since the clip's start, and the clip shows the scene from `offset_us` to `offset_us + duration`. `enter` plays at the scene's start and `exit` before `scene_us`; other keyframes are scene times.

- Trimming an edge where the scene starts or ends changes `scene_us`, so entrance and exit stay whole, as Premiere's responsive time does.
- Split gives two clips with the same scene and `scene_us`: the first shows up to the cut, the second from it, so an entrance or a counter cut in the middle carries on in the second half instead of jumping, and neither half plays an exit or entrance at the cut. Trimming an edge made by a split moves which part of the scene shows.
- Ripple delete and ripple insert inside a graphic keep it one clip: they take out or add the time inside its scene, moving the keyframes after the point and changing `scene_us`. Twenty cut filler words under a lower third leave one lower third whose name the user still fixes in one place.

A cue stores the word as its media file and source time, resolved from the `transcript_key` index when the graphic is added, plus a `plus` in seconds. At draw time it finds the place on the timeline where that moment of the file plays nearest the graphic, so it follows cuts, speed ramps and a moved voice-over without remapping anything in `edit.rs`. When the word is no longer on the timeline, the cue keeps the time it last had and `get_state` says so.

### Rendering

`crates/engine/src/graphics.rs` lays out the scene and draws it for a time into one straight-alpha picture of the artboard with tiny-skia, at output resolution times the clip's scale, then hands it to `layer_for` as text is. Each text node is drawn once from the swash coverage and colour layer the captions use, at the largest scale it reaches rounded up to a power of two, and placed with `draw_pixmap` under the node's transform with bilinear filtering: one path for all text, emoji included, and text moves as smoothly as its plate. Graphics use a font set of only the bundled fonts, fallback included, so layout and wrapping are the same on every computer; a creator style naming another font gets Inter and the answer says so. Pictures are cached by the resolved state of the nodes, so held frames reuse one `Arc` and upload nothing. A graphic that draws nothing because of its `api` or a failed check is listed in `get_state` issues, marked in the timeline and named in the export's warnings.

### Agent workflow

- `apply_edits` `{"type":"addGraphic", startUs, durationUs, name, scene | script, inputs, values, cues, anchor}` and `updateClip` with `scene` or `script`. A script runs in the sandbox outside the session lock; its scene is applied in the run only when the clip still exists and the revision matches, with the call's `request_id`, so a late build never overwrites a newer change and one Undo removes the run. A new scene keeps the user's `values` for inputs whose id and type it still has. A script error is `GRAPHIC_BROKEN: line:column: message`; a scene error names the node id. Edits reject a scene that fails its checks.
- The answer lists findings at the scene's keyframes and every 250 ms, at most 64 moments, at low resolution: outside the safe area, text under its role's minimum or cut by an ellipsis, a move whose speed jumps at its start or end, an entrance under 150 ms, text shown shorter than its reading time, a plate shown empty, texts overlapping each other, the captions or the edge of their row.
- `inspect_frames` with `clip_id` returns a contact sheet across the graphic over the real footage, the contrast of each text against what is behind it while it is fully shown, and per node its settle time, overshoot, peak speed and the progress of trim, reveal and number at each sampled frame, because stills hide easing.
- The guide gets a short topic pointing to `nuzky://graphics-guide`: the scene reference, the design rules and the templates as worked examples.

### Looking good

- Layout, roles, the 8 u grid and the theme decide spacing, hierarchy and colour before the model chooses anything.
- Presets tuned by a person: entrances 300 to 600 ms ease-out or a gentle spring, exits 200 to 400 ms ease-in, stagger 80 to 120 ms per word, never linear for a move, a plate enters with its content instead of before it.
- Variety: the prototype's ten graphics all sat on near-black plates because the guide and its examples did. The guide asks for a look from the creator's style or the footage, and a plate only where the footage behind the text needs one; the examples differ in look (plate, outline only, colour block, type over footage).
- Four first-party templates in the scene format: lower third, counter, checklist, underline or circle that draws itself. Their look is chosen from static mocks A, B, C first; they set the bar and are the guide's examples.
- Acceptance before release: the model the AI panel picks first for a ChatGPT sign-in, named in the result, gets 10 prompts, half matching a template and half not ("a bar chart of my three prices", "a ticker of the tools I name"), on a talking head, a bright outdoor shot and a screen recording, vertical and 16:9. Pass: a person would ship at least 8 of 10 as they are, nothing breaks after a long name or the other orientation is set in the Inspector, and they beat the same prompts done today from text and shape clips.

### Every surface

Preview, export, CLI `frame`, `inspect_frames`, `layer_bounds`, covers and `thumbnail_frames` drop graphics explicitly, `validate.rs` checks data only and marks a bad graphic instead of failing the project, `get_state` summary (name, inputs, cues, findings, issues), split, trims and ripple as above, copy and paste keep everything, frontend types and store, timeline name and icon, Inspector inputs behind the AI lock with a keyboard path and the project epoch, the `nuzky-edit` skill.

### Phases

1. Engine: model, scene checks, layout and fitting, the tiny-skia renderer, the time rules in `edit.rs`, cue resolution; parity across preview, export and `frame`; 4K cost measured with conversion and upload.
2. Agent: `addGraphic`, scripts in the sandbox, findings, `inspect_frames` for graphics, guide, the four templates after the mocks.
3. App: timeline, Inspector inputs, issues in the preview and export; the acceptance run.

Each phase is one PR; together larger than shapes (#475: 58 files, +1681 lines).

Later, when needed: graphics in `covered_faces`, findings under the Inspector inputs, reveal by letter, images.

## Risks

- A full-screen graphic that moves all the time costs up to about 18 ms to draw per frame at 4K before conversion and upload (prototype max 18.3 ms), so it slows a 4K export; held frames cost nothing. Convert alpha over the artboard only; measure in phase 1 and draw at a lower internal size only if needed.
- Scenes that pass every check and still look generic: the templates and the acceptance run are the guard.

## Changes since v4

From the prototype: number inputs can drive sizes; text edits keep accents and degrade a lost mark instead of invalidating the scene; larger roles and an optional `portrait` layout on vertical canvases; wrap before shrink; dashed strokes, `sameWidth`, colour keyframes, decimals and word reveal on transcript times; a guide and examples that vary the look; findings for empty plates and row overflow, contrast only while text is fully shown; 4K numbers from real scenes.

## Changes since v3

- One clock with `scene_us` and `offset_us`: a split carries the animation on in both halves; ripple delete and insert keep a graphic one clip; no split on ripple insert (both reviewers).
- Cues bound to a moment of a media file and resolved at draw time, so a moved voice-over and deleted words are handled without remapping (Sol).
- Artboard clamped to the safe area with shrink, wrap and ellipsis; settled size once per scene, values and canvas; `title_safe()` as a new method (both).
- One text path from swash coverage at a power-of-two scale, placed with bilinear filtering; no outlines; only bundled fonts, fallback included (both).
- A broken or newer scene is kept and drawn as nothing instead of stopping the project from opening; bounds on path data, strokes and cache (both).
- Rebuilds keep the user's values; graphics reject clip animations and effects (Opus, Sol).
- Cut from v1: graphics in `covered_faces`, findings under the Inspector inputs, clip effects on graphics; findings sampled at keyframes and every 250 ms instead of every frame (both).
