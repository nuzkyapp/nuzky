//! Measures the random outlines and solids of `solids_tests.blood` with kurbo 0.13.1 and earcut 0.4.12: `solids FROM TO`
//! prints a digest of each part for every seed, `solids FROM TO SIZE` one for every SIZE seeds, as the test has them.
//! It needs only those crates and what they stand on, built in release mode.
//!
//! The numbers of arcs, and some of lengths, hang on the last bit of `sin`, `cos`, `tan`, `atan2`, `pow` and `log`, which
//! the system's library and Blood's round differently. The test's digests come from a program linked with
//! `--cfg blood_math`, in which a library made of Blood's functions stands in for the system's.

use kurbo::{Affine, BezPath, PathEl, Point, Shape};

#[cfg(blood_math)]
mod blood_math {
    #[link(name = "bmath")]
    unsafe extern "C" {
        fn bm_sin(x: f64) -> f64;
        fn bm_cos(x: f64) -> f64;
        fn bm_tan(x: f64) -> f64;
        fn bm_atan2(y: f64, x: f64) -> f64;
        fn bm_pow(x: f64, y: f64) -> f64;
        fn bm_ln(x: f64) -> f64;
    }
    #[repr(C)]
    struct Pair(f64, f64);
    #[unsafe(no_mangle)]
    extern "C" fn sin(x: f64) -> f64 {
        unsafe { bm_sin(x) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn cos(x: f64) -> f64 {
        unsafe { bm_cos(x) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn __sincos_stret(x: f64) -> Pair {
        unsafe { Pair(bm_sin(x), bm_cos(x)) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn tan(x: f64) -> f64 {
        unsafe { bm_tan(x) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn atan2(y: f64, x: f64) -> f64 {
        unsafe { bm_atan2(y, x) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn pow(x: f64, y: f64) -> f64 {
        unsafe { bm_pow(x, y) }
    }
    #[unsafe(no_mangle)]
    extern "C" fn log(x: f64) -> f64 {
        unsafe { bm_ln(x) }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn pick(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        self.pick(1000001) as f64 / 1000000.0
    }
}

struct Digest(u64);
impl Digest {
    fn new() -> Digest {
        Digest(0xcbf29ce484222325)
    }
    fn add(&mut self, x: u64) {
        self.0 = (self.0 ^ x).wrapping_mul(0x100000001b3) ^ (self.0 >> 29);
    }
    fn float(&mut self, x: f64) {
        self.add(if x.is_nan() { 1 } else { (x + 0.0).to_bits() });
    }
    fn point(&mut self, p: Point) {
        self.float(p.x);
        self.float(p.y);
    }
    fn element(&mut self, el: PathEl) {
        let (kind, points) = match el {
            PathEl::MoveTo(a) => (1, vec![a]),
            PathEl::LineTo(a) => (2, vec![a]),
            PathEl::QuadTo(a, b) => (3, vec![a, b]),
            PathEl::CurveTo(a, b, c) => (4, vec![a, b, c]),
            PathEl::ClosePath => (5, vec![]),
        };
        self.add(kind);
        points.into_iter().for_each(|p| self.point(p));
    }
}

fn push_num(r: &mut Rng, out: &mut String) {
    let sign = r.pick(24);
    if sign < 8 {
        out.push('-');
    }
    if sign == 8 {
        out.push('+');
    }
    match r.pick(12) {
        0..4 => out.push_str(&r.pick(100).to_string()),
        4..7 => {
            let whole = r.pick(300);
            out.push_str(&format!("{whole}.{}", r.pick(1000)));
        }
        7 => out.push_str(&format!(".{}", r.pick(1000))),
        8 => out.push_str(&format!("{}.", r.pick(10))),
        9 => {
            let (a, b) = (r.pick(100), r.pick(100));
            out.push_str(&format!("{a}.{b}e{} ", r.pick(4)));
        }
        10 => {
            let a = r.pick(10000);
            out.push_str(&format!("{a}E-{}", r.pick(6)));
        }
        _ => {
            let (a, b) = (r.pick(100), r.next());
            out.push_str(&format!("{a}.{b}{}", r.next()));
        }
    }
}

fn push_sep(r: &mut Rng, out: &mut String) {
    out.push_str(match r.pick(60) {
        0..30 => " ",
        30..50 => ",",
        50..55 => " , ",
        55..59 => "\n\t",
        _ => "",
    });
}

fn push_nums(r: &mut Rng, out: &mut String, n: u64) {
    for _ in 0..n {
        push_num(r, out);
        push_sep(r, out);
    }
}

fn svg(r: &mut Rng) -> String {
    let mut out = String::new();
    if r.pick(40) != 0 {
        out.push(if r.pick(2) == 0 { 'M' } else { 'm' });
        push_nums(r, &mut out, 2);
    }
    for _ in 0..r.pick(9) {
        let k = r.pick(20) as usize;
        out.push_str(&"MmLlHhVvQqTtCcSsAaZz"[k..k + 1]);
        for _ in 0..r.pick(3) + 1 {
            push_nums(r, &mut out, [2, 2, 1, 1, 4, 2, 6, 4, 0, 0][k / 2]);
            if k / 2 == 8 {
                push_nums(r, &mut out, 3);
                for _ in 0..2 {
                    out.push(if r.pick(100) == 0 {
                        '2'
                    } else if r.pick(2) == 0 {
                        '0'
                    } else {
                        '1'
                    });
                    if r.pick(4) != 0 {
                        push_sep(r, &mut out);
                    }
                }
                push_nums(r, &mut out, 2);
            }
        }
        if r.pick(80) == 0 {
            out.push_str(["B", "#", "é", "x", "-", "0"][r.pick(6) as usize]);
        }
    }
    out
}

fn coord(r: &mut Rng, mode: u64) -> f64 {
    let u = r.unit() * 2.0 - 1.0;
    match mode {
        0 => u * 100.0,
        1 => u * 20000.0,
        2 => r.pick(20) as f64 * 0.5 - 3.0,
        3 => u * 0.004,
        4 => (u * 700.0) as f32 as f64,
        5 => 50.0 + u * 1e-7,
        _ => {
            let mut x = u;
            for _ in 0..r.pick(7) {
                x *= 10.0;
            }
            if r.pick(2) == 0 { 1.0 / x } else { x }
        }
    }
}

fn random_point(r: &mut Rng, mode: u64, seen: &mut Vec<Point>) -> Point {
    if !seen.is_empty() && r.pick(9) == 0 {
        return seen[r.pick(seen.len() as u64) as usize];
    }
    let x = coord(r, mode);
    let p = Point::new(x, coord(r, mode));
    seen.push(p);
    p
}

fn outline(r: &mut Rng) -> BezPath {
    let mode = r.pick(7);
    let mut seen = Vec::new();
    let mut path = BezPath::new();
    path.move_to(random_point(r, mode, &mut seen));
    for _ in 0..r.pick(8) + 1 {
        let k = r.pick(10);
        let a = random_point(r, mode, &mut seen);
        let b = random_point(r, mode, &mut seen);
        let c = random_point(r, mode, &mut seen);
        match k {
            0 => path.move_to(a),
            1 => path.close_path(),
            2 | 3 => path.line_to(a),
            4..7 => path.quad_to(a, b),
            _ => path.curve_to(a, b, c),
        }
    }
    path
}

fn measure(r: &mut Rng, path: &BezPath) -> [u64; 4] {
    let mut elements = Digest::new();
    path.elements().iter().for_each(|el| elements.element(*el));
    let mut bounds = Digest::new();
    let b = path.bounding_box();
    for x in [b.x0, b.y0, b.x1, b.y1, b.width(), b.height(), b.center().x, b.center().y] {
        bounds.float(x);
    }
    let mut lines = Digest::new();
    let tolerance = [0.1, 0.05, 0.25, 1.0, 0.0006][r.pick(5) as usize];
    kurbo::flatten(path.elements().iter().copied(), tolerance, |el| lines.element(el));
    let mut length = Digest::new();
    length.float(path.perimeter(0.1));
    [elements.0, bounds.0, lines.0, length.0]
}

fn read(r: &mut Rng) -> [u64; 4] {
    match BezPath::from_svg(&svg(r)) {
        Ok(path) => measure(r, &path),
        Err(why) => {
            let mut d = Digest::new();
            why.to_string().bytes().for_each(|b| d.add(b as u64));
            [d.0, 0, 0, 0]
        }
    }
}

fn moved(r: &mut Rng) -> [u64; 4] {
    let mut path = outline(r);
    if r.pick(2) == 0 {
        let k = r.unit() * 3.0;
        let x = r.unit() * 90.0 - 45.0;
        path.apply_affine(Affine::scale(k) * Affine::translate((x, r.unit() * 90.0 - 45.0)));
    }
    measure(r, &path)
}

fn ring(r: &mut Rng, n: u64, x: f32, y: f32, radius: f32, wild: f32, back: bool) -> Vec<[f32; 2]> {
    let point = |k: u64| {
        let i = if back { n - 1 - k } else { k };
        let u = i as f32 * 4.0 / n as f32;
        let side = u as u64;
        let v = u - side as f32;
        let (dx, dy) = match side {
            0 => (1.0 - v, v),
            1 => (-v, 1.0 - v),
            2 => (v - 1.0, -v),
            _ => (v, v - 1.0),
        };
        let far = radius * (1.0 - wild * r.unit() as f32);
        [x + dx * far, y + dy * far]
    };
    (0..n).map(point).collect()
}

fn body(r: &mut Rng) -> Vec<Vec<[f32; 2]>> {
    let mode = r.pick(8);
    let mut out = Vec::new();
    if mode < 3 {
        for _ in 0..r.pick(3) + 1 {
            let mut points = Vec::new();
            for _ in 0..r.pick(if mode == 2 { 160 } else { 20 }) {
                if mode == 1 {
                    let x = r.pick(8) as f32;
                    points.push([x, r.pick(8) as f32]);
                } else {
                    let x = (r.unit() * 100.0) as f32;
                    points.push([x, (r.unit() * 100.0) as f32]);
                }
            }
            out.push(points);
        }
        return out;
    }
    let most = match mode {
        7 => 1500,
        6 => 300,
        _ => 40,
    };
    let wild = if r.pick(4) == 0 { 0.0 } else { 0.3 };
    let n = r.pick(most) + 3;
    let back = r.pick(2) == 0;
    out.push(ring(r, n, 50.0, 50.0, 100.0, wild, back));
    let across = if mode < 5 { 2 } else { 6 };
    let cell = 56.0 / across as f32;
    for i in 0..across {
        for j in 0..across {
            if r.pick(3) == 0 {
                continue;
            }
            let (x, y) = (22.0 + cell * (i as f32 + 0.5), 22.0 + cell * (j as f32 + 0.5));
            let n = if r.pick(12) == 0 { 1 } else { r.pick(24) + 3 };
            let radius = cell * if r.pick(8) == 0 { 0.75 } else { 0.45 };
            let wild = if r.pick(2) == 0 { 0.0 } else { 0.6 };
            let back = r.pick(2) == 0;
            out.push(ring(r, n, x, y, radius, wild, back));
        }
    }
    out
}

/// As `triangulate` in `crates/engine/src/graphics/three/mesh.rs`.
fn triangulate(rings: &[Vec<[f32; 2]>]) -> Vec<u32> {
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

fn digests(seed: u64) -> Vec<u64> {
    let mut r = Rng(seed);
    let mut out = read(&mut r).to_vec();
    out.extend(moved(&mut r));
    let mut d = Digest::new();
    triangulate(&body(&mut r)).into_iter().for_each(|i| d.add(i as u64));
    out.push(d.0);
    out
}

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    if args.len() < 3 {
        for seed in args[0]..args[1] {
            let line: Vec<String> = digests(seed).iter().map(|d| format!("{d:016x}")).collect();
            println!("{seed} {}", line.join(" "));
        }
        return;
    }
    for from in (args[0]..args[1]).step_by(args[2] as usize) {
        let mut all = Digest::new();
        (from..from + args[2]).flat_map(digests).for_each(|d| all.add(d));
        println!("0x{:016x},", all.0);
    }
}
