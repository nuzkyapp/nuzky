//! From the measured frames of a chunk and the ones around it to how each of its frames is drawn.
use super::head::{Cx, Move, Seen, middle, point, similarity, width};
use super::iris::{Crop, EYE_LANDMARKS, LUMA, Picture, Shape, White, dot, fit, own_white, whites};
use super::{BALL_MM, Eye, EyeFrame, IRIS_MM, smooth};

/// Radii of the iris against Face Mesh's, tried on a few frames of a chunk.
const FACTORS: [f64; 6] = [0.8, 0.87, 0.94, 1.01, 1.08, 1.15];
/// Face Mesh's eye corners follow the iris by this share of its way, measured by moving irises by known distances.
const CORNERS_FOLLOW: f64 = 0.22;
/// Face Mesh's iris and the one in the picture may differ by this much more for each mm the eyes look aside of where
/// they mostly do.
const MESH_DIFFERS: f64 = 0.3;
/// How far an iris that looks into the lens lies from the middle of its corners, in mm per sine of the head's turn.
const LENS_MM: f64 = 7.0;
/// What stays of a look aside: small ones are left alone, large ones end this many degrees from the lens.
const LEFT_DEG: f64 = 2.5;
/// The share of quick changes that is taken out: about a fifth of them is noise of the measuring.
const MOVES: f64 = 0.8;
/// How much of the slow part of the iris's place is Face Mesh's, which drifts less than the iris in the picture.
const MESH_SHARE: f64 = 0.4;
/// Degrees aside of the lens over which the correction fades out: further, too little of the eye's white is left to
/// paint from, and the speaker mostly means to look there.
const ASIDE_FADE: (f64, f64) = (18.0, 24.0);
/// Degrees the head turns away from the lens over which the correction fades out.
const TURN_FADE: (f64, f64) = (22.0, 32.0);
/// Looks lower than this many degrees are lifted, by `LIFT_MAX` at most; ones further down than `DOWN_FADE` are meant.
const LENS_DOWN: f64 = 3.0;
const LIFT_MAX: f64 = 10.0;
const DOWN_FADE: (f64, f64) = (17.0, 24.0);
/// Seconds from the nearest frame that shows where the eyes look over which the correction fades out.
const HOLD_S: (f64, f64) = (0.25, 0.5);

/// What one frame gives by itself.
pub(super) struct Raw {
    points: Vec<[f32; 3]>,
    eyes: [Shape; 2],
    crops: [Crop; 2],
    whites: [[White; 2]; 2],
    /// How well each of `FACTORS` fits each iris, on the frames that try them.
    fits: Option<[[f64; 6]; 2]>,
}

impl Raw {
    pub fn of(picture: Picture, points: Vec<[f32; 3]>, scan: bool) -> Option<Raw> {
        if points.len() < 478 || points.iter().flatten().any(|v| !v.is_finite()) || width(&points) < 8.0 {
            return None;
        }
        let [a, b] = &EYE_LANDMARKS;
        let eyes = [Shape::of(&points, a)?, Shape::of(&points, b)?];
        let crops = [0, 1].map(|e| Crop::of(picture, &eyes[e]));
        let whites = [0, 1].map(|e| whites(picture, &eyes[e], crops[e].locate(0.95).0));
        let fits = scan.then(|| [0, 1].map(|e| FACTORS.map(|f| crops[e].locate(f).1)));
        Some(Raw { points, eyes, crops, whites, fits })
    }
}

/// A frame as measured, with the head's move from the frame before it; `None` for a frame without a face, after one
/// or after a cut.
pub(super) struct Measured {
    pub t_us: i64,
    pub raw: Option<Raw>,
    pub step: Option<Move>,
    pub cut: bool,
}

impl Measured {
    /// The next frame and what the one after it needs of it.
    pub fn next(t_us: i64, picture: Picture, raw: Option<Raw>, before: Option<&Seen>) -> (Measured, Option<Seen>) {
        let seen = raw.as_ref().map(|raw| Seen::of(picture, &raw.points));
        let (cut, step) = match (before, &seen) {
            (Some(before), Some(seen)) if before.cut_to(seen) => (true, None),
            (Some(before), Some(seen)) => (false, Some(before.moved_to(seen))),
            _ => (false, None),
        };
        (Measured { t_us, raw, step, cut }, seen)
    }
}

pub(super) fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.filter(|v| !v.is_nan()).collect();
    super::iris::quantile(&mut values, 0.5)
}

/// The mean of values with their weights, 0 without any.
fn mean(values: impl Iterator<Item = (f64, f64)>) -> f64 {
    let (sum, total) = values.fold((0.0, 0.0), |(s, t), (v, w)| (s + v * w, t + w));
    if total > 0.0 { sum / total } else { 0.0 }
}

/// The head's turn sideways and up or down, in radians.
fn yaw(points: &[[f32; 3]]) -> f64 {
    let sub = |a: usize, b: usize| [0, 1, 2].map(|k| points[a][k] as f64 - points[b][k] as f64);
    // The cheeks, the chin and the forehead.
    let (x, y) = (sub(454, 234), sub(152, 10));
    let n = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    (n[0] / dot(n, n).sqrt().max(1e-9)).clamp(-1.0, 1.0).asin()
}

/// The radius of an eye's iris against Face Mesh's that fits the frames of a chunk best.
fn radius_factor(raws: &[&Raw], e: usize) -> f64 {
    let fits: Vec<&[f64; 6]> = raws.iter().filter_map(|r| r.fits.as_ref().map(|f| &f[e])).collect();
    if fits.is_empty() {
        return 0.93;
    }
    // An iris is about 0.41 of half its eye's width across people; a dark surrounding would draw the circle larger.
    let wide = median(raws.iter().filter(|r| r.fits.is_some()).map(|r| r.eyes[e].radius / r.eyes[e].half));
    let score: [f64; 6] =
        std::array::from_fn(|k| median(fits.iter().map(|f| f[k])) - 3.0 * (FACTORS[k] * wide / 0.41 - 1.0).powi(2));
    let best = (0..6).max_by(|&a, &b| score[a].total_cmp(&score[b]).then(b.cmp(&a))).unwrap_or(2).clamp(1, 4);
    let (a, b, c) = (score[best - 1], score[best], score[best + 1]);
    let bend = a - 2.0 * b + c;
    let more = if bend < 0.0 { 0.07 * 0.5 * (a - c) / bend } else { 0.0 };
    (FACTORS[best] + more).clamp(0.82, 1.13)
}

/// Cuts within one scene: the face is elsewhere in one frame, and holds still or moves otherwise around it.
fn jumps(frames: &[Measured]) -> Vec<bool> {
    let at: Vec<Option<Cx>> = frames.iter().map(|f| f.raw.as_ref().map(|r| middle(&r.points))).collect();
    let wide = median(frames.iter().filter_map(|f| f.raw.as_ref().map(|r| width(&r.points))));
    let went = |i: usize| Some((at.get(i).copied()?? - at[i.checked_sub(1)?]?).abs() / wide);
    (0..frames.len())
        .map(|i| {
            let Some(d) = went(i).filter(|d| *d >= 0.05) else { return false };
            let around = [i.checked_sub(2), i.checked_sub(1), Some(i + 1), Some(i + 2)];
            let most = around
                .into_iter()
                .flatten()
                .filter_map(went)
                .fold(None, |m: Option<f64>, d| Some(m.map_or(d, |m| m.max(d))));
            most.is_some_and(|most| d > 2.2 * most)
        })
        .collect()
}

/// Everything known of one frame with a face.
struct Known<'a> {
    raw: &'a Raw,
    /// The eyes' corners, steadied over the frames around.
    corners: [[Cx; 2]; 2],
    /// Pixels from the middle of the corners to one of them.
    half: [f64; 2],
    radius: [f64; 2],
    /// The iris along and across its eye, from the middle of the corners, in mm, and how clearly it shows.
    iris: [[f64; 2]; 2],
    clear: [f64; 2],
    /// The iris along its eye by Face Mesh.
    mesh: [f64; 2],
    lids: [[[f64; 5]; 2]; 2],
    /// The gap between the lids in halves of the eye's width.
    open: [f64; 2],
    yaw: f64,
    /// Degrees the eyes look below the lens: the upper lid goes down with them. Up to 2.5 off for a single frame.
    down: f64,
}

impl Known<'_> {
    fn gaze(&self) -> f64 {
        (self.iris[0][0] + self.iris[1][0]) / 2.0
    }

    fn mean(&self, f: impl Fn(usize) -> f64) -> f64 {
        (f(0) + f(1)) / 2.0
    }

    /// The gap between the lids against the iris.
    fn gap(&self) -> f64 {
        self.mean(|e| self.open[e] * self.half[e] / self.radius[e])
    }
}

/// How the frames `own` of `frames` are drawn, in a picture `width` pixels wide.
pub(super) fn filtered(frames: &[Measured], own: std::ops::Range<usize>, picture_width: f64) -> Vec<(i64, EyeFrame)> {
    let n = frames.len();
    let nothing = |own: std::ops::Range<usize>| own.map(|i| (frames[i].t_us, EyeFrame::default())).collect();
    let present: Vec<&Raw> = frames.iter().filter_map(|f| f.raw.as_ref()).collect();
    if present.is_empty() {
        return nothing(own);
    }
    let time = |i: usize| frames[i].t_us as f64 / 1e6;
    // Windows are counted in frames at 30 fps, and hold more of them at higher rates.
    let apart = median((1..n).map(|i| time(i) - time(i - 1)));
    let rate = if apart > 0.0 { (1.0 / 30.0 / apart).clamp(1.0, 8.0) } else { 1.0 };
    let wide = |frames: usize| (frames as f64 * rate).round() as usize;
    let window = |i: usize, by: usize| i.saturating_sub(by)..(i + by + 1).min(n);
    let fade = |i: usize, j: usize, by: usize| 1.0 - i.abs_diff(j) as f64 / (by + 1) as f64;

    // Shots, and stretches of frames through which the head is followed, with its move from the start of each.
    let jumps = jumps(frames);
    let (mut shot, mut run, mut path) = (vec![0; n], vec![0; n], vec![Move::STILL; n]);
    for i in 1..n {
        let cut = frames[i].cut || jumps[i];
        shot[i] = shot[i - 1] + cut as usize;
        match frames[i].step.filter(|_| !cut) {
            Some(step) => (run[i], path[i]) = (run[i - 1], path[i - 1].then(step)),
            None => run[i] = run[i - 1] + 1,
        }
    }

    let factor = [0, 1].map(|e| radius_factor(&present, e));
    let ratio = [0, 1].map(|e| factor[e] * median(present.iter().map(|r| r.eyes[e].radius / r.eyes[e].half)));
    // The corners: Face Mesh's, averaged where the whole face puts them, then where the skin does.
    let average = |i: usize, by: usize, place: &dyn Fn(usize) -> Option<[[Cx; 2]; 2]>| {
        let (mut sum, mut total) = ([[Cx::default(); 2]; 2], 0.0);
        for j in window(i, by) {
            if let Some(corners) = place(j) {
                let w = fade(i, j, by);
                total += w;
                sum = [0, 1].map(|e| [0, 1].map(|c| sum[e][c] + corners[e][c].times(w)));
            }
        }
        sum.map(|eye| eye.map(|c| c.times(1.0 / total)))
    };
    let meshed: Vec<Option<[[Cx; 2]; 2]>> = (0..n)
        .map(|i| {
            let here = frames[i].raw.as_ref()?;
            Some(average(i, wide(7), &|j| {
                let there = frames[j].raw.as_ref().filter(|_| shot[j] == shot[i])?;
                let to = similarity(&there.points, &here.points);
                Some([0, 1].map(|e| EYE_LANDMARKS[e].corners.map(|c| to.of(point(&there.points, c)))))
            }))
        })
        .collect();
    let known: Vec<Option<Known>> = (0..n)
        .map(|i| {
            let raw = frames[i].raw.as_ref()?;
            let corners = average(i, wide(3), &|j| {
                let there = meshed[j].filter(|_| run[j] == run[i])?;
                Some(there.map(|eye| eye.map(|c| path[i].of(path[j].back(c)))))
            });
            let mut known = Known {
                raw,
                corners,
                half: corners.map(|[a, b]| (b - a).abs() / 2.0),
                radius: [0.0; 2],
                iris: [[0.0; 2]; 2],
                clear: [0.0; 2],
                mesh: [0.0; 2],
                lids: [[[0.0; 5]; 2]; 2],
                open: [0.0; 2],
                yaw: yaw(&raw.points),
                down: 0.0,
            };
            for e in 0..2 {
                let ([a, b], half) = (corners[e], known.half[e]);
                if half < 1.0 {
                    return None;
                }
                let (mid, axis) = ((a + b).times(0.5), (b - a).times(0.5 / half));
                let local = |z: Cx| (z - mid) * axis.conj();
                let shape = &raw.eyes[e];
                let place = |[s, t]: [f64; 2]| {
                    let [x, y] = shape.place(s, t);
                    local(Cx(x, y))
                };
                known.radius[e] = ratio[e] * half;
                let mm = IRIS_MM as f64 / (2.0 * known.radius[e]);
                let (at, clear) = raw.crops[e].locate(factor[e]);
                let iris = place(at);
                known.iris[e] = [iris.0 * mm, iris.1 * mm];
                known.clear[e] = clear;
                known.mesh[e] = place(shape.iris).0 * mm;
                for k in 0..2 {
                    known.lids[e][k] = fit(&EYE_LANDMARKS[e].lids[k].map(|p| {
                        let z = local(point(&raw.points, p)).times(1.0 / half);
                        [z.0, z.1]
                    }))?;
                }
                known.open[e] = known.lids[e][1][4] - known.lids[e][0][4];
                known.down +=
                    (6.5 * shape.iris[1] + 2.7 * known.lids[e][0][4] * half + 3.5 * known.lids[e][1][4] * half) * mm
                        / 2.0;
            }
            known.down += 21.0;
            Some(known)
        })
        .collect();
    let near = |i: usize, by: usize| {
        let run = &run;
        window(i, by).filter(move |&j| run[j] == run[i]).filter_map(|j| known[j].as_ref().map(|k| (j, k)))
    };

    // Which frames show where the eyes look.
    let all = || known.iter().flatten();
    let typical = [0, 1].map(|e| median(all().map(|k| k.open[e])));
    let squint = median(all().map(|k| k.iris[0][0] - k.iris[1][0]));
    let usual = [0, 1].map(|e| median(all().map(|k| k.mesh[e] - k.iris[e][0])));
    let rest = [0, 1].map(|e| median(all().map(|k| k.mesh[e])));
    let shows: Vec<bool> = known
        .iter()
        .map(|known| {
            known.as_ref().is_some_and(|k| {
                (k.iris[0][0] - k.iris[1][0] - squint).abs() < 1.6
                    && k.gap() > 0.75
                    && (0..2).all(|e| {
                        k.open[e] > 0.55 * typical[e]
                            && k.clear[e] > 0.12
                            && (k.mesh[e] - k.iris[e][0] - usual[e]).abs()
                                < 1.4 + MESH_DIFFERS * (k.mesh[e] - rest[e]).abs()
                    })
            })
        })
        .collect();
    let good: Vec<bool> = (0..n)
        .map(|i| shows[i] && window(i, 1).all(|j| shows[j] || shot[j] != shot[i] || known[j].is_none()))
        .collect();
    let gap = [0, 1].map(|e| {
        median((0..n).filter(|&i| good[i]).filter_map(|i| known[i].as_ref()).map(|k| k.mesh[e] - k.iris[e][0]))
    });

    // The iris in the picture is exact from frame to frame, Face Mesh's drifts less over many.
    let slow = |i: usize, f: &dyn Fn(&Known) -> f64| {
        let by = wide(7);
        mean(near(i, by).filter(|(j, _)| good[*j]).map(|(j, k)| (f(k), fade(i, j, by))))
    };
    let lean: Vec<f64> = (0..n)
        .map(|i| {
            MESH_SHARE * slow(i, &|k| (k.mesh[0] + k.mesh[1]) / 2.0 - k.gaze())
                + CORNERS_FOLLOW / (1.0 - CORNERS_FOLLOW) * slow(i, &|k| k.gaze())
        })
        .collect();
    // A frame that does not show where the eyes look takes it from the ones around it.
    let gaze = |j: usize| known[j].as_ref().map_or(0.0, Known::gaze);
    let held: Vec<Option<(f64, f64)>> = (0..n)
        .map(|i| {
            let weight = |j: usize| 1.0 - smooth(HOLD_S.0, HOLD_S.1, (time(j) - time(i)).abs());
            let before = (0..=i).rev().take_while(|&j| shot[j] == shot[i]).find(|&j| good[j]);
            let after = (i..n).take_while(|&j| shot[j] == shot[i]).find(|&j| good[j]);
            match (before, after) {
                (Some(a), Some(b)) if a == b => Some((gaze(a), 1.0)),
                (Some(a), Some(b)) => {
                    let share = smooth(time(a), time(b), time(i));
                    Some((gaze(a) + (gaze(b) - gaze(a)) * share, weight(a).max(weight(b))))
                }
                (Some(j), None) | (None, Some(j)) => Some((gaze(j), weight(j))),
                (None, None) => None,
            }
        })
        .collect();
    // A blink lowers the lid too, but not for half a second.
    let lasting: Vec<f64> = (0..n).map(|i| median(near(i, wide(8)).map(|(_, k)| k.down))).collect();

    let ball = BALL_MM as f64;
    own.map(|i| {
        let t_us = frames[i].t_us;
        let Some(here) = &known[i] else { return (t_us, EyeFrame::default()) };
        let turn = mean(near(i, wide(7)).map(|(_, k)| (k.yaw, 1.0)));
        // A jump of the eyes stays one; noise under about a degree goes.
        let calm = held[i].map(|(x, _)| {
            mean(window(i, wide(2)).filter(|&j| shot[j] == shot[i]).filter_map(|j| {
                let (v, _) = held[j]?;
                let by = 1.0 - i.abs_diff(j) as f64 / (3.5 * rate);
                Some((v, by * (-((v - x) / 0.25).powi(2) / 2.0).exp()))
            }))
        });
        let (mut shift, mut strength, mut facing) = (0.0, 0.0, 0.0);
        if let (Some(x), Some((_, weight))) = (calm, held[i]) {
            let by = wide(15);
            let steady = mean(
                near(i, by).filter_map(|(j, k)| Some((held[j]?.0 + lean[j] - LENS_MM * k.yaw.sin(), fade(i, j, by)))),
            );
            let off = steady + MOVES * (x + lean[i] - LENS_MM * turn.sin() - steady);
            let aside = (off / ball).clamp(-1.0, 1.0).asin().to_degrees();
            let left = LEFT_DEG * (aside / LEFT_DEG).tanh();
            shift = ball * left.to_radians().sin() - off;
            facing = (1.0 - smooth(ASIDE_FADE.0, ASIDE_FADE.1, aside.abs()))
                * (1.0 - smooth(TURN_FADE.0, TURN_FADE.1, turn.to_degrees().abs()));
            strength = weight * facing;
        }
        // A closing eye, by its lids or by an iris that cannot be found, stays as it is.
        let gap_now = here.gap();
        let clear = here.clear[0].min(here.clear[1]);
        strength *= smooth(0.55, 0.85, gap_now) * smooth(0.05, 0.2, clear).max(smooth(1.0, 1.3, gap_now));
        let by = wide(4);
        let low = mean(near(i, by).map(|(j, _)| (lasting[j], fade(i, j, by))));
        let meant = 1.0 - smooth(DOWN_FADE.0, DOWN_FADE.1, low);
        strength *= meant;
        let below = (low - LENS_DOWN).max(0.0);
        let lift = LIFT_MAX
            * (((below * below + 4.0).sqrt() - 2.0) / LIFT_MAX).tanh()
            * meant
            * facing
            * smooth(0.35, 0.9, gap_now);
        // The side the irises come from: 1 on the right of the picture, 0 on the left.
        let from = usize::from(shift < 0.0);
        let eyes = [0, 1].map(|e| {
            let around = || window(i, wide(2)).filter(|&j| shot[j] == shot[i]).filter_map(|j| known[j].as_ref());
            let calm_lids: [[f64; 5]; 2] =
                [0, 1].map(|k| std::array::from_fn(|c| median(around().map(|n| n.lids[e][k][c]))));
            let still = (0..2).all(|k| (calm_lids[k][4] - here.lids[e][k][4]).abs() < 0.05);
            let lids = if still { calm_lids } else { here.lids[e] };
            let mut along = if here.clear[e] > 0.12 {
                here.iris[e][0]
            } else {
                here.mesh[e] - if gap[e].is_nan() { 0.0 } else { gap[e] }
            };
            // The noise the smoothing took out of both eyes goes from each too.
            if let Some(x) = calm.filter(|x| good[i] && (x - here.gaze()).abs() < 0.4) {
                along += x - here.gaze();
            }
            let level = median(near(i, wide(3)).filter(|(j, _)| good[*j]).map(|(_, k)| k.iris[e][1]));
            let across = if level.is_nan() { median(all().map(|k| k.iris[e][1])) } else { level };
            let whites: Vec<[White; 2]> =
                near(i, wide(15)).filter(|(j, _)| good[*j]).map(|(_, k)| k.raw.whites[e]).collect();
            let (white, clean) = light(&whites, from);
            let to = |c: Cx| [(c.0 / picture_width) as f32, (c.1 / picture_width) as f32];
            Eye {
                corners: here.corners[e].map(to),
                radius: (here.radius[e] / picture_width) as f32,
                iris: [along as f32, across as f32],
                upper: lids[0].map(|v| v as f32),
                lower: lids[1].map(|v| v as f32),
                white: white.map(|v| v as f32),
                clean: clean as f32,
            }
        });
        (t_us, EyeFrame { eyes, shift: (shift * strength) as f32, lift: lift as f32 })
    })
    .collect()
}

/// How bright each channel of the white is on the side `from` an iris comes from against its other side, and how much
/// of its own white that side shows. Little of it shows, and that in the corner's shadow.
fn light(seen: &[[White; 2]], from: usize) -> ([f64; 3], f64) {
    if seen.is_empty() {
        return ([0.85; 3], 0.0);
    }
    let clean = own_white(median(seen.iter().map(|w| w[from].wide)));
    let lit: Vec<&[White; 2]> = seen.iter().filter(|w| w.iter().all(|side| dot(side.colour, LUMA) > 1.0)).collect();
    if lit.is_empty() {
        return ([0.85; 3], clean);
    }
    let against = median(lit.iter().map(|w| {
        let ratio = dot(w[from].colour, LUMA) / dot(w[1 - from].colour, LUMA);
        ratio / (1.0 - 0.3 * (1.0 - smooth(0.9, 1.3, w[from].wide)))
    }));
    let bright = (0.8 * against + 0.2 * 0.85).clamp(0.62, 1.15);
    let tint = [0, 1, 2].map(|c| median(lit.iter().map(|w| w[from].colour[c] / w[1 - from].colour[c].max(1.0))));
    let tone = dot(tint, LUMA).max(1e-3);
    (tint.map(|c| bright * (1.0 + clean * ((c / tone).clamp(0.8, 1.2) - 1.0))), clean)
}
