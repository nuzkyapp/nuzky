//! How the head moves from one frame to the next. Face Mesh's head jumps a fraction of a pixel each frame, which an
//! iris held against it would show, so the skin between the brows and on the nose is followed in the picture.
use super::filter::median;
use super::iris::{Grey, Picture, dot};

/// A point or a turn with scale in the picture's plane, as a complex number.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Cx(pub f64, pub f64);

impl std::ops::Add for Cx {
    type Output = Cx;
    fn add(self, o: Cx) -> Cx {
        Cx(self.0 + o.0, self.1 + o.1)
    }
}
impl std::ops::Sub for Cx {
    type Output = Cx;
    fn sub(self, o: Cx) -> Cx {
        Cx(self.0 - o.0, self.1 - o.1)
    }
}
impl std::ops::Mul for Cx {
    type Output = Cx;
    fn mul(self, o: Cx) -> Cx {
        Cx(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
}
impl Cx {
    pub fn times(self, k: f64) -> Cx {
        Cx(self.0 * k, self.1 * k)
    }
    pub fn conj(self) -> Cx {
        Cx(self.0, -self.1)
    }
    pub fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
    pub fn over(self, o: Cx) -> Cx {
        (self * o.conj()).times(1.0 / (o.0 * o.0 + o.1 * o.1))
    }
}

/// Takes a point of one frame to where the head has it in another: turned and scaled by `turn`, then moved by `by`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Move {
    pub turn: Cx,
    pub by: Cx,
}

impl Move {
    pub const STILL: Move = Move { turn: Cx(1.0, 0.0), by: Cx(0.0, 0.0) };

    pub fn of(self, z: Cx) -> Cx {
        self.turn * z + self.by
    }
    pub fn back(self, z: Cx) -> Cx {
        (z - self.by).over(self.turn)
    }
    pub fn then(self, next: Move) -> Move {
        Move { turn: next.turn * self.turn, by: next.of(self.by) }
    }
}

/// Points of the face that hold still when the eyes, mouth and brows move.
pub(super) const RIGID: [usize; 25] =
    [6, 168, 197, 195, 5, 4, 10, 109, 338, 67, 297, 54, 284, 21, 251, 162, 389, 127, 356, 234, 454, 93, 323, 98, 327];
/// The inner ends of the brows and the bridge of the nose.
const SKIN: [usize; 15] = [107, 336, 9, 8, 168, 6, 197, 122, 351, 55, 285, 65, 295, 193, 417];
const EYES: [usize; 2] = [33, 263];

pub(super) fn point(points: &[[f32; 3]], i: usize) -> Cx {
    Cx(points[i][0] as f64, points[i][1] as f64)
}

fn mean(points: impl ExactSizeIterator<Item = Cx>) -> Cx {
    let n = points.len() as f64;
    points.fold(Cx::default(), |a, b| a + b).times(1.0 / n)
}

fn skin(points: &[[f32; 3]]) -> Cx {
    mean(SKIN.iter().map(|&i| point(points, i)))
}

pub(super) fn middle(points: &[[f32; 3]]) -> Cx {
    mean(RIGID.iter().map(|&i| point(points, i)))
}

/// The distance between the outer corners of the eyes.
pub(super) fn width(points: &[[f32; 3]]) -> f64 {
    (point(points, EYES[1]) - point(points, EYES[0])).abs()
}

/// The least-squares move of the face's rigid points from `a` to `b`.
pub(super) fn similarity(a: &[[f32; 3]], b: &[[f32; 3]]) -> Move {
    let (ma, mb) = (middle(a), middle(b));
    let (mut up, mut down) = (Cx::default(), 0.0);
    for &i in &RIGID {
        let (p, q) = (point(a, i) - ma, point(b, i) - mb);
        up = up + p.conj() * q;
        down += p.0 * p.0 + p.1 * p.1;
    }
    let turn = if down > 0.0 { up.times(1.0 / down) } else { Cx(1.0, 0.0) };
    Move { turn, by: mb - turn * ma }
}

/// A frame kept until the next one: the brightness around the bridge of its nose, a tiny copy of it and its landmarks.
pub(super) struct Seen {
    nose: Grey,
    tiny: Vec<f64>,
    points: Vec<[f32; 3]>,
}

const TINY: usize = 48;
const GREY: [f64; 3] = [0.299, 0.587, 0.114];

impl Seen {
    pub fn of(picture: Picture, points: &[[f32; 3]]) -> Seen {
        let (mut sums, mut counts) = (vec![0f64; TINY * TINY], vec![0f64; TINY * TINY]);
        for y in (0..picture.height).step_by((picture.height / 192).max(1)) {
            for x in (0..picture.width).step_by((picture.width / 192).max(1)) {
                let cell = y * TINY / picture.height * TINY + x * TINY / picture.width;
                sums[cell] += dot(picture.at(x as i64, y as i64), GREY);
                counts[cell] += 1.0;
            }
        }
        let nose = skin(points);
        Seen {
            nose: picture.grey([nose.0, nose.1], width(points) * (SIDE as f64 / WIDE + 0.2), GREY),
            tiny: sums.iter().zip(&counts).map(|(s, n)| s / n.max(1.0)).collect(),
            points: points.to_vec(),
        }
    }

    /// Whether `next` is another shot: the face jumps, or the picture around it is another one.
    pub fn cut_to(&self, next: &Seen) -> bool {
        let apart = self.tiny.iter().zip(&next.tiny).map(|(a, b)| (a - b).abs()).sum::<f64>() / (TINY * TINY) as f64;
        (middle(&next.points) - middle(&self.points)).abs() > 0.35 * width(&next.points) || apart > 25.0
    }

    /// The head's move to `next`: Face Mesh's, moved to where the skin itself went.
    pub fn moved_to(&self, next: &Seen) -> Move {
        let mesh = similarity(&self.points, &next.points);
        let wide = width(&next.points);
        let f = WIDE / wide;
        let from = skin(&self.points);
        let (a, b) = (Level::of(&self.nose, from, f), Level::of(&next.nose, mesh.of(from), f));
        let mut off: Vec<Cx> = Vec::new();
        let (a, b) = (a.smaller(), b.smaller());
        for &i in &SKIN {
            let z = point(&self.points, i) - from;
            if let Some(went) = follow(&a, &b, [z.0 * f + SIDE as f64 / 2.0, z.1 * f + SIDE as f64 / 2.0]) {
                off.push(Cx(went[0] - SIDE as f64 / 2.0, went[1] - SIDE as f64 / 2.0).times(1.0 / f) - mesh.turn * z);
            }
        }
        if off.len() < 6 {
            return mesh;
        }
        let middle = Cx(median(off.iter().map(|d| d.0)), median(off.iter().map(|d| d.1)));
        let spread = median(off.iter().map(|d| (*d - middle).abs())) / wide;
        if middle.abs() > 0.06 * wide || spread > 0.02 {
            return mesh;
        }
        Move { turn: mesh.turn, by: mesh.by + middle }
    }
}

/// The skin is followed on copies this many pixels wide with the eyes `WIDE` apart, so it costs the same for every
/// picture.
const SIDE: usize = 128;
const WIDE: f64 = 90.0;
/// Half the side of the window of skin that is looked for.
const REACH: i64 = 8;

struct Level {
    side: usize,
    grey: Vec<f64>,
}

impl Level {
    fn of(picture: &Grey, centre: Cx, f: f64) -> Level {
        let taps = (1.0 / f).ceil().max(1.0) as usize;
        let part = |k: usize| (k as f64 + 0.5) / taps as f64 - 0.5;
        let grey = (0..SIDE * SIDE)
            .map(|i| {
                let (u, v) = ((i % SIDE) as f64 - SIDE as f64 / 2.0, (i / SIDE) as f64 - SIDE as f64 / 2.0);
                let sum: f64 = (0..taps * taps)
                    .map(|k| {
                        let (x, y) = (centre.0 + (u + part(k % taps)) / f, centre.1 + (v + part(k / taps)) / f);
                        picture.bilinear(x, y)
                    })
                    .sum();
                sum / (taps * taps) as f64
            })
            .collect();
        Level { side: SIDE, grey }
    }

    fn at(&self, x: i64, y: i64) -> f64 {
        let n = self.side as i64 - 1;
        self.grey[(y.clamp(0, n) * self.side as i64 + x.clamp(0, n)) as usize]
    }

    fn between(&self, x: f64, y: f64) -> f64 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (i, j) = (x0 as i64, y0 as i64);
        (self.at(i, j) * (1.0 - fx) + self.at(i + 1, j) * fx) * (1.0 - fy)
            + (self.at(i, j + 1) * (1.0 - fx) + self.at(i + 1, j + 1) * fx) * fy
    }

    /// This one and two more, each half the size of the one before.
    fn smaller(self) -> [Level; 3] {
        const W: [f64; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
        let half = |level: &Level| {
            let side = level.side / 2;
            let grey = (0..side * side)
                .map(|i| {
                    let (x, y) = ((i % side * 2) as i64, (i / side * 2) as i64);
                    (0..25).map(|k| W[k % 5] * W[k / 5] * level.at(x + k as i64 % 5 - 2, y + k as i64 / 5 - 2)).sum()
                })
                .collect();
            Level { side, grey }
        };
        let second = half(&self);
        let third = half(&second);
        [self, second, third]
    }
}

/// Where the skin around `at` of `a` lies in `b` (Lucas-Kanade from the smallest copies up); `None` where there is
/// nothing to hold on to.
fn follow(a: &[Level; 3], b: &[Level; 3], at: [f64; 2]) -> Option<[f64; 2]> {
    let mut by = [0.0; 2];
    for k in (0..3).rev() {
        let (a, b) = (&a[k], &b[k]);
        let shrink = (1 << k) as f64;
        let p = at.map(|v| v / shrink);
        by = by.map(|v| v * 2.0);
        let window = (-REACH..=REACH).flat_map(|j| (-REACH..=REACH).map(move |i| (i as f64, j as f64)));
        let mut points = Vec::with_capacity(289);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (i, j) in window {
            let (x, y) = (p[0] + i, p[1] + j);
            let g = |dx: f64, dy: f64| a.between(x + dx, y + dy);
            let (nw, n, ne, w, e, sw, s, se) = (
                g(-1.0, -1.0),
                g(0.0, -1.0),
                g(1.0, -1.0),
                g(-1.0, 0.0),
                g(1.0, 0.0),
                g(-1.0, 1.0),
                g(0.0, 1.0),
                g(1.0, 1.0),
            );
            let ix = (3.0 * (ne + se - nw - sw) + 10.0 * (e - w)) / 32.0;
            let iy = (3.0 * (sw + se - nw - ne) + 10.0 * (s - n)) / 32.0;
            xx += ix * ix;
            xy += ix * iy;
            yy += iy * iy;
            points.push((x, y, g(0.0, 0.0), ix, iy));
        }
        let det = xx * yy - xy * xy;
        let least = (xx + yy - ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt()) / (2.0 * points.len() as f64);
        if least < 0.1 || det <= 0.0 {
            if k == 0 {
                return None;
            }
            continue;
        }
        for _ in 0..30 {
            let (mut bx, mut bw) = (0.0, 0.0);
            for &(x, y, v, ix, iy) in &points {
                let d = v - b.between(x + by[0], y + by[1]);
                bx += d * ix;
                bw += d * iy;
            }
            let step = [(yy * bx - xy * bw) / det, (xx * bw - xy * bx) / det];
            by = [by[0] + step[0], by[1] + step[1]];
            if step[0].hypot(step[1]) < 0.01 {
                break;
            }
        }
    }
    let went = [at[0] + by[0], at[1] + by[1]];
    went.iter().all(|v| (0.0..SIDE as f64).contains(v)).then_some(went)
}
