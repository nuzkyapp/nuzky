//! How the camera moved between the frames of a video, from the picture alone: corners spread over the picture are
//! found in a key frame and looked for in the frames after it to a fraction of a pixel (pyramidal Lucas-Kanade), and
//! the turn, zoom and shift most of them agree on is the camera's. Corners that disagree, on people and cars passing by,
//! count less the longer they do. A key frame lasts while its corners are found, so errors do not add up from
//! frame to frame.

use std::sync::Arc;

/// The longer side of the picture looked at.
pub(super) const LONG_SIDE: u32 = 640;
const LEVELS: usize = 4;
/// Half the side of the patch around a corner.
const REACH: i32 = 7;
const SIDE: usize = (2 * REACH + 1) as usize;
const PATCH: usize = SIDE * SIDE;
const STEPS: usize = 12;
/// The side of the squares of the picture that each give up to `PER_CELL` corners.
const CELL: usize = 40;
const PER_CELL: usize = 2;
/// The least a corner's brightness changes in every direction: per pixel, on average over its patch, squared.
const TEXTURE: f32 = 6e-5;
/// The brightness by which a found patch may differ from the corner's on average.
const UNLIKE: f32 = 0.06;
/// How far from where the camera's motion puts it a corner that moved with the picture may be, in pixels.
const AGREE: f32 = 0.8;
const TRIES: usize = 160;
/// The least corners, and share of the key frame's corners, that agree on a motion.
const FEWEST: usize = 10;
const FEWEST_SHARE: f32 = 0.2;
/// The share of the key frame's corners still agreeing below which the next frame starts from a new key frame: while
/// the camera walks, near and far things move apart, and which of them most corners are on would change.
const RENEW_SHARE: f32 = 0.9;
/// How far the picture may move from its key frame, in shares of its longer side, turn and zoom.
const RENEW_SHIFT: f32 = 0.12;
const RENEW_TURN: f32 = 0.05;
/// Frames looked for in the same key frame after one it was not found in, as after a flash.
const PATIENCE: usize = 4;
/// The difference of brightness between two frames that share nothing from which on they are two shots.
const OTHER_SHOT: f32 = 0.08;

/// A turn, zoom and shift: a point `z` goes to `a z + b`, both as complex numbers, about the middle of the picture
/// with its longer side as 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Similar {
    pub(super) a: [f64; 2],
    pub(super) b: [f64; 2],
}

pub(super) fn times([a, b]: [f64; 2], [c, d]: [f64; 2]) -> [f64; 2] {
    [a * c - b * d, a * d + b * c]
}

pub(super) fn over(z: [f64; 2], [c, d]: [f64; 2]) -> [f64; 2] {
    let n = c * c + d * d;
    let [x, y] = times(z, [c, -d]);
    [x / n, y / n]
}

impl Similar {
    pub(super) const STILL: Similar = Similar { a: [1.0, 0.0], b: [0.0, 0.0] };

    pub(super) fn apply(&self, z: [f64; 2]) -> [f64; 2] {
        let [x, y] = times(self.a, z);
        [x + self.b[0], y + self.b[1]]
    }

    /// `self` after `first`.
    pub(super) fn after(&self, first: &Similar) -> Similar {
        Similar { a: times(self.a, first.a), b: self.apply(first.b) }
    }

    /// The motion that, made `n` times, is this one.
    pub(super) fn part(&self, n: usize) -> Similar {
        let [x, y] = self.a;
        let (size, turn) = (x.hypot(y).powf(1.0 / n as f64), y.atan2(x) / n as f64);
        let a = [size * turn.cos(), size * turn.sin()];
        let whole = [1.0 - x, -y];
        let b = if whole[0].hypot(whole[1]) > 1e-9 {
            times(self.b, over([1.0 - a[0], -a[1]], whole))
        } else {
            self.b.map(|v| v / n as f64)
        };
        Similar { a, b }
    }

    pub(super) fn inverse(&self) -> Similar {
        let [x, y] = over(self.b, self.a);
        Similar { a: over([1.0, 0.0], self.a), b: [-x, -y] }
    }
}

/// How the picture moved since the frame before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Moved {
    pub(super) by: Similar,
    /// Another shot starts here, so it did not move from the frame before.
    pub(super) cut: bool,
}

/// Brightness, row by row, 0 to 1.
#[derive(Clone)]
struct Plane {
    width: usize,
    height: usize,
    px: Vec<f32>,
}

impl Plane {
    fn halved(&self) -> Plane {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut px = Vec::with_capacity(width * height);
        for y in 0..height {
            let (above, below) = (2 * y, (2 * y + 1).min(self.height - 1));
            for x in 0..width {
                let (left, right) = (2 * x, (2 * x + 1).min(self.width - 1));
                let row = |y: usize| self.px[y * self.width + left] + self.px[y * self.width + right];
                px.push((row(above) + row(below)) / 4.0);
            }
        }
        Plane { width, height, px }
    }

    /// The patch around a point, bilinear; `None` where it leaves the picture.
    fn patch(&self, x: f32, y: f32, reach: i32, out: &mut [f32]) -> bool {
        let (x0, y0) = (x.floor(), y.floor());
        let (left, top) = (x0 as i32 - reach, y0 as i32 - reach);
        let side = 2 * reach + 1;
        if !(x.is_finite() && y.is_finite())
            || left < 0
            || top < 0
            || left + side >= self.width as i32
            || top + side >= self.height as i32
        {
            return false;
        }
        let (fx, fy) = (x - x0, y - y0);
        let weights = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
        let side = side as usize;
        for row in 0..side {
            let at = (top as usize + row) * self.width + left as usize;
            let (upper, lower) = (&self.px[at..at + side + 1], &self.px[at + self.width..at + self.width + side + 1]);
            for (column, value) in out[row * side..(row + 1) * side].iter_mut().enumerate() {
                *value = weights[0] * upper[column]
                    + weights[1] * upper[column + 1]
                    + weights[2] * lower[column]
                    + weights[3] * lower[column + 1];
            }
        }
        true
    }
}

/// One frame's brightness at falling sizes.
pub(super) struct Picture {
    levels: Vec<Plane>,
}

impl Picture {
    /// The upright picture of `size`, whose pixels are those of `rgba` that `shown` names.
    pub(super) fn new(rgba: &[u8], shown: &[usize], size: (u32, u32)) -> Picture {
        let pixels = rgba.as_chunks::<4>().0;
        let px = shown
            .iter()
            .map(|&i| {
                let [r, g, b, _] = pixels[i];
                (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0
            })
            .collect();
        let mut levels = vec![Plane { width: size.0 as usize, height: size.1 as usize, px }];
        while levels.len() < LEVELS && levels[levels.len() - 1].width.min(levels[levels.len() - 1].height) > 4 * SIDE {
            levels.push(levels[levels.len() - 1].halved());
        }
        Picture { levels }
    }

    fn unlike(&self, other: &Picture) -> f32 {
        let (Some(a), Some(b)) = (self.levels.last(), other.levels.last()) else { return 0.0 };
        a.px.iter().zip(&b.px).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.px.len().max(1) as f32
    }

    /// The strongest corners of every square of the picture.
    fn corners(&self) -> Vec<[f32; 2]> {
        let plane = &self.levels[0];
        let (w, h) = (plane.width, plane.height);
        let edge = REACH as usize + 2;
        if w <= 2 * edge || h <= 2 * edge {
            return Vec::new();
        }
        let mut sums = [vec![0f64; (w + 1) * (h + 1)], vec![0f64; (w + 1) * (h + 1)], vec![0f64; (w + 1) * (h + 1)]];
        for y in 0..h {
            let mut row = [0f64; 3];
            for x in 0..w {
                let inside = x > 0 && y > 0 && x + 1 < w && y + 1 < h;
                let (gx, gy) = if inside {
                    let i = y * w + x;
                    ((plane.px[i + 1] - plane.px[i - 1]) / 2.0, (plane.px[i + w] - plane.px[i - w]) / 2.0)
                } else {
                    (0.0, 0.0)
                };
                for (k, v) in [gx * gx, gx * gy, gy * gy].into_iter().enumerate() {
                    row[k] += v as f64;
                    sums[k][(y + 1) * (w + 1) + x + 1] = sums[k][y * (w + 1) + x + 1] + row[k];
                }
            }
        }
        let around = 3;
        let texture = |x: usize, y: usize| {
            let (x0, y0, x1, y1) = (x - around, y - around, x + around + 1, y + around + 1);
            let sum = |k: usize| {
                let s = &sums[k];
                s[y1 * (w + 1) + x1] - s[y0 * (w + 1) + x1] - s[y1 * (w + 1) + x0] + s[y0 * (w + 1) + x0]
            };
            let (xx, xy, yy) = (sum(0), sum(1), sum(2));
            let least = (xx + yy) / 2.0 - (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt();
            (least / ((2 * around + 1) * (2 * around + 1)) as f64) as f32
        };
        let mut corners = Vec::new();
        for top in (edge..h - edge).step_by(CELL) {
            for left in (edge..w - edge).step_by(CELL) {
                let mut found: Vec<(f32, usize, usize)> = Vec::new();
                for y in (top..(top + CELL).min(h - edge)).step_by(2) {
                    for x in (left..(left + CELL).min(w - edge)).step_by(2) {
                        let strength = texture(x, y);
                        if strength > TEXTURE {
                            found.push((strength, x, y));
                        }
                    }
                }
                found.sort_by(|a, b| b.0.total_cmp(&a.0));
                let mut taken: Vec<(usize, usize)> = Vec::new();
                for (_, x, y) in found {
                    if taken.iter().all(|&(a, b)| a.abs_diff(x) + b.abs_diff(y) > CELL / 2) {
                        taken.push((x, y));
                        corners.push([x as f32, y as f32]);
                    }
                    if taken.len() == PER_CELL {
                        break;
                    }
                }
            }
        }
        corners
    }

    /// Where the patch of `self` around `from` is in `next`, looked for from `guess` on.
    fn follow(&self, next: &Picture, from: [f32; 2], guess: [f32; 2]) -> Option<[f32; 2]> {
        let mut shift = [guess[0] - from[0], guess[1] - from[1]];
        let mut wide = [0f32; (SIDE + 2) * (SIDE + 2)];
        let (mut look, mut dx, mut dy, mut seen) = ([0f32; PATCH], [0f32; PATCH], [0f32; PATCH], [0f32; PATCH]);
        let mut unlike = f32::MAX;
        for level in (0..self.levels.len()).rev() {
            let k = 1.0 / (1 << level) as f32;
            let at = |v: f32| (v + 0.5) * k - 0.5;
            let (x, y) = (at(from[0]), at(from[1]));
            if !self.levels[level].patch(x, y, REACH + 1, &mut wide) {
                continue;
            }
            let (mut xx, mut xy, mut yy) = (0f32, 0f32, 0f32);
            for row in 0..SIDE {
                for column in 0..SIDE {
                    let i = (row + 1) * (SIDE + 2) + column + 1;
                    let (gx, gy) = ((wide[i + 1] - wide[i - 1]) / 2.0, (wide[i + SIDE + 2] - wide[i - SIDE - 2]) / 2.0);
                    let j = row * SIDE + column;
                    (look[j], dx[j], dy[j]) = (wide[i], gx, gy);
                    xx += gx * gx;
                    xy += gx * gy;
                    yy += gy * gy;
                }
            }
            let det = xx * yy - xy * xy;
            if det < 1e-7 {
                continue;
            }
            let mut moved = [shift[0] * k, shift[1] * k];
            for _ in 0..STEPS {
                if !next.levels[level].patch(x + moved[0], y + moved[1], REACH, &mut seen) {
                    if level == 0 {
                        return None;
                    }
                    break;
                }
                let offset = seen.iter().zip(&look).map(|(s, l)| s - l).sum::<f32>() / PATCH as f32;
                let (mut bx, mut by, mut apart) = (0f32, 0f32, 0f32);
                for i in 0..PATCH {
                    let e = seen[i] - look[i] - offset;
                    bx += e * dx[i];
                    by += e * dy[i];
                    apart += e.abs();
                }
                unlike = apart / PATCH as f32;
                let step = [(yy * bx - xy * by) / det, (xx * by - xy * bx) / det];
                moved = [moved[0] - step[0], moved[1] - step[1]];
                if step[0].hypot(step[1]) < 0.005 {
                    break;
                }
            }
            shift = [moved[0] / k, moved[1] / k];
        }
        let at = [from[0] + shift[0], from[1] + shift[1]];
        (unlike < UNLIKE && at[0].is_finite() && at[1].is_finite()).then_some(at)
    }
}

/// A corner of the key frame, in pixels.
struct Corner {
    home: [f32; 2],
    last: [f32; 2],
    /// How reliably it moved with the picture so far, 0 to 1.
    trust: f32,
}

struct Key {
    picture: Arc<Picture>,
    corners: Vec<Corner>,
    /// From the key frame to the last frame it was found in, in pixels.
    to_last: Similar,
}

/// Follows the camera through the frames of one shot after another, in order.
pub(super) struct Camera {
    size: (u32, u32),
    key: Option<Key>,
    last: Option<Arc<Picture>>,
    lost: usize,
}

impl Camera {
    pub(super) fn new(size: (u32, u32)) -> Camera {
        Camera { size, key: None, last: None, lost: 0 }
    }

    /// Adds the next frame, `picture` at `t_us`, to `frames`: how it moved since the frame before. When that cannot be
    /// told, as of a wall without a mark or a blurred picture, it did not; once the picture is found again, those
    /// frames share the way it went.
    pub(super) fn add(&mut self, t_us: i64, picture: Arc<Picture>, frames: &mut Vec<(i64, Moved)>) {
        let lost = self.lost;
        let moved = self.next(picture);
        frames.push((t_us, moved));
        if lost > 0 && self.lost == 0 && moved.by != Similar::STILL {
            let from = frames.len().saturating_sub(lost + 1);
            let part = Moved { by: moved.by.part(frames.len() - from), cut: false };
            frames[from..].iter_mut().for_each(|(_, m)| *m = part);
        }
    }

    fn next(&mut self, picture: Arc<Picture>) -> Moved {
        let still = Moved { by: Similar::STILL, cut: false };
        let Some(key) = &mut self.key else {
            self.start(picture);
            return still;
        };
        if let Some((pose, share)) = key.find(&picture) {
            let by = pose.after(&key.to_last.inverse());
            key.to_last = pose;
            self.lost = 0;
            let far = pose.b[0].hypot(pose.b[1]) as f32 > RENEW_SHIFT * self.size.0.max(self.size.1) as f32;
            let turned = (pose.a[0] - 1.0).hypot(pose.a[1]) as f32 > RENEW_TURN;
            if share < RENEW_SHARE || far || turned {
                self.start(picture);
            } else {
                self.last = Some(picture);
            }
            return Moved { by: self.scaled(by), cut: false };
        }
        // Too fast or changed too much since the key frame, but maybe not since the last frame.
        if self.lost == 0 {
            // Right after a new key frame that is the last frame itself.
            let last = self.last.take().unwrap_or_else(|| key.picture.clone());
            let mut key = Key::new(last);
            if let Some((pose, _)) = key.find(&picture) {
                self.start(picture);
                return Moved { by: self.scaled(pose), cut: false };
            }
            if key.picture.unlike(&picture) > OTHER_SHOT && key.corners.len() >= 2 * FEWEST {
                self.start(picture);
                return Moved { by: Similar::STILL, cut: true };
            }
        }
        self.lost += 1;
        if self.lost > PATIENCE {
            self.start(picture);
        }
        still
    }

    fn start(&mut self, picture: Arc<Picture>) {
        self.key = Some(Key::new(picture));
        self.last = None;
        self.lost = 0;
    }

    /// A motion in pixels about the picture's middle with its longer side as 1.
    fn scaled(&self, by: Similar) -> Similar {
        let long = self.size.0.max(self.size.1) as f64;
        let middle = [(self.size.0 as f64 - 1.0) / 2.0, (self.size.1 as f64 - 1.0) / 2.0];
        let at = by.apply(middle);
        Similar { a: by.a, b: [(at[0] - middle[0]) / long, (at[1] - middle[1]) / long] }
    }
}

impl Key {
    fn new(picture: Arc<Picture>) -> Key {
        let corners =
            picture.corners().into_iter().map(|at| Corner { home: at, last: at, trust: 1.0 }).collect::<Vec<_>>();
        Key { picture, corners, to_last: Similar::STILL }
    }

    /// How the key frame moved to be `next`, and the share of its corners that agree.
    fn find(&mut self, next: &Picture) -> Option<(Similar, f32)> {
        let found: Vec<Option<[f32; 2]>> =
            self.corners.iter().map(|c| self.picture.follow(next, c.home, c.last)).collect();
        let pairs: Vec<Pair> = self
            .corners
            .iter()
            .zip(&found)
            .filter_map(|(c, at)| {
                at.map(|at| Pair { from: c.home.map(f64::from), to: at.map(f64::from), trust: c.trust })
            })
            .collect();
        let pose = agreed(&pairs)?;
        let mut agreeing = 0;
        for (corner, at) in self.corners.iter_mut().zip(&found) {
            let expected = pose.apply(corner.home.map(f64::from));
            let agrees =
                at.is_some_and(|at| (at[0] as f64 - expected[0]).hypot(at[1] as f64 - expected[1]) < AGREE as f64);
            corner.trust = corner.trust * 0.9 + if agrees { 0.1 } else { 0.0 };
            corner.last = if agrees { at.unwrap() } else { expected.map(|v| v as f32) };
            agreeing += agrees as usize;
        }
        let share = agreeing as f32 / self.corners.len().max(1) as f32;
        (agreeing >= FEWEST && share >= FEWEST_SHARE).then_some((pose, share))
    }
}

struct Pair {
    from: [f64; 2],
    to: [f64; 2],
    trust: f32,
}

impl Pair {
    fn off(&self, pose: &Similar) -> f64 {
        let at = pose.apply(self.from);
        (at[0] - self.to[0]).powi(2) + (at[1] - self.to[1]).powi(2)
    }
}

/// The motion most of the pairs agree on, by trying the motions of two of them at a time, then the weighted best fit.
fn agreed(pairs: &[Pair]) -> Option<Similar> {
    if pairs.len() < FEWEST {
        return None;
    }
    let limit = (AGREE * AGREE) as f64;
    let cost = |pose: &Similar| pairs.iter().map(|p| p.trust as f64 * p.off(pose).min(limit)).sum::<f64>();
    let mut best = (cost(&Similar::STILL), Similar::STILL);
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut pick = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % pairs.len()
    };
    for _ in 0..TRIES {
        let (p, q) = (&pairs[pick()], &pairs[pick()]);
        let (from, to) = ([q.from[0] - p.from[0], q.from[1] - p.from[1]], [q.to[0] - p.to[0], q.to[1] - p.to[1]]);
        if from[0].hypot(from[1]) < CELL as f64 {
            continue;
        }
        let a = over(to, from);
        let [x, y] = times(a, p.from);
        let pose = Similar { a, b: [p.to[0] - x, p.to[1] - y] };
        let cost = cost(&pose);
        if cost < best.0 {
            best = (cost, pose);
        }
    }
    let mut pose = best.1;
    for _ in 0..6 {
        let weights: Vec<f64> =
            pairs.iter().map(|p| p.trust as f64 * (1.0 - p.off(&pose) / (4.0 * limit)).max(0.0).powi(2)).collect();
        pose = fitted(pairs, &weights)?;
    }
    Some(pose)
}

fn fitted(pairs: &[Pair], weights: &[f64]) -> Option<Similar> {
    let total: f64 = weights.iter().sum();
    if total <= 1e-9 {
        return None;
    }
    let mean = |of: fn(&Pair) -> [f64; 2]| {
        let sum = pairs.iter().zip(weights).fold([0.0, 0.0], |s, (p, w)| [s[0] + w * of(p)[0], s[1] + w * of(p)[1]]);
        [sum[0] / total, sum[1] / total]
    };
    let (from, to) = (mean(|p| p.from), mean(|p| p.to));
    let (mut dot, mut cross, mut size) = (0.0, 0.0, 0.0);
    for (p, w) in pairs.iter().zip(weights) {
        let (f, t) = ([p.from[0] - from[0], p.from[1] - from[1]], [p.to[0] - to[0], p.to[1] - to[1]]);
        dot += w * (f[0] * t[0] + f[1] * t[1]);
        cross += w * (f[0] * t[1] - f[1] * t[0]);
        size += w * (f[0] * f[0] + f[1] * f[1]);
    }
    if size <= 1e-9 {
        return None;
    }
    let a = [dot / size, cross / size];
    let [x, y] = times(a, from);
    Some(Similar { a, b: [to[0] - x, to[1] - y] })
}
