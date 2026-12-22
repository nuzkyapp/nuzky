# Stabilization of handheld video (22 Dec 2026)

Research by Claude Opus 5.6 for `crates/engine/src/stabilize.rs`. **Run** marks what was measured here, **Read** what comes from elsewhere.

## Decision

- **No library and no model.** The usual choices are vid.stab (GPL-2.0-or-later), OpenCV (Apache-2.0) and FFmpeg's `deshake`. All would do under GPL-3.0, but Nuzky needs only corners, optical flow and a robust fit, about 400 lines, and a library would have to be built for macOS, Windows, Linux, iOS and Android. The idea of a strength, a zoom limit and a tripod mode is common to editors; no code was taken from any of them.
- **Not Follow's tracker.** It finds one boxed patch to a pixel or so, ten times a second. A steady picture needs the motion of the whole picture between every two frames to a few hundredths of a pixel.
- **The picture moves inside the clip.** The renderer changes only where the clip's texture is read, in the draw that samples it anyway, so nothing is resampled twice and the person's matte, the blurred footage behind them, effects and HDR go with it. The clip's own frame stays, so its transform, keyframes and Follow need to know nothing.

## How it works

1. **Motion** (`motion.rs`): corners over the whole picture, 640 px on its longer side, followed by pyramidal Lucas-Kanade; the turn, zoom and shift most agree on, by RANSAC and a weighted fit. Corners are followed from a key frame while 90 % of them agree, so a still shot does not drift, and from frame to frame when things near and far move apart.
2. **Steady camera** (`path.rs`): the turn and zoom, then the shift, each become the curve that bends least near the recorded one. When that needs more zoom than allowed, the same problem is solved with the room of each frame as a bound (a quadratic programme with five bands, by an interior point method, a few milliseconds for a minute of video). Constant speed bends nothing, so a pan has no lag.
3. **Zoom**: one for the clip, the least that covers every frame.

## Measured

**Run**, on exports of 1080p clips from Wikimedia Commons, with OpenCV's own corners, optical flow and RANSAC, none of Nuzky's code. Sway is the picture's path between 0.7 and 6 Hz, where steps and the hand's tremor are, root mean square in pixels of a 1920 px long side.

| Clip | Recorded | Smooth 50 % | Zoom | Tripod | Zoom |
|---|---|---|---|---|---|
| Walking uphill, turning to the side on the way | 12.1 px | 1.3 px | 1.07 | moves too far, 1.0 px | 1.25 |
| Handheld, standing | 1.57 px | 0.13 px | 1.01 | 0.15 px, and the picture ends 2.7 px from where it began instead of 98 px | 1.07 |

No frame of any export had an empty edge. A pan along a street with a quick swing back keeps its speed curve, without overshooting or stopping, at a zoom of 1.15.

- **Run**: against a synthetic shake with known motion, the error per frame was 0.014 px of 640 (root mean square) and the drift after 240 frames under 0.5 px.
- **Run**: measuring takes about 10 s for a minute of 1080p30 on an M4 Pro.
- **Run**: following a key frame until 45 % of its corners were lost made walking footage worse than recorded in OpenCV's measure (0.9 to 1.5 px from frame to frame): the fit jumped between near and far things. Renewing it at 90 % fixed that.

## Limits

- One turn, zoom and shift per frame: the wobble of a rolling shutter and the parallax of near things stay.
- Where a person fills most of the picture, as in a selfie video, the picture steadies on them rather than on the room.

Clips: "Praha Nove Mesto Narodni 26 plastika a" (JiriMatejicek, CC BY-SA 4.0), "Hiking up the East Bluff at Devil's Lake State Park" (Bigmacthealmanac, CC BY-SA 4.0), "Walking through Jilská - BugWarp 01" (BugWarp, CC BY 4.0).
