//! The arithmetic a 3D scene moves by: `"sin(t*2)*0.3"`, `"spring(price, 0.8)"`, `"mix(rnd(1)*20-10, px, out(1, 2))"`.
//! Parsed once into a flat program and evaluated for each instance and frame; it has no loops, names no files and
//! reads only the numbers it is given.

use std::collections::BTreeMap;

use crate::graphics::anim::{Clock, Track, ease};

/// What an expression can read, besides the scene's cues.
#[derive(Clone, Copy, Debug, Default)]
pub struct Vars {
    /// Scene seconds.
    pub t: f64,
    /// The scene's length in seconds.
    pub end: f64,
    /// The instance's index among `n`, and its parent's.
    pub i: f64,
    pub n: f64,
    pub parent: f64,
    /// The instance's point of `points`.
    pub point: [f64; 3],
    /// The width and height of its tile.
    pub tile: [f64; 2],
    /// Where on a surface, 0..1.
    pub u: f64,
    pub v: f64,
    /// How much copies differ in shade, and which copy this belongs to.
    pub vary: f64,
    pub copy: f64,
}

const NAMES: [&str; 14] = ["t", "end", "i", "n", "I", "px", "py", "pz", "pw", "ph", "u", "v", "pi", "tau"];
const EASES: [(&str, &str); 9] = [
    ("linear", "linear"),
    ("in", "in"),
    ("out", "out"),
    ("inOut", "inOut"),
    ("outQuint", "outQuint"),
    ("outExpo", "outExpo"),
    ("outBack", "outBack"),
    ("spring", "spring"),
    ("hold", "hold"),
];
const FUNCTIONS: [(&str, usize, usize); 29] = [
    ("sin", 1, 1),
    ("cos", 1, 1),
    ("tan", 1, 1),
    ("asin", 1, 1),
    ("acos", 1, 1),
    ("atan", 1, 2),
    ("abs", 1, 1),
    ("floor", 1, 1),
    ("ceil", 1, 1),
    ("round", 1, 1),
    ("fract", 1, 1),
    ("sqrt", 1, 1),
    ("exp", 1, 1),
    ("log", 1, 1),
    ("sign", 1, 1),
    ("pow", 2, 2),
    ("mod", 2, 2),
    ("min", 2, 8),
    ("max", 2, 8),
    ("hypot", 2, 3),
    ("clamp", 1, 3),
    ("mix", 3, 3),
    ("step", 2, 2),
    ("smoothstep", 3, 3),
    ("rnd", 0, 2),
    ("noise", 1, 3),
    ("select", 3, 3),
    ("atan2", 2, 2),
    // Written as a list and which of it: `[4, 9, 2][i]`.
    ("pick", 2, 33),
];
/// Programs are short, so evaluating thousands of instances a frame stays cheap.
const MAX_OPS: usize = 256;
const MAX_DEPTH: usize = 48;
const STACK: usize = MAX_DEPTH + 8;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Push(f64),
    Var(u8),
    Neg,
    Not,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Call(u8, u8),
    Ease(u8, u8),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    ops: Vec<Op>,
    /// Whether it changes with the time and with the instance.
    pub timed: bool,
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    ops: Vec<Op>,
    depth: usize,
    timed: bool,
    cues: &'a BTreeMap<String, f64>,
}

/// Whether the values the program holds at once fit the stack it runs on.
fn fits(ops: &[Op]) -> Result<(), String> {
    let mut held = 0usize;
    for op in ops {
        held = match *op {
            Op::Push(_) | Op::Var(_) => held + 1,
            Op::Neg | Op::Not => held,
            Op::Call(_, args) | Op::Ease(_, args) => held + 1 - args as usize,
            _ => held - 1,
        };
        if held > STACK {
            return Err("holds too many values at once; split it".into());
        }
    }
    Ok(())
}

impl Expr {
    pub fn parse(text: &str, cues: &BTreeMap<String, f64>) -> Result<Expr, String> {
        let mut p = Parser { text, at: 0, ops: Vec::new(), depth: 0, timed: false, cues };
        p.ternary()
            .and_then(|()| p.end())
            .and_then(|()| fits(&p.ops))
            .map_err(|why| format!("expression \"{text}\": {why}"))?;
        Ok(Expr { ops: p.ops, timed: p.timed })
    }

    pub fn eval(&self, vars: &Vars) -> f64 {
        let mut stack = [0.0f64; STACK];
        let mut top = 0;
        for op in &self.ops {
            let two = |stack: &[f64], top: usize| (stack[top - 2], stack[top - 1]);
            let value = match *op {
                Op::Push(v) => {
                    stack[top] = v;
                    top += 1;
                    continue;
                }
                Op::Var(k) => {
                    stack[top] = match NAMES[k as usize] {
                        "t" => vars.t,
                        "end" => vars.end,
                        "i" => vars.i,
                        "n" => vars.n,
                        "I" => vars.parent,
                        "px" => vars.point[0],
                        "py" => vars.point[1],
                        "pz" => vars.point[2],
                        "pw" => vars.tile[0],
                        "ph" => vars.tile[1],
                        "u" => vars.u,
                        "v" => vars.v,
                        "pi" => std::f64::consts::PI,
                        _ => std::f64::consts::TAU,
                    };
                    top += 1;
                    continue;
                }
                Op::Neg => {
                    stack[top - 1] = -stack[top - 1];
                    continue;
                }
                Op::Not => {
                    stack[top - 1] = f64::from(stack[top - 1] == 0.0);
                    continue;
                }
                Op::Call(f, args) => {
                    let args = args as usize;
                    let value = call(FUNCTIONS[f as usize].0, &stack[top - args..top], vars);
                    top -= args;
                    stack[top] = value;
                    top += 1;
                    continue;
                }
                Op::Ease(f, args) => {
                    let args = args as usize;
                    let given = &stack[top - args..top];
                    let dur = given.get(1).copied().unwrap_or(0.6).max(1e-4);
                    let value = ease(EASES[f as usize].1, (vars.t - given[0]) / dur);
                    top -= args;
                    stack[top] = value;
                    top += 1;
                    continue;
                }
                Op::Add => two(&stack, top).0 + two(&stack, top).1,
                Op::Sub => two(&stack, top).0 - two(&stack, top).1,
                Op::Mul => two(&stack, top).0 * two(&stack, top).1,
                Op::Div => {
                    let (a, b) = two(&stack, top);
                    if b == 0.0 { 0.0 } else { a / b }
                }
                Op::Rem => modulo(two(&stack, top).0, two(&stack, top).1),
                Op::Pow => power(two(&stack, top).0, two(&stack, top).1),
                Op::Lt => f64::from(two(&stack, top).0 < two(&stack, top).1),
                Op::Gt => f64::from(two(&stack, top).0 > two(&stack, top).1),
                Op::Le => f64::from(two(&stack, top).0 <= two(&stack, top).1),
                Op::Ge => f64::from(two(&stack, top).0 >= two(&stack, top).1),
                Op::Eq => f64::from(two(&stack, top).0 == two(&stack, top).1),
                Op::Ne => f64::from(two(&stack, top).0 != two(&stack, top).1),
                Op::And => f64::from(two(&stack, top).0 != 0.0 && two(&stack, top).1 != 0.0),
                Op::Or => f64::from(two(&stack, top).0 != 0.0 || two(&stack, top).1 != 0.0),
            };
            top -= 1;
            stack[top - 1] = value;
        }
        if stack[0].is_finite() { stack[0].clamp(-1e9, 1e9) } else { 0.0 }
    }
}

fn modulo(a: f64, b: f64) -> f64 {
    if b == 0.0 { 0.0 } else { a.rem_euclid(b) }
}

/// A negative base with a broken exponent keeps its sign instead of being nowhere.
fn power(a: f64, b: f64) -> f64 {
    let v = a.powf(b);
    if v.is_nan() { -(-a).powf(b) } else { v }
}

pub fn hash(a: f64, b: f64, c: f64) -> f64 {
    let mut h = 0x9e37_79b9_7f4a_7c15u64;
    for v in [a, b, c] {
        h ^= (v * 1024.0).round() as i64 as u64;
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^= h >> 31;
    }
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth noise, -1..1.
fn noise(p: [f64; 3]) -> f64 {
    let cell = p.map(f64::floor);
    let f = [0, 1, 2].map(|k| {
        let x = p[k] - cell[k];
        x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
    });
    let at = |x: usize, y: usize, z: usize| hash(cell[0] + x as f64, cell[1] + y as f64, cell[2] + z as f64);
    let mix = |a: f64, b: f64, k: f64| a + (b - a) * k;
    let plane = |z: usize| mix(mix(at(0, 0, z), at(1, 0, z), f[0]), mix(at(0, 1, z), at(1, 1, z), f[0]), f[1]);
    mix(plane(0), plane(1), f[2]) * 2.0 - 1.0
}

fn call(name: &str, a: &[f64], vars: &Vars) -> f64 {
    match name {
        "sin" => a[0].sin(),
        "cos" => a[0].cos(),
        "tan" => a[0].tan(),
        "asin" => a[0].clamp(-1.0, 1.0).asin(),
        "acos" => a[0].clamp(-1.0, 1.0).acos(),
        "atan" if a.len() == 1 => a[0].atan(),
        "atan" | "atan2" => a[0].atan2(a[1]),
        "abs" => a[0].abs(),
        "floor" => a[0].floor(),
        "ceil" => a[0].ceil(),
        "round" => a[0].round(),
        "fract" => a[0] - a[0].floor(),
        "sqrt" => a[0].max(0.0).sqrt(),
        "exp" => a[0].exp(),
        "log" => a[0].max(1e-12).ln(),
        "sign" => {
            if a[0] == 0.0 {
                0.0
            } else {
                a[0].signum()
            }
        }
        "pow" => power(a[0], a[1]),
        "mod" => modulo(a[0], a[1]),
        "min" => a.iter().copied().fold(f64::INFINITY, f64::min),
        "max" => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "hypot" => a.iter().map(|v| v * v).sum::<f64>().sqrt(),
        "clamp" => {
            let lo = a.get(1).copied().unwrap_or(0.0);
            a[0].max(lo).min(a.get(2).copied().unwrap_or(1.0).max(lo))
        }
        "mix" => a[0] + (a[1] - a[0]) * a[2],
        "step" => f64::from(a[1] >= a[0]),
        "smoothstep" => {
            let x = ((a[2] - a[0]) / (a[1] - a[0]).abs().max(1e-9) * (a[1] - a[0]).signum()).clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        }
        "rnd" => {
            hash(vars.i, a.first().copied().unwrap_or(0.0), vars.parent + a.get(1).copied().unwrap_or(0.0) * 7919.0)
        }
        "pick" => {
            let (at, values) = a.split_last().expect("a list and which of it");
            values[(at.max(0.0) as usize).min(values.len() - 1)]
        }
        "noise" => noise([a[0], a.get(1).copied().unwrap_or(0.0), a.get(2).copied().unwrap_or(0.0)]),
        "select" => {
            if a[2] != 0.0 {
                a[1]
            } else {
                a[0]
            }
        }
        _ => 0.0,
    }
}

impl Parser<'_> {
    fn rest(&mut self) -> &str {
        let text = &self.text[self.at..];
        self.at += text.len() - text.trim_start().len();
        &self.text[self.at..]
    }

    fn end(&mut self) -> Result<(), String> {
        let rest = self.rest();
        if rest.is_empty() { Ok(()) } else { Err(format!("unexpected \"{rest}\"")) }
    }

    fn take(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn emit(&mut self, op: Op) -> Result<(), String> {
        if self.ops.len() >= MAX_OPS {
            return Err(format!("too long: at most {MAX_OPS} operations"));
        }
        self.ops.push(op);
        Ok(())
    }

    fn deeper(&mut self, inner: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH / 4 {
            return Err("nested too deeply".into());
        }
        let done = inner(self);
        self.depth -= 1;
        done
    }

    fn ternary(&mut self) -> Result<(), String> {
        self.deeper(|p| {
            let start = p.ops.len();
            p.binary(0)?;
            if p.take("?") {
                let condition = p.ops.split_off(start);
                let mut arms = Vec::new();
                p.ternary()?;
                arms.push(p.ops.split_off(start));
                if !p.take(":") {
                    return Err("a ? needs its :".into());
                }
                p.ternary()?;
                arms.push(p.ops.split_off(start));
                let [yes, no] = [arms.remove(0), arms.remove(0)];
                p.ops.extend(no);
                p.ops.extend(yes);
                p.ops.extend(condition);
                let select = FUNCTIONS.iter().position(|f| f.0 == "select").expect("select") as u8;
                p.emit(Op::Call(select, 3))?;
            }
            Ok(())
        })
    }

    fn binary(&mut self, level: usize) -> Result<(), String> {
        const LEVELS: [&[(&str, Op)]; 5] = [
            &[("||", Op::Or), ("&&", Op::And)],
            &[("<=", Op::Le), (">=", Op::Ge), ("==", Op::Eq), ("!=", Op::Ne), ("<", Op::Lt), (">", Op::Gt)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
            &[],
        ];
        let Some(tokens) = LEVELS.get(level).filter(|l| !l.is_empty()) else { return self.unary() };
        self.binary(level + 1)?;
        'more: loop {
            for (token, op) in tokens.iter() {
                if *token == "*" && self.rest().starts_with("**") {
                    continue;
                }
                if self.take(token) {
                    self.binary(level + 1)?;
                    self.emit(*op)?;
                    continue 'more;
                }
            }
            return Ok(());
        }
    }

    fn unary(&mut self) -> Result<(), String> {
        if self.take("-") {
            return self.deeper(|p| {
                p.unary()?;
                p.emit(Op::Neg)
            });
        }
        if self.take("+") {
            return self.deeper(Self::unary);
        }
        if self.rest().starts_with('!') && !self.rest().starts_with("!=") {
            self.at += 1;
            return self.deeper(|p| {
                p.unary()?;
                p.emit(Op::Not)
            });
        }
        self.atom()?;
        if self.take("**") || self.take("^") {
            self.deeper(Self::unary)?;
            self.emit(Op::Pow)?;
        }
        Ok(())
    }

    fn atom(&mut self) -> Result<(), String> {
        if self.take("(") {
            self.ternary()?;
            return if self.take(")") { Ok(()) } else { Err("a ( is not closed".into()) };
        }
        if self.take("[") {
            return self.deeper(Self::pick);
        }
        let rest = self.rest();
        let first = rest.chars().next().ok_or("it ends too early")?;
        if first.is_ascii_digit() || first == '.' {
            let mut len = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            let tail = &rest[len..];
            if tail.starts_with(['e', 'E']) {
                let sign = usize::from(tail[1..].starts_with(['-', '+']));
                let digits = tail[1 + sign..].bytes().take_while(u8::is_ascii_digit).count();
                if digits > 0 {
                    len += 1 + sign + digits;
                }
            }
            let value: f64 = rest[..len].parse().map_err(|_| format!("bad number \"{}\"", &rest[..len]))?;
            self.at += len;
            return self.emit(Op::Push(value));
        }
        if !(first.is_alphabetic() || first == '_') {
            return Err(format!("unexpected \"{first}\""));
        }
        let len = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
        let name = rest[..len].trim_start_matches("Math.").to_owned();
        self.at += len;
        if name == "Math" && self.take(".") {
            return self.atom();
        }
        if self.take("(") {
            return self.arguments(&name);
        }
        if let Some(&at) = self.cues.get(&name) {
            return self.emit(Op::Push(at));
        }
        let Some(var) = NAMES.iter().position(|n| *n == name || (name == "PI" && *n == "pi")) else {
            let cues: Vec<&str> = self.cues.keys().map(String::as_str).collect();
            return Err(format!("unknown name \"{name}\" (names: {}; cues: {})", NAMES.join(", "), cues.join(", ")));
        };
        self.timed |= name == "t";
        self.emit(Op::Var(var as u8))
    }

    /// The rest of `[4, 9, 2][i]`: the values, then which one; past either end it is the last there is.
    fn pick(&mut self) -> Result<(), String> {
        let mut count = 0;
        loop {
            self.ternary()?;
            count += 1;
            if self.take("]") {
                break;
            }
            if !self.take(",") {
                return Err("a [ is not closed".into());
            }
        }
        if !self.take("[") {
            return Err("a list says which of its values to take: [4, 9, 2][i]".into());
        }
        self.ternary()?;
        if !self.take("]") {
            return Err("a [ is not closed".into());
        }
        let k = FUNCTIONS.iter().position(|f| f.0 == "pick").expect("it is one of them");
        if count + 1 > FUNCTIONS[k].2 {
            return Err(format!("a list takes at most {} values", FUNCTIONS[k].2 - 1));
        }
        self.emit(Op::Call(k as u8, count as u8 + 1))
    }

    fn arguments(&mut self, name: &str) -> Result<(), String> {
        let mut count = 0;
        if !self.take(")") {
            loop {
                self.ternary()?;
                count += 1;
                if self.take(")") {
                    break;
                }
                if !self.take(",") {
                    return Err(format!("{name}( is not closed"));
                }
            }
        }
        if let Some(ease) = EASES.iter().position(|e| e.0 == name) {
            if !(1..=2).contains(&count) {
                return Err(format!("{name}(at, seconds) takes one or two values"));
            }
            self.timed = true;
            return self.emit(Op::Ease(ease as u8, count as u8));
        }
        let Some(k) = FUNCTIONS.iter().position(|f| f.0 == name) else {
            let known: Vec<&str> = FUNCTIONS.iter().map(|f| f.0).chain(EASES.iter().map(|e| e.0)).collect();
            return Err(format!("unknown function \"{name}\" (functions: {})", known.join(", ")));
        };
        let (_, least, most) = FUNCTIONS[k];
        if !(least..=most).contains(&count) {
            return Err(format!("{name} takes {least} to {most} values, not {count}"));
        }
        self.emit(Op::Call(k as u8, count as u8))
    }
}

/// A number of a 3D scene: constant, on keyframes or computed.
#[derive(Clone, Debug)]
pub enum Num {
    Const(f64),
    Keys(Track),
    Expr(Expr),
}

#[derive(serde::Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum NumSpec {
    Text(String),
    Anim(crate::graphics::scene::AnimSpec),
}

impl Num {
    pub fn of(spec: &NumSpec, clock: &Clock) -> Result<Num, String> {
        Ok(match spec {
            NumSpec::Text(text) => {
                let expr = Expr::parse(text, clock.cues)?;
                if expr.timed || expr.ops.iter().any(|op| matches!(op, Op::Var(_) | Op::Call(..))) {
                    Num::Expr(expr)
                } else {
                    Num::Const(expr.eval(&Vars::default()))
                }
            }
            NumSpec::Anim(crate::graphics::scene::AnimSpec::Const(v)) => Num::Const(*v),
            NumSpec::Anim(keys) => Num::Keys(clock.track(keys)?),
        })
    }

    pub fn at(&self, vars: &Vars) -> f32 {
        match self {
            Num::Const(v) => *v as f32,
            Num::Keys(track) => track.at(vars.t) as f32,
            Num::Expr(expr) => expr.eval(vars) as f32,
        }
    }

    pub fn constant(&self) -> bool {
        matches!(self, Num::Const(_))
    }

    pub fn timed(&self) -> bool {
        match self {
            Num::Const(_) => false,
            Num::Keys(_) => true,
            Num::Expr(expr) => expr.timed,
        }
    }
}

/// `text` with the scene times written into its easing functions moved as a ripple edit moves the scene: `shift` takes
/// a time and gives where it lands. A cue moves with its word, so only plain numbers change.
pub fn shift_times(text: &str, shift: &impl Fn(f64) -> f64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let bytes = text.as_bytes();
    while at < bytes.len() {
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        if !word(bytes[at]) {
            let c = text[at..].chars().next().expect("a character");
            out.push(c);
            at += c.len_utf8();
            continue;
        }
        let len = bytes[at..].iter().take_while(|c| word(**c)).count();
        let name = &text[at..at + len];
        out.push_str(name);
        at += len;
        let open = text[at..].len() - text[at..].trim_start().len();
        if !EASES.iter().any(|e| e.0 == name) || !text[at + open..].starts_with('(') {
            continue;
        }
        out.push_str(&text[at..at + open + 1]);
        at += open + 1;
        let number = bytes[at..].iter().take_while(|c| c.is_ascii_digit() || matches!(c, b'.' | b' ')).count();
        let after = bytes.get(at + number);
        if let Ok(value) = text[at..at + number].trim().parse::<f64>()
            && matches!(after, Some(b',' | b')' | b'+' | b'-'))
        {
            out.push_str(&format!("{}", (shift(value) * 1e4).round() / 1e4));
            at += number;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(text: &str, t: f64) -> f64 {
        let cues = BTreeMap::from([("price".to_owned(), 2.0)]);
        Expr::parse(text, &cues).unwrap().eval(&Vars { t, end: 5.0, i: 3.0, n: 10.0, ..Default::default() })
    }

    #[test]
    fn expressions_follow_the_usual_rules() {
        assert_eq!(eval("1 + 2 * 3", 0.0), 7.0);
        assert_eq!(eval("-(2 - 5) * 2 ** 2", 0.0), 12.0);
        assert_eq!(eval("i < 5 ? 10 : 20", 0.0), 10.0);
        assert_eq!(eval("i > 5 ? 10 : i == 3 ? 30 : 40", 0.0), 30.0);
        assert_eq!(eval("clamp(t)", 7.0), 1.0);
        assert_eq!(eval("mix(1, 3, 0.5) + end", 0.0), 7.0);
        assert_eq!(eval("1 / 0", 0.0), 0.0);
        assert_eq!(eval("Math.sin(0) + 1e-1", 0.0), 0.1);
        assert_eq!(eval("[4, 9, 2+1, 7][i] * 2", 0.0), 14.0);
        assert_eq!(eval("[4, 9][i]", 0.0), 9.0);
    }

    #[test]
    fn eases_start_at_their_cue() {
        assert_eq!(eval("out(price, 0.5)", 1.9), 0.0);
        assert_eq!(eval("out(price - 1, 0.5)", 1.5), 1.0);
        assert!(eval("spring(price, 1)", 2.3) > 0.5);
    }

    #[test]
    fn a_broken_expression_says_what_is_wrong() {
        let cues = BTreeMap::new();
        for (text, why) in [
            ("sin(", "ends too early"),
            ("foo + 1", "unknown name \"foo\""),
            ("bar(1)", "unknown function \"bar\""),
            ("1 2", "unexpected \"2\""),
            ("sin(1, 2)", "sin takes 1 to 1"),
            ("", "ends too early"),
        ] {
            let error = Expr::parse(text, &cues).unwrap_err();
            assert!(error.contains(why), "{text}: {error}");
        }
        let deep = "(".repeat(500) + "1" + &")".repeat(500);
        assert!(Expr::parse(&deep, &cues).is_err());
        let long = vec!["i"; 400].join("+");
        assert!(Expr::parse(&long, &cues).is_err());
    }

    #[test]
    fn a_ripple_edit_moves_the_times_in_eases_and_leaves_the_rest() {
        let shift = |t: f64| if t < 1.0 { t } else { t - 0.5 };
        assert_eq!(
            shift_times("5 * spring(1.5, 0.8) + out(price, 2) + 3", &shift),
            "5 * spring(1, 0.8) + out(price, 2) + 3"
        );
        assert_eq!(shift_times("sin(4) * inOut(2+i*0.1)", &shift), "sin(4) * inOut(1.5+i*0.1)");
    }
}
