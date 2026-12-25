//! The steady camera of a stretch of a video: where its frames would lie had the camera moved smoothly, or not at all,
//! and how far they are enlarged so no edge of a moved frame shows. The turn and zoom are smoothed first, then the
//! shift left once they are steady, so a tripod's picture stays exactly where it is. The zoom is one for the whole
//! stretch, the least that covers its frames; where some moved too far for the largest one allowed, the steady camera
//! follows those just enough.

use super::motion::{Moved, Similar, over, times};
use crate::model::Stabilize;

/// The largest zoom at strength 0 and at 1, and to stand still.
const ZOOM: [f64; 2] = [1.05, 1.25];
const TRIPOD_ZOOM: f64 = 1.35;
/// The speed of a sway, in Hz, half of which stays at strength 0; at strength 1 it is `SLOWEST` times that.
const SWAY_HZ: f64 = 1.0;
const SLOWEST: f64 = 0.06;
/// The shares of the zoom's room that turning and zooming the frames may take, so shifting them keeps the rest.
const TURN_SHARE: f64 = 0.4;
const ZOOM_SHARE: f64 = 0.15;
/// The share of the frames that decide the zoom when some moved too far for it, so one quick swing of the camera does
/// not enlarge a whole clip.
const MOST_FRAMES: f64 = 0.9;
const ROUNDS: usize = 30;

/// The steady camera of a stretch.
#[derive(Clone, Debug)]
pub(super) struct Steady {
    /// From the steady picture to each frame, about the middle with the longer side as 1.
    pub(super) warps: Vec<Similar>,
    pub(super) zoom: f64,
    /// Whether it stands still, as a tripod was asked for and the frames allow.
    pub(super) still: bool,
    /// How much the picture shakes as recorded and steady: the root mean square of `jerk`.
    pub(super) shake: [f64; 2],
}

/// The steady camera of `frames`, each with its time in seconds and how it moved since the one before, of a picture
/// whose half width and height are `half` with the longer side as 1.
pub(super) fn steady(frames: &[(f64, Moved)], half: [f64; 2], how: Stabilize) -> Steady {
    let recorded = Steady { warps: vec![Similar::STILL; frames.len()], zoom: 1.0, still: false, shake: [0.0; 2] };
    let strength = match how {
        Stabilize::None => return recorded,
        Stabilize::Smooth { strength } => strength.clamp(0.0, 1.0) as f64,
        Stabilize::Tripod => 1.0,
    };
    let shots = shots(frames);
    if how == Stabilize::Tripod {
        let moves: Vec<Move> = shots.iter().flat_map(|shot| standing(&frames[shot.clone()])).collect();
        let zoom = zoom_for(&moves, half, 1.0);
        if zoom <= TRIPOD_ZOOM {
            return finished(frames, &moves, half, zoom, true);
        }
    }
    let largest = ZOOM[0] + (ZOOM[1] - ZOOM[0]) * strength;
    let sway = SWAY_HZ * SLOWEST.powf(strength);
    let moves = |limit: Option<f64>| -> Vec<Move> {
        shots.iter().flat_map(|shot| smooth(&frames[shot.clone()], half, sway, limit)).collect()
    };
    let free = moves(None);
    let zoom = zoom_for(&free, half, 1.0);
    if zoom <= largest {
        return finished(frames, &free, half, zoom, false);
    }
    let zoom = zoom_for(&free, half, MOST_FRAMES).clamp(ZOOM[0], largest);
    finished(frames, &moves(Some(zoom)), half, zoom, false)
}

/// The stretches of frames between cuts of the recording itself.
fn shots(frames: &[(f64, Moved)]) -> Vec<std::ops::Range<usize>> {
    let mut starts: Vec<usize> = (0..frames.len()).filter(|&i| i == 0 || frames[i].1.cut).collect();
    starts.push(frames.len());
    starts.windows(2).map(|pair| pair[0]..pair[1]).collect()
}

/// What makes one frame steady: turned and zoomed by `turn`, a complex number, and moved by `shift` before that.
#[derive(Clone, Copy)]
struct Move {
    turn: [f64; 2],
    shift: [f64; 2],
}

/// How far the middle of a frame turned by `turn` reaches to each side, and up and down.
fn extent(turn: [f64; 2], half: [f64; 2]) -> [f64; 2] {
    let (c, s) = (turn[0].abs(), turn[1].abs());
    [c * half[0] + s * half[1], s * half[0] + c * half[1]]
}

/// The least zoom at which `share` of the frames cover the picture.
fn zoom_for(moves: &[Move], half: [f64; 2], share: f64) -> f64 {
    let mut needed: Vec<f64> = moves
        .iter()
        .map(|m| {
            let (reach, off) = (extent(m.turn, half), times(m.turn, m.shift));
            let side = |i: usize| {
                let room = half[i] - off[i].abs();
                if room > 0.0 { reach[i] / room } else { f64::INFINITY }
            };
            side(0).max(side(1)).max(1.0)
        })
        .collect();
    needed.sort_by(f64::total_cmp);
    let at = (needed.len() as f64 * share).ceil() as usize;
    needed.get(at.saturating_sub(1)).copied().unwrap_or(1.0)
}

/// The moves at one zoom, each held inside its frame.
fn finished(frames: &[(f64, Moved)], moves: &[Move], half: [f64; 2], zoom: f64, still: bool) -> Steady {
    let warps: Vec<Similar> = moves
        .iter()
        .map(|m| {
            let (reach, off) = (extent(m.turn, half), times(m.turn, m.shift));
            let b = [0, 1].map(|i| {
                let room = (half[i] - reach[i] / zoom).max(0.0);
                off[i].clamp(-room, room)
            });
            Similar { a: m.turn.map(|v| v / zoom), b }
        })
        .collect();
    let steady: Vec<Moved> = (0..frames.len())
        .map(|i| match frames[i].1 {
            Moved { cut: true, .. } => frames[i].1,
            _ if i == 0 => Moved { by: Similar::STILL, cut: true },
            Moved { by, .. } => Moved { by: warps[i].inverse().after(&by).after(&warps[i - 1]), cut: false },
        })
        .collect();
    let recorded: Vec<Moved> = frames.iter().map(|f| f.1).collect();
    Steady { zoom, still, shake: [jerk(frames, &recorded), jerk(frames, &steady)], warps }
}

/// How far the picture's speed changes from frame to frame, over the time of one frame.
fn jerk(frames: &[(f64, Moved)], moves: &[Moved]) -> f64 {
    let gap = |i: usize| (frames[i].0 - frames[i - 1].0).max(1e-4);
    let usual = (1..frames.len()).map(gap).sum::<f64>() / frames.len().saturating_sub(1).max(1) as f64;
    let apart: Vec<f64> = (2..moves.len())
        .filter(|&i| !moves[i].cut && !moves[i - 1].cut)
        .map(|i| {
            let speed = |i: usize| moves[i].by.b.map(|v| v / gap(i) * usual);
            let (now, before) = (speed(i), speed(i - 1));
            (now[0] - before[0]).powi(2) + (now[1] - before[1]).powi(2)
        })
        .collect();
    (apart.iter().sum::<f64>() / apart.len().max(1) as f64).sqrt()
}

/// The camera's own turn, in radians, and zoom, as a logarithm, in each frame of a shot.
fn turns(frames: &[(f64, Moved)]) -> [Vec<f64>; 2] {
    let (mut turn, mut zoom) = (0.0, 0.0);
    let mut out = [Vec::with_capacity(frames.len()), Vec::with_capacity(frames.len())];
    for (i, (_, moved)) in frames.iter().enumerate() {
        if i > 0 {
            let [x, y] = moved.by.a;
            turn -= y.atan2(x);
            zoom -= x.hypot(y).ln();
        }
        out[0].push(turn);
        out[1].push(zoom);
    }
    out
}

/// How the frames move once each is turned by `turn`: where the camera is in each, sideways and up and down.
fn shifts(frames: &[(f64, Moved)], turn: &[[f64; 2]]) -> [Vec<f64>; 2] {
    let mut at = [0.0, 0.0];
    let mut out = [Vec::with_capacity(frames.len()), Vec::with_capacity(frames.len())];
    for (i, (_, moved)) in frames.iter().enumerate() {
        if i > 0 {
            let [x, y] = over(moved.by.inverse().b, turn[i - 1]);
            at = [at[0] + x, at[1] + y];
        }
        out[0].push(at[0]);
        out[1].push(at[1]);
    }
    out
}

fn turned(by: f64, zoomed: f64) -> [f64; 2] {
    let (sin, cos) = by.sin_cos();
    [zoomed.exp() * cos, zoomed.exp() * sin]
}

/// The moves that keep a shot where the middle of all it went through is.
fn standing(frames: &[(f64, Moved)]) -> Vec<Move> {
    let middle = |values: &[f64]| {
        let (low, high) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
        (low + high) / 2.0
    };
    let [turn, zoom] = turns(frames);
    let to = [middle(&turn), middle(&zoom)];
    let turn: Vec<[f64; 2]> = turn.iter().zip(&zoom).map(|(t, z)| turned(to[0] - t, to[1] - z)).collect();
    let [x, y] = shifts(frames, &turn);
    let to = [middle(&x), middle(&y)];
    turn.iter().zip(x.iter().zip(&y)).map(|(&turn, (x, y))| Move { turn, shift: [to[0] - x, to[1] - y] }).collect()
}

/// The moves that leave a shot only the camera's motion slower than `sway` Hz, within the room of the zoom `limit`.
fn smooth(frames: &[(f64, Moved)], half: [f64; 2], sway: f64, limit: Option<f64>) -> Vec<Move> {
    let at: Vec<f64> = frames.iter().map(|f| f.0).collect();
    let [turn, zoom] = turns(frames);
    let narrow = half[0].min(half[1]) / half[0].max(half[1]);
    let most = limit.map(|z| [TURN_SHARE * (z - 1.0) * narrow, ZOOM_SHARE * (z - 1.0)]);
    let bound = |i: usize| most.map(|m| vec![m[i]; frames.len()]);
    let (still_turn, still_zoom) = (eased(&at, &turn, sway, bound(0)), eased(&at, &zoom, sway, bound(1)));
    let turn: Vec<[f64; 2]> =
        (0..frames.len()).map(|i| turned(still_turn[i] - turn[i], still_zoom[i] - zoom[i])).collect();
    let camera = shifts(frames, &turn);
    // The shift is made before the turn, which brings some of it over to the other side.
    let rooms: Option<Vec<[f64; 2]>> = limit.map(|z| {
        turn.iter()
            .map(|&t| {
                let reach = extent(t, half);
                let room = [0, 1].map(|i| (half[i] - reach[i] / z).max(0.0));
                [0, 1].map(|i| ((room[i] - t[1].abs() * room[1 - i]) / t[0]).max(0.0))
            })
            .collect()
    });
    let eased = [0, 1].map(|axis| {
        eased(&at, &camera[axis], sway, rooms.as_ref().map(|rooms| rooms.iter().map(|room| room[axis]).collect()))
    });
    turn.iter()
        .enumerate()
        .map(|(i, &turn)| Move { turn, shift: [eased[0][i] - camera[0][i], eased[1][i] - camera[1][i]] })
        .collect()
}

/// `values` at the times `at` without what sways faster than `sway` Hz, within `room` of each: the curve that bends
/// least and is near them.
fn eased(at: &[f64], values: &[f64], sway: f64, room: Option<Vec<f64>>) -> Vec<f64> {
    let n = values.len();
    if n < 3 {
        return values.to_vec();
    }
    let stiff = (std::f64::consts::TAU * sway).powi(-4);
    let step = |i: usize| (at[i + 1] - at[i]).max(1e-4);
    // Bands of the matrix: the diagonal and the two beside it.
    let mut bend = vec![[0.0; 3]; n];
    for i in 1..n - 1 {
        let (before, after) = (step(i - 1), step(i));
        let span = (before + after) / 2.0;
        let row = [1.0 / before / span, -(1.0 / before + 1.0 / after) / span, 1.0 / after / span];
        for (a, x) in row.iter().enumerate() {
            for (b, y) in row.iter().enumerate().skip(a) {
                bend[i - 1 + a][b - a] += stiff * span * x * y;
            }
        }
    }
    let near: Vec<f64> =
        (0..n).map(|i| (if i > 0 { step(i - 1) } else { 0.0 } + if i + 1 < n { step(i) } else { 0.0 }) / 2.0).collect();
    match room {
        None => solved(&bend, &near, &values.iter().zip(&near).map(|(v, w)| v * w).collect::<Vec<_>>()),
        Some(room) => within(&bend, &near, values, &room),
    }
}

/// The curve that bends least while it stays within `room` of each value: a quadratic programme solved by a primal-dual
/// interior point method, each round of which solves one matrix of five bands.
fn within(bend: &[[f64; 3]], near: &[f64], values: &[f64], room: &[f64]) -> Vec<f64> {
    let n = values.len();
    let room: Vec<f64> = room.iter().map(|r| r.max(1e-7)).collect();
    let pull = product(bend, values);
    // From the free curve, brought into the room, with each value held as hard as it pulls there.
    let free = solved(bend, near, &pull.iter().map(|p| -p).collect::<Vec<_>>());
    let mut off: Vec<f64> = free.iter().zip(&room).map(|(f, r)| f.clamp(-0.9 * r, 0.9 * r)).collect();
    let bent = product(bend, &off);
    let slope: Vec<f64> = (0..n).map(|i| bent[i] + near[i] * off[i] + pull[i]).collect();
    let least = slope.iter().map(|s| s.abs()).sum::<f64>() / n as f64 + 1e-12;
    // How hard each value holds the curve from above and from below.
    let mut hold = [1.0, -1.0].map(|sign| slope.iter().map(|s| (-sign * s).max(0.0) + least).collect::<Vec<f64>>());
    for _ in 0..ROUNDS {
        let gap = |i: usize| [room[i] - off[i], room[i] + off[i]];
        let slack: f64 = (0..n).map(|i| gap(i)[0] * hold[0][i] + gap(i)[1] * hold[1][i]).sum::<f64>() / (2 * n) as f64;
        let aim = 0.15 * slack;
        let weights: Vec<f64> = (0..n).map(|i| near[i] + hold[0][i] / gap(i)[0] + hold[1][i] / gap(i)[1]).collect();
        let bent = product(bend, &off);
        let down: Vec<f64> =
            (0..n).map(|i| -(bent[i] + near[i] * off[i] + pull[i] + aim / gap(i)[0] - aim / gap(i)[1])).collect();
        let step = solved(bend, &weights, &down);
        let change: [Vec<f64>; 2] = [0, 1].map(|side| {
            let sign = if side == 0 { 1.0 } else { -1.0 };
            (0..n).map(|i| (aim + sign * hold[side][i] * step[i]) / gap(i)[side] - hold[side][i]).collect()
        });
        let (mut far, mut firm) = (1.0f64, 1.0f64);
        for i in 0..n {
            let to_edge = gap(i)[if step[i] > 0.0 { 0 } else { 1 }];
            if step[i].abs() * far > 0.99 * to_edge {
                far = 0.99 * to_edge / step[i].abs();
            }
            for side in 0..2 {
                if -change[side][i] * firm > 0.99 * hold[side][i] {
                    firm = 0.99 * hold[side][i] / -change[side][i];
                }
            }
        }
        for i in 0..n {
            off[i] += far * step[i];
            hold[0][i] += firm * change[0][i];
            hold[1][i] += firm * change[1][i];
        }
        if far > 0.9 && step.iter().zip(&room).all(|(s, r)| s.abs() < 1e-3 * r) {
            break;
        }
    }
    off.iter().zip(values).map(|(o, v)| o + v).collect()
}

fn product(bend: &[[f64; 3]], x: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = bend.iter().zip(x).map(|(b, v)| b[0] * v).collect();
    for i in 0..x.len() {
        for k in 1..3 {
            if i + k < x.len() {
                out[i] += bend[i][k] * x[i + k];
                out[i + k] += bend[i][k] * x[i];
            }
        }
    }
    out
}

/// Solves `(bend + weights) x = right` for a matrix of five bands, by its Cholesky factors.
fn solved(bend: &[[f64; 3]], weights: &[f64], right: &[f64]) -> Vec<f64> {
    let n = right.len();
    // `low[i]` are the unit lower factor's entries one and two rows below the diagonal in column `i`.
    let (mut low, mut diagonal) = (vec![[0.0; 2]; n], vec![0.0; n]);
    let mut x = vec![0.0; n];
    for i in 0..n {
        let mut d = bend[i][0] + weights[i];
        let mut below = [bend[i][1], bend[i][2]];
        let mut v = right[i];
        if i >= 1 {
            d -= low[i - 1][0] * low[i - 1][0] * diagonal[i - 1];
            below[0] -= low[i - 1][0] * low[i - 1][1] * diagonal[i - 1];
            v -= low[i - 1][0] * x[i - 1];
        }
        if i >= 2 {
            d -= low[i - 2][1] * low[i - 2][1] * diagonal[i - 2];
            v -= low[i - 2][1] * x[i - 2];
        }
        (diagonal[i], low[i], x[i]) = (d, below.map(|b| b / d), v);
    }
    for i in (0..n).rev() {
        let mut v = x[i] / diagonal[i];
        if i + 1 < n {
            v -= low[i][0] * x[i + 1];
        }
        if i + 2 < n {
            v -= low[i][1] * x[i + 2];
        }
        x[i] = v;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: [f64; 2] = [0.28125, 0.5];

    /// Ten seconds at 30 fps of a hand that shakes and, for four seconds, turns a whole picture's width to the side,
    /// with a knock in the middle.
    fn shaky() -> Vec<(f64, Moved)> {
        let at = |i: usize| {
            let t = i as f64 / 30.0;
            let turn = 0.6 * ((t - 3.0) / 4.0).clamp(0.0, 1.0);
            let knock = if (150..153).contains(&i) { 0.2 } else { 0.0 };
            let (x, y) = (turn + 0.01 * (9.0 * t).sin() + knock, 0.012 * (7.0 * t).sin() + 0.004 * (31.0 * t).cos());
            let a = turned(0.02 * (6.0 * t).sin(), 0.01 * (5.0 * t).cos());
            Similar { a, b: [-x, -y] }
        };
        (0..300)
            .map(|i| {
                let by = if i == 0 { Similar::STILL } else { at(i).after(&at(i - 1).inverse()) };
                (i as f64 / 30.0, Moved { by, cut: i == 0 })
            })
            .collect()
    }

    #[test]
    fn no_frame_shows_past_its_edge_and_the_zoom_stays_within_its_limit() {
        let frames = shaky();
        for (how, most) in [
            (Stabilize::Smooth { strength: 0.0 }, ZOOM[0]),
            (Stabilize::Smooth { strength: 0.5 }, 1.15),
            (Stabilize::Smooth { strength: 1.0 }, ZOOM[1]),
            (Stabilize::Tripod, ZOOM[1]),
        ] {
            let steady = steady(&frames, HALF, how);
            assert!(steady.zoom <= most + 1e-9, "{how:?}: {}", steady.zoom);
            assert!(!steady.still, "the camera turned away");
            for warp in &steady.warps {
                for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
                    let at = warp.apply([corner[0] * HALF[0], corner[1] * HALF[1]]);
                    assert!(at[0].abs() <= HALF[0] + 1e-9 && at[1].abs() <= HALF[1] + 1e-9, "{how:?}: {at:?}");
                }
            }
        }
        let calm: Vec<(f64, Moved)> = frames[..80].to_vec();
        assert!(steady(&calm, HALF, Stabilize::Tripod).still);
    }

    #[test]
    fn few_frames_and_none_are_shown_as_they_are() {
        let frames = shaky();
        for n in 0..3 {
            let steady = steady(&frames[..n], HALF, Stabilize::Smooth { strength: 1.0 });
            assert_eq!((steady.warps.len(), steady.zoom), (n, 1.0));
        }
    }
}
