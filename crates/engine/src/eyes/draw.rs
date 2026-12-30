//! Draws an eye with its iris moved. The iris goes as a whole; the white it uncovers is painted from the white on its
//! other side, with the light of the side it leaves. A look down is lifted with the upper lid, as the lid goes with
//! the eye.
use super::{IRIS_MM, poly, smoothstep};

/// An upright piece of a picture, its colours 0 to 255.
#[derive(Clone)]
pub(super) struct Patch {
    pub x0: i64,
    pub y0: i64,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 3]>,
}

/// Pixels that are worth another thread.
const SHARE: usize = 16_384;

impl Patch {
    /// This patch with the colours `draw` gives for its pixels, `None` leaving one as it is; a large one is drawn on
    /// several threads, as playback waits for it.
    fn drawn(&self, draw: impl Fn(usize) -> Option<[f32; 3]> + Sync) -> Patch {
        let mut out = self.clone();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let share = self.pixels.len().div_ceil(cores).max(SHARE);
        let fill = |first: usize, pixels: &mut [[f32; 3]]| {
            for (i, pixel) in pixels.iter_mut().enumerate() {
                if let Some(colour) = draw(first + i) {
                    *pixel = colour;
                }
            }
        };
        std::thread::scope(|scope| {
            let mut parts = out.pixels.chunks_mut(share).enumerate();
            let own = parts.next();
            for (k, pixels) in parts {
                let fill = &fill;
                scope.spawn(move || fill(k * share, pixels));
            }
            if let Some((_, pixels)) = own {
                fill(0, pixels);
            }
        });
        out
    }

    fn at(&self, x: i64, y: i64) -> [f32; 3] {
        let (x, y) = (x.clamp(0, self.width as i64 - 1) as usize, y.clamp(0, self.height as i64 - 1) as usize);
        self.pixels[y * self.width + x]
    }

    /// At a point of the picture, pixel centres at .5: Catmull-Rom kept within the four nearest pixels, so a dark iris
    /// on white gets no halo, or bilinear unless `sharp`.
    fn sample(&self, [x, y]: [f32; 2], sharp: bool) -> [f32; 3] {
        let (x, y) = (x - 0.5 - self.x0 as f32, y - 0.5 - self.y0 as f32);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let near = [self.at(x0, y0), self.at(x0 + 1, y0), self.at(x0, y0 + 1), self.at(x0 + 1, y0 + 1)];
        if !sharp {
            return std::array::from_fn(|c| {
                (near[0][c] * (1.0 - fx) + near[1][c] * fx) * (1.0 - fy)
                    + (near[2][c] * (1.0 - fx) + near[3][c] * fx) * fy
            });
        }
        let weights = |t: f32| {
            let (t2, t3) = (t * t, t * t * t);
            [
                (-t3 + 2.0 * t2 - t) / 2.0,
                (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0,
                (-3.0 * t3 + 4.0 * t2 + t) / 2.0,
                (t3 - t2) / 2.0,
            ]
        };
        let (wx, wy) = (weights(fx), weights(fy));
        let mut sum = [0.0; 3];
        for (j, wy) in wy.iter().enumerate() {
            for (i, wx) in wx.iter().enumerate() {
                let p = self.at(x0 - 1 + i as i64, y0 - 1 + j as i64);
                for c in 0..3 {
                    sum[c] += p[c] * wx * wy;
                }
            }
        }
        std::array::from_fn(|c| {
            let (lo, hi) = near.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[c]), hi.max(p[c])));
            sum[c].clamp(lo, hi)
        })
    }
}

/// An eye as it is drawn, in the picture's pixels: `s` along its corners from their middle, `t` across them towards
/// the chin.
pub(super) struct Eye {
    mid: [f32; 2],
    axis: [f32; 2],
    half: f32,
    upper: [f32; 5],
    lower: [f32; 5],
    radius: f32,
    iris: [f32; 2],
    white: [f32; 3],
    clean: f32,
}

fn luma(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.6 * c[1] + 0.1 * c[2]
}

impl Eye {
    /// `None` for an eye too small to move anything in, as in a tile.
    pub fn of(eye: &super::Eye, width: f32) -> Option<Eye> {
        let [a, b] = eye.corners.map(|c| c.map(|v| v * width));
        let half = (b[0] - a[0]).hypot(b[1] - a[1]) / 2.0;
        let radius = eye.radius * width;
        if !half.is_finite() || !radius.is_finite() || half < 4.0 || radius < 1.0 || radius > 2.0 * half {
            return None;
        }
        let lid = |c: [f32; 5]| std::array::from_fn(|i| c[i] * half.powi(i as i32 - 3));
        Some(Eye {
            mid: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            axis: [(b[0] - a[0]) / (2.0 * half), (b[1] - a[1]) / (2.0 * half)],
            half,
            upper: lid(eye.upper),
            lower: lid(eye.lower),
            radius,
            iris: eye.iris.map(|mm| mm * 2.0 * radius / IRIS_MM),
            white: eye.white,
            clean: eye.clean,
        })
    }

    /// Pixels in a millimetre of this eye.
    pub fn millimetre(&self) -> f32 {
        2.0 * self.radius / IRIS_MM
    }

    /// The box of the picture that drawing this eye reads, lifted by `up` pixels: left, top, right, bottom.
    pub fn reach(&self, up: f32) -> [f32; 4] {
        let by = 1.5 * self.half + up + 8.0;
        [self.mid[0] - by, self.mid[1] - by, self.mid[0] + by, self.mid[1] + by]
    }

    fn place(&self, s: f32, t: f32) -> [f32; 2] {
        [self.mid[0] + s * self.axis[0] - t * self.axis[1], self.mid[1] + s * self.axis[1] + t * self.axis[0]]
    }

    fn local(&self, patch: &Patch, i: usize) -> (f32, f32) {
        let x = (patch.x0 + (i % patch.width) as i64) as f32 + 0.5 - self.mid[0];
        let y = (patch.y0 + (i / patch.width) as i64) as f32 + 0.5 - self.mid[1];
        (x * self.axis[0] + y * self.axis[1], -x * self.axis[1] + y * self.axis[0])
    }

    /// The picture at `s`, `t`, never from outside the lids, so no lash is pulled into the eye.
    fn take(&self, patch: &Patch, s: f32, t: f32, margin: f32) -> [f32; 3] {
        let s = s.clamp(-self.half + margin, self.half - margin);
        let (a, b) = (poly(&self.upper, s) + margin, poly(&self.lower, s) - margin);
        let t = if a < b { t.clamp(a, b) } else { (a + b) / 2.0 };
        let sharp = s.abs() < self.half - 2.5 && t > a + 1.75 && t < b - 1.75;
        patch.sample(self.place(s, t), sharp)
    }

    /// The mean colour of the white beside the iris on the side `way`, from `from` radii of its middle on in steps of
    /// `step`; `None` where none shows.
    fn beside(&self, patch: &Patch, way: f32, from: f32, step: f32, steps: usize, margin: f32) -> Option<[f32; 3]> {
        let (mut sum, mut count) = ([0.0; 3], 0.0);
        for i in 0..steps {
            let s = self.iris[0] + way * self.radius * (from + step * i as f32);
            if s.abs() > 0.85 * self.half {
                continue;
            }
            for j in 0..5 {
                let f = 0.35 + 0.08 * j as f32;
                let c = self.take(patch, s, poly(&self.upper, s) * (1.0 - f) + poly(&self.lower, s) * f, margin);
                sum = std::array::from_fn(|k| sum[k] + c[k]);
                count += 1.0;
            }
        }
        (count > 0.0).then(|| sum.map(|v| v / count))
    }

    /// `patch` with the iris moved by `dx` pixels along the eye.
    pub fn turned(&self, patch: &Patch, dx: f32) -> Patch {
        let (r, half, [ix, iy]) = (self.radius, self.half, self.iris);
        let way = if dx > 0.0 { 1.0 } else { -1.0 };
        let (soft, margin) = ((0.1 * r).max(0.6), (0.05 * r).max(0.75));
        let Some(pale) = self.beside(patch, way, 1.22, 0.06, 7, margin) else { return patch.clone() };
        let own = self.beside(patch, -way, 1.18, 0.07, 5, margin);
        let clean = if own.is_some() { self.clean } else { 0.0 };
        let own = own.unwrap_or_default();
        // The corner's skin colours the white beside it a little.
        let s = (ix - way * 1.7 * r).clamp(-0.8 * half, 0.8 * half);
        let skin = patch.sample(self.place(s, poly(&self.lower, s) + 0.3 * half), false);
        let (tone, top) = (luma(skin).max(1.0), luma(pale).max(1.0));
        let warm: [f32; 3] = std::array::from_fn(|c| 1.0 + 0.3 * (skin[c] / tone / (pale[c] / top).max(0.2) - 1.0));
        let some = (dx.abs() / ((0.12 + 0.26 * (1.0 - clean)) * r)).min(1.0);
        let low = luma(self.take(patch, ix + way * 0.55 * r, iy, margin)).min(0.7 * top);
        let far = 1.18 * r + 2.0 * soft;
        patch.drawn(|i| {
            let (s, t) = self.local(patch, i);
            if s.abs() > half + 1.0 {
                return None;
            }
            let (new, old) = ((s - ix - dx).hypot(t - iy), (s - ix).hypot(t - iy));
            if new > far && old > far {
                return None;
            }
            let (u, l) = (poly(&self.upper, s), poly(&self.lower, s));
            let inside = smoothstep((-0.6, 0.6 + 0.04 * r), (t - u).min(l - t).min(half - s.abs()));
            if inside <= 0.0 {
                return None;
            }
            // On the side the iris leaves: painted from the other side of the iris, mirrored about it, as far between
            // the lids as here, with this side's own light. A side that shows plenty of its own white gets a plain one.
            let behind = (s - ix - dx) * way < 0.0;
            let away = (s - ix - dx).abs();
            let under = if behind {
                let from = (ix + way * away.max(1.2 * r)).clamp(-0.8 * half, 0.8 * half);
                let (u2, l2) = (poly(&self.upper, from), poly(&self.lower, from));
                let f = (t - u) / (l - u).max(1.0);
                let c = self.take(patch, from, u2 + f * (l2 - u2), margin);
                let dim = 1.0 - 0.42 * smoothstep((0.5 * half, 0.95 * half), s.abs());
                let shade =
                    (1.0 - 0.38 * (1.0 - smoothstep((0.0, 0.34), f))) * (1.0 - 0.1 * smoothstep((0.75, 1.0), f));
                let brighter = if f > 0.15 { (0.72 * shade * top / luma(c).max(1e-3)).max(1.0) } else { 1.0 };
                std::array::from_fn(|k| {
                    (c[k] * brighter).min(1.25 * pale[k]) * (1.0 - clean) * self.white[k] * dim * warm[k]
                        + clean * own[k] * shade
                })
            } else {
                self.take(patch, s, t, margin)
            };
            let gone =
                some * (1.0 - smoothstep(((1.12 - 0.08 * clean) * r, 1.12 * r + (3.0 - 2.0 * clean) * soft), old));
            let here = self.take(patch, s, t, 0.1);
            let base: [f32; 3] = std::array::from_fn(|c| here[c] + gone * (under[c] - here[c]));
            // The iris with its own soft rim; a rim the corner hid is the mirrored near one.
            let mut iris = self.take(patch, s - dx, t, margin);
            let hidden = if behind { (1.0 - clean) * smoothstep((0.55 * r, 0.95 * r), away) } else { 0.0 };
            if hidden > 0.0 {
                let mirror = self.take(patch, ix + way * away, t, margin);
                let g = if new > 0.8 * r { ((luma(mirror) - low) / (top - low)).clamp(0.0, 1.2) } else { 0.0 };
                for c in 0..3 {
                    let rim = mirror[c] + g * pale[c] * (self.white[c] - 1.0);
                    let rim = rim + g.min(1.0) * (1.0 - some) * (base[c] - rim);
                    iris[c] += hidden * (rim - iris[c]);
                }
            }
            let a = 1.0 - smoothstep((1.06 * r, 1.06 * r + 1.6 * soft), new);
            let was = patch.pixels[i];
            Some(std::array::from_fn(|c| was[c] * (1.0 - inside) + (base[c] * (1.0 - a) + iris[c] * a) * inside))
        })
    }

    /// `patch` with the iris and the upper lid moved up together by `dy` pixels: the skin above gives way up to the
    /// brow, and the lower lid follows a little.
    pub fn lifted(&self, patch: &Patch, dy: f32) -> Patch {
        let (r, half, iy) = (self.radius, self.half, self.iris[1]);
        patch.drawn(|i| {
            let (s, t) = self.local(patch, i);
            let bend = 1.0 - (s / (1.12 * half)).powi(2);
            if bend <= 0.0 {
                return None;
            }
            let full = dy * bend.powf(1.2);
            let c = s.clamp(-half, half);
            let (u, l) = (poly(&self.upper, c), poly(&self.lower, c));
            let mut d = full;
            for _ in 0..5 {
                let q = t + d;
                let v = if q < u {
                    1.0 - smoothstep((0.0, 1.15 * half), u - q)
                } else {
                    1.0 - 0.7 * smoothstep((iy + 0.1 * r, l.max(iy + 0.6 * r)), q)
                };
                d = full * v * (1.0 - smoothstep((0.0, 0.45 * half), q - l));
            }
            (d >= 0.02).then(|| patch.sample(self.place(s, t + d), true))
        })
    }
}
