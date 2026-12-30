# Eye contact correction for a read script (14 Dec 2026)

Research by Claude Opus 5.5, with three council rounds by GPT-6.2 Sol and a second Claude Opus 5.5, for the question whether Nuzky can make a take read as eye contact when the speaker reads a script placed next to the lens, without a heavy new model. Measurements and prototypes ran on one of the maintainer's iPhone takes (1080×1920 after rotation, HEVC 10-bit HLG, 30 fps, waist-up, glasses) in which he talks to the lens and does not read; reading footage is untested. Each point says whether it was **run** or **read**. Harnesses: `tmp-test/eye-contact/` (not committed).

## Verdict

- **No new model is needed for small angles.** **Run:** with MediaPipe Face Mesh landmarks (the model family Nuzky ships), sliding the iris disc rigidly inside the eye opening, with the lids fixed and the sclera stretched towards the corners, stayed sharp at 6× zoom for 2-3 px shifts in every direction, and the catchlight stayed compact. Over 8 s it cut the horizontal spread of the iris from 5.1 to 1.9 px without adding frame-to-frame jitter.
- **Shooting carries the vertical part.** **Run:** on a real downward glance the upper lid dropped 1.5-1.9 px against the eye corners while the iris moved 0.4-0.5 px, so vertical gaze shows mostly in the lids. Moving the lids back to their at-lens position reopened the eye cleanly in stills, but the same move undoes squints and smiles. **Read:** viewers are about an order of magnitude less sensitive to gaze below the eyes than to the sides or above ([Chen, CHI 2002](https://dl.acm.org/doi/10.1145/503376.503386)). So v1 puts the reading line just below the lens and corrects only horizontally.
- **The heavy options lose.** **Read:** LivePortrait's eye retargeting drives lid opening, not gaze direction, and it regenerates a 256/512 px face crop. Small learned eye warps (DeepWarp, Intel ECC-Net, Flx-gaze) have no weights or training data under a licence this repository can ship: the public gaze datasets are non-commercial ([docs/BUILDING.md](../BUILDING.md)). 3D eye-region fitting (GazeDirector) gains nothing under about 10°.
- **The first step costs no code.** A take read from a line 2-3 cm below the lens may already pass as eye contact. Phase 0 below decides that before any implementation.

## Measured on the test take

- **Run:** face width 198 px, eye width 37 px, iris diameter 16.6 px. 1 px of iris shift is about 3.4° of gaze, so the whole correction for a text line 3-6° off is 1-2 px at this framing and 2-3× more in a head-and-shoulders framing.
- **Run:** iris-centre jitter relative to the eye corners, frame to frame, open eyes: 0.64-0.66 px horizontally and 0.38-0.39 px vertically with landmarks from each frame alone (as Nuzky's `FaceMesh` crops from a fresh face box each frame, `crates/vision/src/nets.rs`), 0.27-0.36 px and 0.18-0.19 px when the crop follows the previous frame's landmarks (MediaPipe VIDEO mode).
- **Run:** 14 blinks in 30 s; 5.5 % of frames have a blink score of 0.5 or more.
- **Run:** a sampler a renderer can use (one tap of the original frame per output pixel, taps clamped back inside the eye opening instead of inpainting the lids) looked the same as the inpainting prototype at 6×.
- **Run:** the per-eye warp touches a patch of about 100×60 px; 241 frames with landmarks twice and an H.264 encode took 3.2 s on an Apple Silicon Mac.

## Prior art

- **Read:** NVIDIA Maxine/Broadcast Eye Contact is reliable within about 20° and fades back above a configurable threshold; reviewers report snap-back, an unblinking stare and pops on blinks ([SDK properties](https://docs.nvidia.com/maxine/ar/1.1.0/API/Architecture/properties.html)). All of these tools are live and see only the past; offline correction can filter in both directions and calibrate per take.
- **Read:** Aspectus, a live macOS tool, rejected its geometric gaze estimator on visual quality and its learned estimator failed a fresh session ([status](https://github.com/anxchywl/Aspectus#current-status)). The plan below avoids an absolute gaze estimator: it compares each take with its own at-lens frames.
- **Read:** [jadamsowers/eye-contact](https://github.com/jadamsowers/eye-contact) (MIT code, CC BY-NC weights) and amanvicky/Open-Broadcast warp the iris geometrically and do not move the lids.

## Plan

### Shooting

- Phone upside down so the lens is at its bottom edge; the laptop's reading line right under it, 2-3 cm below the lens at about 90 cm from the eyes (about 1.5-2° down). Angles count against the distance to the text.
- A narrow column: at most 8 cm wide, 4-5 words a line, a large font.
- Dark mode text (light on black) at low brightness, the laptop screen tilted a little, light off-axis from the glasses, so the screen does not reflect over the irises.
- The column centred under the lens: the correction turns the eyes towards where they look most of the take.
- If the correction fails, a beam-splitter teleprompter for the phone needs no software at all.

### v1 scope

- Horizontal correction only, lids fixed, no vertical warp.
- Target: g_lens(t) = g_ref + (θ_lens(t) − θ_lens(ref)), where θ_lens is the direction to the lens in head coordinates from the head pose (PnP on rigid mesh points, filtered over about ±300 ms). Without it, a head turn of 5° while looking at the lens looks like a gaze error and the correction would take eye contact away.
- Mapping: g' = g_lens + 0.25 (g − g_lens), so reading sweeps shrink and stay alive, and natural glances pass through.
- One delta for both eyes: the mean of their offsets in degrees, each eye against its own reference, turned into pixels with each eye's own iris size. This cuts noise by √2 and the eyes never squint against each other.
- Strength (both eyes together): full up to 6° of filtered horizontal offset, fading to 0 by 10°; head pose fading from 10° to 15° from the calibration pose; blinks dilated by ±2 frames; low confidence (iris radius more than 15 % off the take's median, or the iris centre outside the opening; today's `FaceMesh` only gives presence at 0.5, which is almost always met); eyes disagreeing by more than about 4° for 3 frames or more. The analysis smooths the clip-independent part (blink, confidence, disagreement) with a minimum over ±2 frames and a 3-5 frame ramp, so no gate switches the correction in one frame.
- Measurement: the face crop follows the previous frame's landmarks, is downscaled to 256 px with an area filter (point sampling aliases a 4K face), and a centred step-preserving filter (5-frame median or bilateral over about ±150 ms) runs on the iris offsets. A limbus fit only if gate 1 fails.
- Warp: cubic resampling where the whole 4×4 footprint lies inside the eye opening, a clamped bilinear tap near the lids, an anti-ringing clamp to the nearest 2×2 pixels, and the original pixels exactly wherever the strength is 0.
- Calibration: the median over valid open-eye frames of a window of source time; by default 0.3-1.8 s of the take, overridable per clip, valid after the lead-in is trimmed away.

### Phases and gates

1. **Phase 0, no code.** Three 60 s takes with the usual glasses, each starting with 2 s at the lens: A memorised text at the lens, C reading from the line below the lens, D the original setup (laptop text above the phone) as a diagnostic only. 5-6 viewers on a phone, single stimulus, about 12 shuffled 10 s clips from different takes, asked separately "is he looking at me?" and "is anything odd about the eyes?". A must be credible as eye contact. If raw C reaches 75 % of A's "looking at me" rate, stop: the shooting setup is enough.
2. **Phase 1, an offline script outside the repository (1-2 days).** Nuzky's own ONNX Face Mesh with the tracked crop, the v1 warp above, run on A and C. Gate 1: filtered iris jitter at most 0.8° at lens fixation; blink recall at least 95 % against hand marks on 60 s; detection failures under 1 % of frames; on take A the p95 of the applied correction at most 1°. Gate 2: corrected C beats raw C and reaches 75 % of A's rate; "odd" at most max(originals, 10 %); no jump at any fade in a 0.25× scrub; eye-region frame-to-frame change corrected/original at most 1.2 on an eye-aligned crop; the sampler runs once on a rotated, variable-frame-rate iPhone HLG clip. If gate 2 fails, stop.
3. **Phase 2, the product, only after gate 2 (likely two pull requests).**
   - Data: `eye_contact: Option<EyeContact { reference }>` on media clip content next to `background`, set by an undoable `EditCmd` with validation in `crates/session/src/validate.rs`, handled in `src/lib/api.ts` and `src/lib/store.ts`, explained in `skills/nuzky-edit/SKILL.md`, under the AI lock and the project epoch. Relinking a clip to different footage clears the calibration (`crates/engine/src/edit.rs`).
   - Analysis: like person mattes (`crates/engine/src/matte.rs`), per file in 2 s chunks of source time keyed by the decoder's frame time, each chunk decoded with a fixed context on both sides and fresh tracker and filter state, so a chunk never depends on which other chunks ran with it. It stores only what does not depend on a clip, in normalized coordinates of the upright picture: filtered iris centres and radii, lid curves, eye corners, head pose, the smoothed blink/confidence weight. HLG is tone mapped explicitly for analysis. The eye chunks fold into `matte::needed`, `missing` and `check` and `nuzky_vision::matte::prepare`, so every caller that prepares mattes (export, CLI, MCP, covers, tiles, recap, mobile) prepares eyes too; `needed` also covers the calibration window. The job only writes the cache, like mattes.
   - Render: in `layer_for` (`crates/engine/src/render.rs`), before the frame becomes the layer's `Image` and so before plugin effects, which replace the source texture and draw SDR (`crates/engine/src/gpu.rs`). The renderer computes the delta and strength from the clip's reference and the cached measurements and warps two small eye patches of the decoded frame, 8-bit or `Rgba16Float`, keeping the transfer tag, cached per frame and reference like the blurred background behind a person. Preview, export, CLI `frame`, MCP frames, timeline tiles and covers then draw the same pixels and HLG survives. Lookup uses the time and size of the frame the decoder actually returned. An entry that exists but has no usable eyes renders as recorded; a missing entry shows as pending in the preview and fails an export, like `MATTE_MISSING`. Tile and cover caches include eye readiness, and a paused preview redraws when it arrives. Measure the full-frame copy at 4K (about 32 MiB 8-bit, 64 MiB half-float); if it costs playback time, upload only the two patches.
   - Asset thumbnails and source filmstrips (`src-tauri/src/thumbs.rs`) stay as recorded.
   - UI: an "Eye contact" toggle and a "Look at the lens here" override in the inspector, with a keyboard path and a lock reason. No strength slider.

## As built (experimental)

The first version follows the plan with three changes, each from a run on the test take:

- **No calibration window.** **Run:** the take's first two seconds show no face (the phone is being set down), so a reference from 0.3-1.8 s found nothing and the correction never ran. The reference is the median gaze and head turn over the frames of the take that the project's clips with eye contact show, so clips cut from one take turn the eyes the same way: for a column centred under the lens that is the lens, and natural glances away do not move a median. There is no "look at the lens here" control.
- **No head-pose compensation term, a fade instead.** **Run:** on 120 s of the take, looking at the lens with ordinary head movement, the eye-in-head angle measured against the eye corners moved 0.15-0.31° per degree of head yaw and the fit explained almost none of its spread (residual 3.9-4.5° against 4.1-4.9°). The correction fades out between 8° and 15° of yaw away from the clip's median instead.
- **Measurement without a tracked crop.** Each frame is measured on its own (YuNet on a 640 px copy, Face Mesh on a crop averaged 2-4 points a side), so a chunk measures the same whichever chunks ran with it; a 5-frame median follows. **Run** through `nuzky frame` and `nuzky render` on 8 s of the take: frames corrected with no lashes pulled in at 6× zoom; on the export the iris jitter frame to frame stayed at 0.27-0.36 px against 0.30-0.35 px uncorrected, and the eye region's frame-to-frame change was 0.999× the uncorrected one. Measuring took about 2 s per second of video on an Apple M4 Pro.

## Not verified

Real reading footage; the 0.25 compression and the 6-10° fade on reading; head-pose compensation; Nuzky's ONNX path with a tracked crop; any viewer test; rotated, variable-frame-rate and HDR handling in the product pipeline; framings other than waist-up; footage without glasses; the 4K cost of the copy.

## Second version (30 Dec 2026)

The first version failed on the first real reading take: a script on a laptop beside the phone (1080×1920 HLG, 30 fps, waist-up, 2:25). Everything here was **run**, on that take and on clips of an earlier take of the same speaker looking into the lens.

- **Why it failed.** The reference was where the eyes look most of the take, and in a read take that is the script. The eyes were held to the laptop: half the frames moved by under 0.3 px, none on purpose towards the lens, and looks into the lens were pulled away from it or left by the 6-10° fade.
- **The lens follows from the face.** Both eyes' iris offsets, averaged, are 0 for eyes on the lens, whatever the eyes' own asymmetry, plus a part of the head's turn. On four clips looking into the lens the average was -0.0° to 3.7°; on the read take 11°. The turn's part is 0.2° per degree from anatomy, 0.4° within the read take and 0.6° on the lens clips; 0.3° is used.
- **Face Mesh sees less than the eyes turn.** Irises slid by known distances and measured again came out at 0.4-0.7 of the distance on five clips of two speakers, so an exported take measures further from the lens than its irises are drawn. On real eyes its circles sat within about 1.5 px of the iris. The look aside is divided by 0.8, chosen by eye: 3° more than measured looked the most direct on six frames, 6° too far on some.
- **Result.** On the first 29 s of the take as cut, exported through `nuzky render` with and without the correction, Face Mesh reads the eyes 11.7° from the lens before and 3.0° after (median), within 4° of it in 5 % of frames before and 71 % after, and the frame-to-frame change of the gaze did not grow (median 0.74° before, 0.58° after).
- **Blinks keep the correction.** Fading it out around a blink, harmless at 1 px, would swing the eyes to the script and back at 3 px. The gaze is bridged over frames that do not show it, for up to 0.3 s.
- **Vertical correction rejected again.** Moving the iris up under a fixed lid looks sleepy; moving the lid along with it opens the eye only partly and still does not look into the lens. Tried on a downward glance of about 8° in another speaker's footage.
- **No model fits.** LivePortrait is about 280 MB and redraws the face; the small gaze warps (under 0.1 MB to 3 MB) are trained on data whose licence does not allow shipping them ([jadamsowers/eye-contact](https://github.com/jadamsowers/eye-contact), [Toasty360/Gaze-Detection](https://github.com/Toasty360/Gaze-Detection)); NVIDIA Maxine needs an NVIDIA card. The second repository's own comparison also finds a geometric eyeball places the iris better than its learned warp.

Still not verified: other speakers beyond a few seconds, a script above 20° to a side, glasses with a script beside the lens, and any viewer test.

## Third version (30 Dec 2026)

GPT 6.3 Astra and Claude Opus 5.6 each built a prototype from the same brief, on the same take, the lens clips and two clips of a second speaker. The app has the second one, ported to Rust, with a narrower fade; both beat the second version on the take. Numbers are **run** unless marked.

- **The iris is found in the picture.** The circle whose open sides part dark from bright best, searched around Face Mesh's iris. Irises moved by known distances came back at 0.98-1.00 of the distance. Face Mesh "sees less" because its eye *corners* follow a moved iris by 0.16-0.42 of the way; 0.22 is taken out of them, in place of the 0.8 above.
- **The aim.** An iris on the lens lies 7.0 mm times the sine of the head's turn from the middle of its corners, 0.58° per degree instead of 0.3°, fitted on the lens clips. A real look into the lens in the take's raw file (138.3-139.7 s) agrees within 0.15 mm once a personal offset of 0.4 mm is counted, which is left out, so this speaker's eyes land about 2° past the lens.
- **What stays of a look aside** is 2.5° times tanh(look / 2.5°): looks into the lens are hardly touched.
- **The head is followed by the skin** between the brows and on the nose (Lucas-Kanade). Face Mesh's head jumps 0.25 px a frame, which the second version passed on to the iris.
- **New white.** The second version stretched the dark corner of the eye into a smudge that still read as a look aside. Now the iris moves whole and the white it uncovers is painted from the white on its other side with the light of the side it leaves.
- **Up and down works after all**, when the upper lid moves all the way with the iris; 0.35 of it was tried before. Looks 3-17° below the lens are lifted by up to 10°. On a look at the ground this only halves it.
- **Limits.** Past about 20° aside the painted corner showed a pale line, so the correction fades out from 18° to 24°.

| the take, 29 s | input | second | third |
|---|---|---|---|
| gaze network's angle from the real look into the lens, median | 11.4° | 3.7° | 1.9° |
| frames within 4° of it | 7 % | 56 % | 80 % |
| spread of the eye's dark area (sd) | 2.4° | 2.0° | 1.0° |
| its change from frame to frame, median | 0.40° | 0.60° | 0.35° |

These are of the app's own export. The gaze network is Intel's gaze-estimation-adas-0002, used for measuring only; two settings were picked with it, so it is not fully independent. The Rust port moves the irises as the prototype does: correlation 0.94-1.00 on the four clips, median difference at most 0.03 mm. They part where the prototype took quick looks aside for bad measurements, held the gaze from before them and moved the eyes the wrong way; the port allows Face Mesh and the picture to differ more the further the eyes look aside. By Face Mesh alone, which underestimates, the third version is no better than the second (66 % of frames within 4° against 71 %).

Not verified: a third speaker, dark skin or strong make-up, 4K, high and variable frame rates, glasses with a script beside the lens, a script below the lens, and any viewer test.
