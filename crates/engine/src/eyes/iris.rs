//! One eye of one frame: its shape from Face Mesh, and its iris found in the picture itself. Face Mesh's eye corners
//! follow a moved iris part of the way, so its own iris says too little of how far aside the eyes look.
use super::{poly, smooth};

/// Face Mesh landmarks of one eye: its corners from the left of the picture to the right, the iris's centre and
/// ring, and the lids from corner to corner.
pub(super) struct Landmarks {
    pub corners: [usize; 2],
    pub iris: usize,
    ring: [usize; 4],
    pub lids: [[usize; 9]; 2],
}

/// The person's right eye, on the left of the picture, then their left eye.
pub(super) const EYE_LANDMARKS: [Landmarks; 2] = [
    Landmarks {
        corners: [33, 133],
        iris: 468,
        ring: [469, 470, 471, 472],
        lids: [[33, 246, 161, 160, 159, 158, 157, 173, 133], [33, 7, 163, 144, 145, 153, 154, 155, 133]],
    },
    Landmarks {
        corners: [362, 263],
        iris: 473,
        ring: [474, 475, 476, 477],
        lids: [[362, 398, 384, 385, 386, 387, 388, 466, 263], [362, 382, 381, 380, 374, 373, 390, 249, 263]],
    },
];

/// An upright RGBA picture.
#[derive(Clone, Copy)]
pub(super) struct Picture<'a> {
    pub rgba: &'a [u8],
    pub width: usize,
    pub height: usize,
}

impl Picture<'_> {
    pub fn at(&self, x: i64, y: i64) -> [f64; 3] {
        let (x, y) = (x.clamp(0, self.width as i64 - 1) as usize, y.clamp(0, self.height as i64 - 1) as usize);
        let i = (y * self.width + x) * 4;
        [0, 1, 2].map(|c| self.rgba[i + c] as f64)
    }

    /// The brightness of the pixels within `reach` of `centre`, its channels weighed by `weights`.
    pub fn grey(&self, centre: [f64; 2], reach: f64, weights: [f64; 3]) -> Grey {
        let within = |c: f64, n: usize| {
            let first = ((c - reach).floor().max(0.0) as usize).min(n - 1);
            (first, ((c + reach).ceil().max(0.0) as usize + 1).clamp(first + 1, n))
        };
        let ((x0, x1), (y0, y1)) = (within(centre[0], self.width), within(centre[1], self.height));
        let values = (y0..y1)
            .flat_map(|y| self.rgba[(y * self.width + x0) * 4..(y * self.width + x1) * 4].as_chunks::<4>().0)
            .map(|p| dot([p[0] as f64, p[1] as f64, p[2] as f64], weights))
            .collect();
        Grey { x0: x0 as i64, y0: y0 as i64, width: (x1 - x0) as i64, height: (y1 - y0) as i64, values }
    }
}

/// The brightness of a piece of a picture; past its edges, that of the edge.
pub(super) struct Grey {
    x0: i64,
    y0: i64,
    width: i64,
    height: i64,
    values: Vec<f64>,
}

impl Grey {
    /// `N` × `N` pixels from the one at `x`, `y` on, each weighed by its column and row.
    fn weighed<const N: usize>(&self, x: i64, y: i64, wx: [f64; N], wy: [f64; N]) -> f64 {
        let (x, y) = (x - self.x0, y - self.y0);
        let inside = x >= 0 && y >= 0 && x + N as i64 <= self.width && y + N as i64 <= self.height;
        let mut sum = 0.0;
        for (j, wy) in wy.iter().enumerate() {
            let row = (y + j as i64).clamp(0, self.height - 1) * self.width;
            sum += wy
                * if inside {
                    let at = (row + x) as usize;
                    self.values[at..at + N].iter().zip(&wx).map(|(v, w)| v * w).sum::<f64>()
                } else {
                    let at = |i: usize| self.values[(row + (x + i as i64).clamp(0, self.width - 1)) as usize];
                    wx.iter().enumerate().map(|(i, w)| w * at(i)).sum::<f64>()
                };
        }
        sum
    }

    /// At a point whose whole numbers are the middles of pixels.
    pub fn bilinear(&self, x: f64, y: f64) -> f64 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        self.weighed(x0 as i64, y0 as i64, [1.0 - fx, fx], [1.0 - fy, fy])
    }

    fn cubic(&self, x: f64, y: f64) -> f64 {
        let (x0, y0) = (x.floor(), y.floor());
        let bend = |t: f64| {
            let far = |d: f64| ((d - 5.0) * d + 8.0) * d * -0.75 + 3.0;
            let near = |d: f64| (1.25 * d - 2.25) * d * d + 1.0;
            [far(t + 1.0), near(t), near(1.0 - t), far(2.0 - t)]
        };
        self.weighed(x0 as i64 - 1, y0 as i64 - 1, bend(x - x0), bend(y - y0))
    }
}

pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The least-squares polynomial of `N` coefficients, highest power first, through `points`.
pub(super) fn fit<const N: usize>(points: &[[f64; 2]]) -> Option<[f64; N]> {
    let mut m = [[0f64; N]; N];
    let mut v = [0f64; N];
    for &[x, y] in points {
        let row: [f64; N] = std::array::from_fn(|i| x.powi((N - 1 - i) as i32));
        for i in 0..N {
            for j in 0..N {
                m[i][j] += row[i] * row[j];
            }
            v[i] += row[i] * y;
        }
    }
    for col in 0..N {
        let pivot = (col..N).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        m.swap(col, pivot);
        v.swap(col, pivot);
        if m[col][col].abs() < 1e-12 {
            return None;
        }
        let (pivot, value) = (m[col], v[col]);
        for (row, right) in m.iter_mut().zip(&mut v).enumerate().filter(|(row, _)| *row != col).map(|(_, r)| r) {
            let k = row[col] / pivot[col];
            row.iter_mut().zip(&pivot).for_each(|(value, p)| *value -= k * p);
            *right -= k * value;
        }
    }
    Some(std::array::from_fn(|i| v[i] / m[i][i]))
}

/// One eye by Face Mesh, in the picture's pixels: `s` runs along its corners from their middle, `t` across them
/// towards the chin.
#[derive(Clone, Debug)]
pub(super) struct Shape {
    pub mid: [f64; 2],
    pub axis: [f64; 2],
    pub half: f64,
    pub iris: [f64; 2],
    pub radius: f64,
    upper: [f64; 3],
    lower: [f64; 3],
}

impl Shape {
    pub fn of(points: &[[f32; 3]], marks: &Landmarks) -> Option<Shape> {
        let at = |i: usize| [points[i][0] as f64, points[i][1] as f64];
        let (a, b) = (at(marks.corners[0]), at(marks.corners[1]));
        let half = (b[0] - a[0]).hypot(b[1] - a[1]) / 2.0;
        let centre = at(marks.iris);
        let radius = marks.ring.iter().map(|&i| (at(i)[0] - centre[0]).hypot(at(i)[1] - centre[1])).sum::<f64>() / 4.0;
        if half < 1.0 || radius < 0.5 || !half.is_finite() || !radius.is_finite() {
            return None;
        }
        let axis = [(b[0] - a[0]) / (2.0 * half), (b[1] - a[1]) / (2.0 * half)];
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let local = |p: [f64; 2]| {
            let q = [p[0] - mid[0], p[1] - mid[1]];
            [q[0] * axis[0] + q[1] * axis[1], -q[0] * axis[1] + q[1] * axis[0]]
        };
        let [upper, lower] = [0, 1].map(|k| fit(&marks.lids[k].map(|i| local(at(i)))));
        Some(Shape { mid, axis, half, iris: local(centre), radius, upper: upper?, lower: lower? })
    }

    /// The point `s`, `t` of the eye in the picture.
    pub fn place(&self, s: f64, t: f64) -> [f64; 2] {
        [self.mid[0] + s * self.axis[0] - t * self.axis[1], self.mid[1] + s * self.axis[1] + t * self.axis[0]]
    }
}

/// Face Mesh's iris in a crop has this radius in pixels, whatever its size in the picture.
const RADIUS: f64 = 20.0;
const HALF: [f64; 2] = [96.0, 60.0];
const WIDTH: usize = 192;
const HEIGHT: usize = 120;
/// A crop's greys are kept as whole numbers of this fraction.
const STEPS: f64 = 200.0;
const BLUR: f64 = 1.6;

/// One eye turned level, grey and softened: what the search for its iris needs of the picture.
#[derive(Clone, Debug)]
pub(super) struct Crop {
    grey: Vec<u16>,
    scale: f64,
    upper: [f64; 3],
    lower: [f64; 3],
    iris: [f64; 2],
    dark: f64,
    span: f64,
}

/// The value at the share `q` of `values` in order.
pub(super) fn quantile(values: &mut [f64], q: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let at = q * (values.len() - 1) as f64;
    let (i, part) = (at as usize, at.fract());
    values[i] + part * (values[(i + 1).min(values.len() - 1)] - values[i])
}

impl Crop {
    pub fn of(picture: Picture, eye: &Shape) -> Crop {
        const GREY: [f64; 3] = [0.4, 0.45, 0.15];
        let scale = RADIUS / eye.radius;
        let taps = (1.0 / scale).ceil().max(1.0) as usize;
        let grey = picture.grey(eye.mid, HALF[0].hypot(HALF[1]) / scale + 3.0, GREY);
        let mut raw = vec![0f64; WIDTH * HEIGHT];
        for (i, out) in raw.iter_mut().enumerate() {
            let (u, v) = ((i % WIDTH) as f64 + 0.5 - HALF[0], (i / WIDTH) as f64 + 0.5 - HALF[1]);
            *out = if taps == 1 {
                let [x, y] = eye.place(u / scale, v / scale);
                grey.cubic(x - 0.5, y - 0.5)
            } else {
                let mut sum = 0.0;
                for j in 0..taps * taps {
                    let part = |k: usize| (k as f64 + 0.5) / taps as f64 - 0.5;
                    let [x, y] = eye.place((u + part(j % taps)) / scale, (v + part(j / taps)) / scale);
                    sum += grey.bilinear(x - 0.5, y - 0.5);
                }
                sum / (taps * taps) as f64
            };
        }
        let soft = blurred(&raw);
        let lid = |c: [f64; 3]| [c[0] / scale, c[1], c[2] * scale];
        let (upper, lower) = (lid(eye.upper), lid(eye.lower));
        let half = eye.half * scale;
        let mut seen = Vec::with_capacity(75);
        for i in 0..25 {
            let x = -0.85 * half + 1.7 * half * i as f64 / 24.0;
            for f in [0.3, 0.5, 0.7] {
                let y = poly(&upper, x) * (1.0 - f) + poly(&lower, x) * f;
                let (px, py) =
                    ((x + HALF[0]).clamp(0.0, WIDTH as f64 - 1.0), (y + HALF[1]).clamp(0.0, HEIGHT as f64 - 1.0));
                seen.push(soft[py as usize * WIDTH + px as usize]);
            }
        }
        let (dark, bright) = (quantile(&mut seen, 0.12), quantile(&mut seen, 0.85));
        Crop {
            grey: soft.iter().map(|v| (v.clamp(0.0, 255.0) * STEPS).round() as u16).collect(),
            scale,
            upper,
            lower,
            iris: eye.iris.map(|v| v * scale),
            dark,
            span: (bright - dark).max(12.0),
        }
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        let x = (x + HALF[0] - 0.5).clamp(0.0, WIDTH as f64 - 1.001);
        let y = (y + HALF[1] - 0.5).clamp(0.0, HEIGHT as f64 - 1.001);
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f64, y - j as f64);
        let g = |k: usize| self.grey[j * WIDTH + i + k] as f64;
        ((g(0) * (1.0 - fx) + g(1) * fx) * (1.0 - fy) + (g(WIDTH) * (1.0 - fx) + g(WIDTH + 1) * fx) * fy) / STEPS
    }

    /// How well a circle parts dark from bright over the sides the lids leave open, less what is bright inside it.
    fn score(&self, cx: f64, cy: f64, r: f64, rim: &[(f64, f64)]) -> f64 {
        let mut total = 0.0;
        for side in [-1.0, 1.0] {
            let (mut sum, mut weight) = (0.0, 0.0);
            for &(cos, sin) in rim {
                let dx = side * cos;
                let (x, y) = (cx + r * 1.14 * dx, cy + r * 1.14 * sin);
                let open = ((y - poly(&self.upper, x)).min(poly(&self.lower, x) - y) / 4.0).clamp(0.0, 1.0);
                if open > 0.0 {
                    let step = (self.at(x, y) - self.at(cx + r * 0.86 * dx, cy + r * 0.86 * sin)) / self.span;
                    sum += open * step.clamp(-0.5, 1.0);
                    weight += open;
                }
            }
            total += sum / (weight + 3.0);
        }
        let (mut sum, mut count) = (0.0, 0.0);
        for (i, j) in
            (-3..=3).flat_map(|j: i32| (-3..=3).map(move |i: i32| (i, j))).filter(|(i, j)| i * i + j * j <= 10)
        {
            let (x, y) = (cx + i as f64 * r * 0.25, cy + j as f64 * r * 0.25);
            if y >= poly(&self.upper, x) + 2.0 && y <= poly(&self.lower, x) - 2.0 {
                sum += self.at(x, y);
                count += 1.0;
            }
        }
        let inside = if count > 0.0 { sum / count } else { 255.0 };
        total / 2.0 - 0.35 * (inside - self.dark).max(0.0) / self.span
    }

    /// The iris's centre in the eye, in the picture's pixels, and how clearly it shows, for a radius `factor` times
    /// Face Mesh's.
    pub fn locate(&self, factor: f64) -> ([f64; 2], f64) {
        let r = RADIUS * factor;
        let rim: Vec<(f64, f64)> =
            (-10..=10).map(|k| (k as f64 * 6.0).to_radians()).map(|a| (a.cos(), a.sin())).collect();
        let value = |x: f64, y: f64| {
            let (dx, dy) = ((x - self.iris[0]) / r, (y - self.iris[1]) / r);
            self.score(x, y, r, &rim) - 0.02 * dx * dx - 0.12 * dy * dy
        };
        let mut best = (f64::MIN, self.iris);
        for j in -5..=5 {
            for i in -9..=9 {
                let at = [self.iris[0] + 2.0 * i as f64, self.iris[1] + 2.0 * j as f64];
                let v = value(at[0], at[1]);
                if v > best.0 {
                    best = (v, at);
                }
            }
        }
        let near: Vec<([f64; 2], f64)> = (0..121)
            .map(|k| [best.1[0] + 0.5 * (k % 11 - 5) as f64, best.1[1] + 0.5 * (k / 11 - 5) as f64])
            .map(|at| (at, value(at[0], at[1])))
            .collect();
        let top = near.iter().map(|n| n.1).fold(f64::MIN, f64::max);
        let (mut sum, mut total) = ([0.0; 2], 0.0);
        for (at, v) in &near {
            let w = ((v - top) / 0.012).exp();
            sum = [sum[0] + w * at[0], sum[1] + w * at[1]];
            total += w;
        }
        (sum.map(|v| v / total / self.scale), top)
    }
}

fn blurred(raw: &[f64]) -> Vec<f64> {
    let weights: Vec<f64> = (-6..=6).map(|i: i32| (-((i * i) as f64) / (2.0 * BLUR * BLUR)).exp()).collect();
    let total: f64 = weights.iter().sum();
    let mirrored = |i: i64, n: usize| {
        let i = i.unsigned_abs() as usize;
        if i >= n { 2 * (n - 1) - i } else { i }
    };
    let mut across = vec![0f64; raw.len()];
    for (k, out) in across.iter_mut().enumerate() {
        let (x, row) = ((k % WIDTH) as i64, k / WIDTH * WIDTH);
        *out = weights.iter().enumerate().map(|(i, w)| w * raw[row + mirrored(x + i as i64 - 6, WIDTH)]).sum::<f64>()
            / total;
    }
    (0..raw.len())
        .map(|k| {
            let (x, y) = (k % WIDTH, (k / WIDTH) as i64);
            let sum: f64 = weights
                .iter()
                .enumerate()
                .map(|(i, w)| w * across[mirrored(y + i as i64 - 6, HEIGHT) * WIDTH + x])
                .sum();
            sum / total
        })
        .collect()
}

/// The white on one side of an iris.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct White {
    /// The mean colour of its brighter half.
    pub colour: [f64; 3],
    /// How wide it shows, in radii of the iris.
    pub wide: f64,
}

pub(super) const LUMA: [f64; 3] = [0.3, 0.6, 0.1];

/// The whites left and right of an iris at `iris` in the eye.
pub(super) fn whites(picture: Picture, eye: &Shape, iris: [f64; 2]) -> [White; 2] {
    let r = eye.radius * 0.95;
    [-1.0, 1.0].map(|side| {
        let mut seen: Vec<[f64; 3]> = Vec::new();
        for i in 0..12 {
            for j in 0..9 {
                let (d, a) = (1.18 + i as f64 * 0.05, (j as f64 - 4.0) * 0.16);
                let (s, t) = (iris[0] + side * r * d * a.cos(), iris[1] + r * d * a.sin());
                let shut = t < poly(&eye.upper, s) + 0.22 * r || t > poly(&eye.lower, s) - 0.16 * r;
                let [x, y] = eye.place(s, t);
                let outside = x < 0.0 || y < 0.0 || x >= picture.width as f64 || y >= picture.height as f64;
                if !shut && s.abs() <= 0.9 * eye.half && !outside {
                    seen.push(picture.at(x as i64, y as i64));
                }
            }
        }
        let mut colour = [0.0; 3];
        if seen.len() > 4 {
            seen.sort_by(|a, b| dot(*b, LUMA).total_cmp(&dot(*a, LUMA)));
            seen.truncate((seen.len() / 2).max(3));
            colour = [0, 1, 2].map(|c| seen.iter().map(|p| p[c]).sum::<f64>() / seen.len() as f64);
        }
        White { colour, wide: (eye.half - side * iris[0]) / r - 1.0 }
    })
}

/// How much of its own white a side shows, 0 to 1, for a white `wide`.
pub(super) fn own_white(wide: f64) -> f64 {
    smooth(1.1, 1.6, wide)
}
