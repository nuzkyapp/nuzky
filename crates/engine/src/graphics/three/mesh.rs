//! The bodies of a 3D scene as triangles: outlines pushed out with a rounded bevel, profiles turned about an axis,
//! tubes along a line and surfaces from a formula.

use std::sync::atomic::{AtomicU64, Ordering};

use kurbo::{BezPath, PathEl};

pub type P2 = [f32; 2];
pub type P3 = [f32; 3];

/// Which part of a body a vertex belongs to: the face a picture goes on, the edge around it, the back.
pub const FACE: f32 = 0.0;
pub const SIDE: f32 = 1.0;
pub const BACK: f32 = 2.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: P3,
    pub normal: P3,
    pub uv: P2,
    pub part: f32,
}

#[derive(Debug)]
pub struct Mesh {
    pub id: u64,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// The box around it: its low and high corners.
    pub bounds: [P3; 2],
    /// Made for one frame, so nothing keeps it for the next.
    pub fleeting: bool,
}

/// The most vertices one body may have.
pub const MAX_VERTICES: usize = 200_000;

static NEXT: AtomicU64 = AtomicU64::new(1);

impl Mesh {
    fn new(vertices: Vec<Vertex>, indices: Vec<u32>) -> Mesh {
        let mut bounds = [[f32::MAX; 3], [f32::MIN; 3]];
        for v in &vertices {
            bounds = [least(bounds[0], v.pos), most(bounds[1], v.pos)];
        }
        if vertices.is_empty() {
            bounds = [[0.0; 3]; 2];
        }
        Mesh { id: NEXT.fetch_add(1, Ordering::Relaxed), vertices, indices, bounds, fleeting: false }
    }

    pub fn bytes(&self) -> usize {
        self.vertices.len() * std::mem::size_of::<Vertex>() + self.indices.len() * 4
    }
}

pub fn least(a: P3, b: P3) -> P3 {
    std::array::from_fn(|k| a[k].min(b[k]))
}

pub fn most(a: P3, b: P3) -> P3 {
    std::array::from_fn(|k| a[k].max(b[k]))
}

pub fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn mul(a: P3, k: f32) -> P3 {
    a.map(|v| v * k)
}

pub fn dot(a: P3, b: P3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn length(a: P3) -> f32 {
    dot(a, a).sqrt()
}

pub fn unit(a: P3) -> P3 {
    let l = length(a);
    if l > 1e-9 { mul(a, 1.0 / l) } else { [0.0, 0.0, 1.0] }
}

/// A closed outline without a repeated last point.
pub type Contour = Vec<P2>;

/// The outlines of `path` as straight pieces, `tolerance` off its curves at most. `flip` turns y up.
pub fn contours(path: &BezPath, tolerance: f64, flip: bool) -> Vec<Contour> {
    let mut out: Vec<Contour> = Vec::new();
    let mut now: Contour = Vec::new();
    let point = |p: kurbo::Point| [p.x as f32, if flip { -p.y } else { p.y } as f32];
    kurbo::flatten(path.elements().iter().copied(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            out.push(std::mem::take(&mut now));
            now.push(point(p));
        }
        PathEl::LineTo(p) => now.push(point(p)),
        PathEl::ClosePath => {}
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    out.push(now);
    out.into_iter().filter_map(cleaned).collect()
}

/// Without points on top of each other and spikes that turn straight back; `None` when nothing is left inside.
fn cleaned(contour: Contour) -> Option<Contour> {
    let size = contour.iter().fold(0.0f32, |m, p| m.max(p[0].abs()).max(p[1].abs())).max(1e-6);
    let near = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]) < size * 1e-5;
    let mut out: Contour = Vec::with_capacity(contour.len());
    for p in contour {
        if out.last().is_none_or(|last| !near(*last, p)) {
            out.push(p);
        }
    }
    while out.len() > 1 && near(out[0], out[out.len() - 1]) {
        out.pop();
    }
    (out.len() >= 3 && area(&out).abs() > size * size * 1e-8).then_some(out)
}

pub fn area(c: &[P2]) -> f32 {
    (0..c.len())
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        / 2.0
}

/// Each solid outline, anticlockwise, with the holes in it, clockwise. Outlines over each other become one and one
/// that crosses itself comes apart at the crossing, as a font's strokes do.
pub fn shapes(contours: Vec<Contour>) -> Vec<Vec<Contour>> {
    use i_overlay::{core::fill_rule::FillRule, float::simplify::SimplifyShape};
    contours
        .simplify_shape(FillRule::NonZero)
        .into_iter()
        .filter_map(|shape| {
            let mut rings = shape.into_iter().enumerate().filter_map(|(k, c)| {
                let mut c = cleaned(c)?;
                if (area(&c) > 0.0) != (k == 0) {
                    c.reverse();
                }
                Some((k, c))
            });
            let outer = rings.next().filter(|(k, _)| *k == 0)?.1;
            Some(std::iter::once(outer).chain(rings.map(|(_, c)| c)).collect())
        })
        .collect()
}

fn triangulate(rings: &[Vec<P2>]) -> Vec<u32> {
    let mut holes = Vec::new();
    let mut count = 0;
    for ring in rings {
        if count > 0 {
            holes.push(count as u32);
        }
        count += ring.len();
    }
    let mut out = Vec::new();
    earcut::Earcut::new().earcut(rings.iter().flatten().copied(), &holes, &mut out);
    out
}

/// An outline's point as the bevel moves it: where, which way moving out by one takes it, and its normal.
#[derive(Clone, Copy)]
struct Rim {
    at: P2,
    out: P2,
    normal: P2,
}

/// The points of a ring, doubled at corners sharper than `CREASE` so both edges there stay flat.
fn rims(c: &[P2]) -> Vec<[Rim; 2]> {
    const CREASE: f32 = 0.80;
    let n = c.len();
    let normal = |i: usize| {
        let (a, b) = (c[i % n], c[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy).max(1e-12);
        [dy / l, -dx / l]
    };
    let corner = |i: usize| {
        let (before, after) = (normal(i + n - 1), normal(i));
        let along = before[0] * after[0] + before[1] * after[1];
        let sum = [before[0] + after[0], before[1] + after[1]];
        let l = sum[0].hypot(sum[1]);
        let mid = if l > 1e-6 { [sum[0] / l, sum[1] / l] } else { after };
        // A sharp point goes out at most twice as far as its edges, so a bevel makes no spikes.
        let reach = (1.0 / ((1.0 + along) / 2.0).max(1e-6).sqrt()).min(2.0);
        let out = [mid[0] * reach, mid[1] * reach];
        let smooth = along > CREASE;
        (out, if smooth { mid } else { before }, if smooth { mid } else { after })
    };
    (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            let ((out0, _, leave), (out1, arrive, _)) = (corner(i), corner(j));
            [Rim { at: c[i], out: out0, normal: leave }, Rim { at: c[j], out: out1, normal: arrive }]
        })
        .collect()
}

/// `shapes` pushed out to `depth` about z 0 with their edges rounded by `bevel`.
pub fn extrude(shapes: &[Vec<Contour>], depth: f32, bevel: f32, steps: usize) -> Mesh {
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    for p in shapes.iter().flatten().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let uv = |p: P2| [(p[0] - lo[0]) / (hi[0] - lo[0]).max(1e-6), (hi[1] - p[1]) / (hi[1] - lo[1]).max(1e-6)];
    let depth = depth.max(1e-3);
    let bevel = bevel.clamp(0.0, depth / 2.0);
    let steps = if bevel > 0.0 { steps.max(1) } else { 0 };
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for shape in shapes {
        let edges: Vec<Vec<[Rim; 2]>> = shape.iter().map(|c| rims(c)).collect();
        let moved = |rim: &Rim, by: f32| [rim.at[0] + rim.out[0] * by, rim.at[1] + rim.out[1] * by];
        let cap: Vec<Vec<P2>> =
            edges.iter().map(|ring| ring.iter().map(|e| moved(&e[0], -bevel / 2.0)).collect()).collect();
        let triangles = triangulate(&cap);
        for (z, facing, part) in [(depth / 2.0, 1.0, FACE), (-depth / 2.0, -1.0, BACK)] {
            let base = vertices.len() as u32;
            vertices.extend(cap.iter().flatten().map(|&p| Vertex {
                pos: [p[0], p[1], z],
                normal: [0.0, 0.0, facing],
                uv: uv(p),
                part,
            }));
            indices.extend(triangles.iter().map(|i| base + i));
        }
        // From the front face over its bevel, down the side and over the back's bevel.
        let quarter = |j: usize| (j as f32 / steps.max(1) as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
        let mut rows: Vec<(f32, f32, f32, f32)> = Vec::new();
        for j in 0..=steps {
            let (sin, cos) = quarter(j);
            rows.push((bevel * sin - bevel / 2.0, depth / 2.0 - bevel + bevel * cos, sin, cos));
        }
        for j in (0..=steps).rev() {
            let (sin, cos) = quarter(j);
            rows.push((bevel * sin - bevel / 2.0, -(depth / 2.0 - bevel + bevel * cos), sin, -cos));
        }
        if steps == 0 {
            rows = vec![(0.0, depth / 2.0, 1.0, 0.0), (0.0, -depth / 2.0, 1.0, 0.0)];
        }
        for edge in edges.iter().flatten() {
            let base = vertices.len() as u32;
            for &(out, z, flat, facing) in &rows {
                for rim in edge {
                    let p = moved(rim, out);
                    vertices.push(Vertex {
                        pos: [p[0], p[1], z],
                        normal: [rim.normal[0] * flat, rim.normal[1] * flat, facing],
                        uv: uv(p),
                        part: SIDE,
                    });
                }
            }
            for row in 0..rows.len() as u32 - 1 {
                let k = base + row * 2;
                indices.extend([k, k + 2, k + 1, k + 1, k + 2, k + 3]);
            }
        }
        if vertices.len() > MAX_VERTICES {
            break;
        }
    }
    Mesh::new(vertices, indices)
}

/// A rectangle about 0 with rounded corners, anticlockwise.
pub fn rounded(w: f32, h: f32, radius: f32) -> Contour {
    let r = radius.clamp(0.0, w.min(h) / 2.0);
    if r < 1e-4 {
        return vec![[-w / 2.0, -h / 2.0], [w / 2.0, -h / 2.0], [w / 2.0, h / 2.0], [-w / 2.0, h / 2.0]];
    }
    let steps = 12;
    let mut out = Vec::new();
    for (quarter, (cx, cy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        let centre = [cx * (w / 2.0 - r), cy * (h / 2.0 - r)];
        for k in 0..=steps {
            let a = (quarter as f32 + k as f32 / steps as f32) * std::f32::consts::FRAC_PI_2;
            out.push([centre[0] + r * a.cos(), centre[1] + r * a.sin()]);
        }
    }
    cleaned(out).unwrap_or_default()
}

/// A flat rectangle facing z.
pub fn plane(w: f32, h: f32) -> Mesh {
    let corner = |x: f32, y: f32| Vertex {
        pos: [x * w, y * h, 0.0],
        normal: [0.0, 0.0, 1.0],
        uv: [x + 0.5, 0.5 - y],
        part: FACE,
    };
    Mesh::new(vec![corner(-0.5, -0.5), corner(0.5, -0.5), corner(0.5, 0.5), corner(-0.5, 0.5)], vec![0, 1, 2, 0, 2, 3])
}

/// A grid of `cols` by `rows` cells over a surface of (u, v) in 0..1.
fn grid(cols: usize, rows: usize, part: f32, at: impl Fn(f32, f32) -> P3) -> Mesh {
    let mut points = Vec::with_capacity((cols + 1) * (rows + 1));
    for y in 0..=rows {
        for x in 0..=cols {
            points.push(at(x as f32 / cols as f32, y as f32 / rows as f32));
        }
    }
    let index = |x: usize, y: usize| y * (cols + 1) + x;
    // A surface that closes on itself takes its normal across the seam.
    let far = |a: P3, b: P3| length(sub(a, b)) > 1e-4;
    let joined_u = (0..=rows).all(|y| !far(points[index(0, y)], points[index(cols, y)]));
    let joined_v = (0..=cols).all(|x| !far(points[index(x, 0)], points[index(x, rows)]));
    let step = |k: usize, by: isize, count: usize, joined: bool| -> usize {
        let to = k as isize + by;
        if joined { to.rem_euclid(count as isize) as usize } else { to.clamp(0, count as isize) as usize }
    };
    let mut vertices = Vec::with_capacity(points.len());
    for y in 0..=rows {
        for x in 0..=cols {
            let across =
                sub(points[index(step(x, 1, cols, joined_u), y)], points[index(step(x, -1, cols, joined_u), y)]);
            let along =
                sub(points[index(x, step(y, 1, rows, joined_v))], points[index(x, step(y, -1, rows, joined_v))]);
            let mut normal = cross(across, along);
            if length(normal) < 1e-9 {
                // At a pole all of a row is one point: the normals of the next row meet there.
                let next = if y * 2 < rows { (y + 1).min(rows) } else { y.saturating_sub(1) };
                let mut sum = [0.0; 3];
                for k in 0..cols {
                    let a = sub(points[index(k + 1, next)], points[index(k, next)]);
                    let b = sub(points[index(k, next)], points[index(k, y)]);
                    let n = if next > y { cross(a, b) } else { cross(b, a) };
                    sum = add(sum, n);
                }
                normal = sum;
            }
            vertices.push(Vertex {
                pos: points[index(x, y)],
                normal: unit(normal),
                uv: [x as f32 / cols as f32, y as f32 / rows as f32],
                part,
            });
        }
    }
    let mut indices = Vec::with_capacity(cols * rows * 6);
    for y in 0..rows {
        for x in 0..cols {
            let [a, b, c, d] = [index(x, y), index(x + 1, y), index(x, y + 1), index(x + 1, y + 1)].map(|i| i as u32);
            indices.extend([a, b, c, b, d, c]);
        }
    }
    Mesh::new(vertices, indices)
}

/// A surface from a formula, seen from both sides.
pub fn surface(cols: usize, rows: usize, at: impl Fn(f32, f32) -> P3) -> Mesh {
    grid(cols, rows, FACE, at)
}

pub fn torus(radius: f32, tube: f32) -> Mesh {
    use std::f32::consts::TAU;
    grid(96, 32, SIDE, |u, v| {
        let ((sa, ca), (sb, cb)) = ((u * TAU).sin_cos(), (v * TAU).sin_cos());
        let r = radius + tube * cb;
        [r * ca, r * sa, tube * sb]
    })
}

/// `profile`, points of radius and height from top to bottom, turned about the y axis. Corners sharper than about
/// 35° stay sharp.
pub fn lathe(profile: &[P2], around: usize) -> Mesh {
    let mut rows: Vec<(P2, P2)> = Vec::new();
    let normal = |i: usize| {
        let (a, b) = (profile[i], profile[i + 1]);
        let (dr, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dr.hypot(dy).max(1e-9);
        [-dy / l, dr / l]
    };
    let segments = profile.len().saturating_sub(1);
    let mut breaks = Vec::new();
    for i in 0..segments {
        let n = normal(i);
        let joined = |other: P2| {
            let sum = [n[0] + other[0], n[1] + other[1]];
            let l = sum[0].hypot(sum[1]).max(1e-9);
            (n[0] * other[0] + n[1] * other[1] > 0.82).then_some([sum[0] / l, sum[1] / l])
        };
        let start = if i > 0 { joined(normal(i - 1)) } else { None };
        let end = if i + 1 < segments { joined(normal(i + 1)) } else { None };
        if start.is_none() || i == 0 {
            breaks.push(rows.len());
            rows.push((profile[i], start.unwrap_or(n)));
        }
        rows.push((profile[i + 1], end.unwrap_or(n)));
    }
    let height = profile.iter().map(|p| p[1]);
    let (low, high) = (height.clone().fold(f32::MAX, f32::min), height.fold(f32::MIN, f32::max));
    let widest = profile.iter().map(|p| p[0]).fold(1e-6f32, f32::max);
    let mut vertices = Vec::new();
    for (p, n) in &rows {
        for k in 0..=around {
            let u = k as f32 / around as f32;
            let (sin, cos) = (u * std::f32::consts::TAU).sin_cos();
            // A flat end takes a picture as a disc; the rest wraps it around.
            let cap = n[1].abs() > 0.99;
            let uv = if cap {
                [0.5 + p[0] / widest * cos / 2.0, 0.5 + p[0] / widest * sin / 2.0 * n[1].signum()]
            } else {
                [u, (high - p[1]) / (high - low).max(1e-6)]
            };
            vertices.push(Vertex {
                pos: [p[0] * cos, p[1], p[0] * sin],
                normal: [n[0] * cos, n[1], n[0] * sin],
                uv,
                part: if cap { if n[1] > 0.0 { FACE } else { BACK } } else { SIDE },
            });
        }
    }
    let mut indices = Vec::new();
    let wide = around as u32 + 1;
    for row in 0..rows.len().saturating_sub(1) {
        if breaks.contains(&(row + 1)) {
            continue;
        }
        for k in 0..around as u32 {
            let a = row as u32 * wide + k;
            indices.extend([a, a + 1, a + wide, a + 1, a + wide + 1, a + wide]);
        }
    }
    Mesh::new(vertices, indices)
}

/// The profile of a cylinder or cone about y 0, its edges rounded by `bevel`.
pub fn cylinder(top: f32, bottom: f32, height: f32, bevel: f32) -> Vec<P2> {
    let b = bevel.min(height / 2.0).max(0.0);
    let half = height / 2.0;
    let mut out = vec![[0.0, half]];
    let mut round = |radius: f32, y: f32, down: bool| {
        let b = b.min(radius);
        if b < 1e-4 {
            out.push([radius, y]);
            return;
        }
        for k in 0..=4 {
            let (sin, cos) = (k as f32 / 4.0 * std::f32::consts::FRAC_PI_2).sin_cos();
            out.push(if down {
                [radius - b + b * cos, y + b - b * sin]
            } else {
                [radius - b + b * sin, y - b + b * cos]
            });
        }
    };
    round(top, half, false);
    round(bottom, -half, true);
    out.push([0.0, -half]);
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-5);
    out
}

/// How many sides a round body of `radius` is made of: enough to look round, few enough to repeat by the hundred.
pub fn around(radius: f32) -> usize {
    ((radius * 96.0) as usize).clamp(20, 128).next_multiple_of(4)
}

/// The profile of a ball, or of a capsule when `height` is more than its diameter.
pub fn capsule(radius: f32, height: f32) -> Vec<P2> {
    let straight = (height / 2.0 - radius).max(0.0);
    let steps = around(radius) / 4;
    let mut out = Vec::new();
    for (sign, range) in [(1.0, 0..=steps), (-1.0, 0..=steps)] {
        for k in range {
            let a = k as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
            let (sin, cos) = if sign > 0.0 { a.sin_cos() } else { (std::f32::consts::FRAC_PI_2 + a).sin_cos() };
            out.push([radius * sin, straight * sign + radius * cos]);
        }
    }
    out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-5);
    out
}

/// A round tube through `points`, smooth between them, with round ends.
pub fn tube(points: &[P3], radius: f32, closed: bool) -> Mesh {
    let n = points.len();
    let at = |k: isize| {
        if closed { points[k.rem_euclid(n as isize) as usize] } else { points[k.clamp(0, n as isize - 1) as usize] }
    };
    let pieces = if closed { n } else { n - 1 };
    let each = (512 / pieces.max(1)).clamp(1, 24);
    let mut line = Vec::new();
    for piece in 0..pieces as isize {
        let [a, b, c, d] = [at(piece - 1), at(piece), at(piece + 1), at(piece + 2)];
        for k in 0..each {
            let t = k as f32 / each as f32;
            line.push([0, 1, 2].map(|x| {
                0.5 * (2.0 * b[x]
                    + (c[x] - a[x]) * t
                    + (2.0 * a[x] - 5.0 * b[x] + 4.0 * c[x] - d[x]) * t * t
                    + (3.0 * b[x] - a[x] - 3.0 * c[x] + d[x]) * t * t * t)
            }));
        }
    }
    line.push(at(pieces as isize));
    let count = line.len();
    let direction = |k: usize| unit(sub(line[(k + 1).min(count - 1)], line[k.saturating_sub(1)]));
    let around = 20;
    // A frame carried along the line without twisting.
    let first = direction(0);
    let mut side = unit(cross(first, if first[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
    let mut rows: Vec<(P3, P3, P3, P3, f32, f32)> = Vec::new();
    for (k, p) in line.iter().enumerate() {
        let d = direction(k);
        side = unit(sub(side, mul(d, dot(side, d))));
        let up = cross(d, side);
        if k == 0 && !closed {
            for j in 0..6 {
                let (sin, cos) = (j as f32 / 6.0 * std::f32::consts::FRAC_PI_2).sin_cos();
                rows.push((sub(*p, mul(d, radius * cos)), side, up, mul(d, -1.0), radius * sin, cos));
            }
        }
        rows.push((*p, side, up, d, radius, 0.0));
        if k + 1 == count && !closed {
            for j in (0..6).rev() {
                let (sin, cos) = (j as f32 / 6.0 * std::f32::consts::FRAC_PI_2).sin_cos();
                rows.push((add(*p, mul(d, radius * cos)), side, up, d, radius * sin, cos));
            }
        }
    }
    let mut vertices = Vec::new();
    let total = rows.len();
    for (k, (p, side, up, d, r, along)) in rows.iter().enumerate() {
        for a in 0..=around {
            let (sin, cos) = (a as f32 / around as f32 * std::f32::consts::TAU).sin_cos();
            let out = add(mul(*side, cos), mul(*up, sin));
            let normal = unit(add(mul(out, (1.0 - along * along).max(0.0).sqrt()), mul(*d, *along)));
            vertices.push(Vertex {
                pos: add(*p, mul(out, *r)),
                normal,
                uv: [k as f32 / total as f32, a as f32 / around as f32],
                part: SIDE,
            });
        }
    }
    let wide = around as u32 + 1;
    let mut indices = Vec::new();
    for row in 0..total as u32 - 1 {
        for a in 0..around as u32 {
            let k = row * wide + a;
            indices.extend([k, k + 1, k + wide, k + 1, k + wide + 1, k + wide]);
        }
    }
    Mesh::new(vertices, indices)
}

/// A wall `size` wide and high about 0 in `rows` of about `columns` pieces, `gap` apart, no two rows alike: the middle
/// of each piece, and its width and height.
pub fn tiles(size: P2, rows: usize, columns: usize, gap: f32, uneven: f32) -> Vec<(P3, P2)> {
    let rnd = |a: usize, b: usize| super::expr::hash(a as f64, b as f64, 17.0) as f32;
    let high = ((size[1] - gap * (rows as f32 - 1.0)) / rows as f32).max(0.01);
    let mut out = Vec::new();
    for row in 0..rows {
        let count = (columns as f32 + (rnd(row, 999) - 0.5) * 2.0 * uneven).round().max(1.0) as usize;
        let shares: Vec<f32> = (0..count).map(|k| 1.0 + (rnd(row, k) - 0.5) * 1.5 * uneven).collect();
        let room = (size[0] - gap * (count as f32 - 1.0)).max(0.01) / shares.iter().sum::<f32>();
        let mut x = -size[0] / 2.0;
        for share in shares {
            let wide = share * room;
            out.push(([x + wide / 2.0, size[1] / 2.0 - high / 2.0 - row as f32 * (high + gap), 0.0], [wide, high]));
            x += wide + gap;
        }
    }
    out
}

/// `count` points spread evenly over the inside of `shapes`, the same every time.
pub fn scatter(shapes: &[Vec<Contour>], count: usize) -> Vec<P3> {
    let mut triangles: Vec<[P2; 3]> = Vec::new();
    for shape in shapes {
        let points: Vec<P2> = shape.iter().flatten().copied().collect();
        triangles.extend(triangulate(shape).as_chunks::<3>().0.iter().map(|t| t.map(|i| points[i as usize])));
    }
    let mut upto = Vec::with_capacity(triangles.len());
    let mut total = 0.0f64;
    for t in &triangles {
        total += area(t).abs() as f64;
        upto.push(total);
    }
    if total <= 0.0 {
        return vec![[0.0; 3]; count];
    }
    (0..count)
        .map(|k| {
            let share = (k as f64 + 0.5) / count as f64 * total;
            let t = triangles[upto.partition_point(|&u| u < share).min(triangles.len() - 1)];
            let (mut a, mut b) =
                ((k as f64 * 0.754_877_666_2).fract() as f32, (k as f64 * 0.569_840_290_9).fract() as f32);
            if a + b > 1.0 {
                (a, b) = (1.0 - a, 1.0 - b);
            }
            let at = |x: usize| t[0][x] + (t[1][x] - t[0][x]) * a + (t[2][x] - t[0][x]) * b;
            [at(0), at(1), 0.0]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outward(mesh: &Mesh, centre: P3) -> bool {
        mesh.vertices.iter().all(|v| dot(sub(v.pos, centre), v.normal) > -1e-3)
    }

    #[test]
    fn bodies_face_outwards_and_keep_their_size() {
        let cube = extrude(&[vec![rounded(2.0, 2.0, 0.0)]], 2.0, 0.1, 4);
        assert!(outward(&cube, [0.0; 3]));
        assert!((cube.bounds[1][2] - 1.0).abs() < 1e-4 && (cube.bounds[1][0] - 1.05).abs() < 1e-3);
        assert!(outward(&lathe(&capsule(1.0, 2.0), 32), [0.0; 3]));
        assert!(outward(&lathe(&cylinder(1.0, 1.0, 2.0, 0.1), 32), [0.0; 3]));
        assert!(outward(&tube(&[[-1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]], 0.2, false), [0.0; 3]));
    }

    #[test]
    fn a_hole_stays_open_and_a_dot_apart_from_its_letter_stays_solid() {
        let square = |x: f32, y: f32, r: f32| vec![[x - r, y - r], [x + r, y - r], [x + r, y + r], [x - r, y + r]];
        let mut hole = square(0.0, 0.0, 0.5);
        hole.reverse();
        let found = shapes(vec![square(0.0, 0.0, 1.0), hole, square(0.0, 3.0, 0.3)]);
        let mut rings: Vec<usize> = found.iter().map(Vec::len).collect();
        rings.sort_unstable();
        assert_eq!(rings, [1, 2]);
        // The V of Montserrat: its strokes cross below the notch.
        let v = vec![
            [277., 0.],
            [-19., 700.],
            [235., 700.],
            [476., 109.],
            [325., 109.],
            [573., 700.],
            [805., 700.],
            [509., 0.],
        ];
        let made = extrude(&shapes(vec![v]), 100.0, 0.0, 0);
        let covers = |p: P2| {
            made.indices.as_chunks::<3>().0.iter().any(|t| {
                let at = t.map(|i| made.vertices[i as usize]);
                let side = |a: P2, b: P2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
                let [a, b, c] = at.map(|v| [v.pos[0], v.pos[1]]);
                let s = [side(a, b), side(b, c), side(c, a)];
                at.iter().all(|v| v.part == FACE) && (s.iter().all(|v| *v > 0.0) || s.iter().all(|v| *v < 0.0))
            })
        };
        assert!(
            covers([100.0, 600.0]) && covers([390.0, 50.0]) && !covers([400.0, 600.0]),
            "the notch of the V is filled"
        );
        let points = scatter(&found, 500);
        assert!(
            points.iter().all(|p| p[1] > 2.6 || p[0].abs() > 0.49 || p[1].abs() > 0.49),
            "a point fell in the hole"
        );
    }
}
