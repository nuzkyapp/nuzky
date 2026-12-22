//! Containers with `grow: true`. Such a container's size follows the children that have entered: room for each child
//! opens from just before its entrance to the entrance's middle, and closes after it leaves on its own exit. The
//! children after it along the stack or row move to make room, and the container keeps the edge its own container or
//! the artboard lines it up to. Layout stays as it was; this moves and stretches its results.

use std::borrow::Cow;

use super::anim::Track;
use super::layout::{Content, LNode, ShapeData, rounded_rect};

/// How a growing container arranges its children.
pub struct Grow {
    pub axis: Axis,
    pub gap: f32,
    /// Where the children start in the room left along the axis, from 0 to 1, or `between` spreads them over it.
    pub justify: f32,
    pub between: bool,
    /// The inner width and height `w` and `h` fix.
    pub fixed: [Option<f32>; 2],
    pub radius: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Axis {
    Down,
    Across,
    Over,
}

/// What a node's container needs to know of it to grow with it.
#[derive(Default)]
pub struct Slot {
    /// How far it has come in, as a product of tracks: 0 before its entrance, 1 once in, 0 again after it leaves.
    pub presence: Vec<Track>,
    /// Where its container lines it up in the room left on each side, from 0 to 1; it keeps that edge as it grows.
    pub place: (f32, f32),
    /// Whether it stretches to its container's width and height.
    pub fill: (bool, bool),
    /// For a path drawn `on` a node: the children from its container down to that node, whose moves it follows.
    pub follow: Option<Vec<usize>>,
}

/// How far a child is moved and stretched from its place in the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    pub dx: f32,
    pub dy: f32,
    pub sx: f32,
    pub sy: f32,
}

impl Shift {
    pub const NONE: Shift = Shift { dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0 };
}

/// How much of the node has come in at `t`. A container that draws nothing of its own is in as far as the most of
/// its children is, so one whose items come in or leave one by one takes its room with the first and gives it back
/// after the last; one with its own fill or outline shows from its own entrance.
pub fn presence(n: &LNode, t: f64) -> f32 {
    let own = n.slot.presence.iter().map(|tr| tr.at(t)).product::<f64>().max(0.0) as f32;
    let draws = |bg: &Option<ShapeData>| {
        bg.as_ref()
            .is_some_and(|b| b.fill.is_some_and(|f| f[3] > 0.0) || b.stroke.is_some_and(|(c, w)| c[3] > 0.0 && w > 0.0))
    };
    let inner = match &n.content {
        Content::Container { bg, .. } if !draws(bg) && !n.children.is_empty() => {
            n.children.iter().map(|c| presence(c, t)).fold(0.0, f32::max)
        }
        _ => 1.0,
    };
    own * inner
}

/// The node's size at `t`: as laid out, or for a growing container, of what has come in.
pub fn size_at(n: &LNode, t: f64) -> (f32, f32) {
    match &n.grow {
        Some(g) => arrange(n, g, t).0,
        None => (n.w, n.h),
    }
}

/// How the root moves from its place at `t` so the artboard's anchor keeps it.
pub fn root_shift(root: &LNode, t: f64) -> Shift {
    if root.grow.is_none() {
        return Shift::NONE;
    }
    let (w, h) = size_at(root, t);
    Shift { dx: root.slot.place.0 * (root.w - w), dy: root.slot.place.1 * (root.h - h), ..Shift::NONE }
}

/// How each child of `n` moves at `t`; empty when nothing inside it grows.
pub fn shifts(n: &LNode, t: f64) -> Vec<Shift> {
    if !n.moving {
        return Vec::new();
    }
    let mut out = match &n.grow {
        Some(g) => arrange(n, g, t).1,
        None => n
            .children
            .iter()
            .map(|c| match &c.grow {
                Some(_) if c.slot.follow.is_none() => {
                    let (w, h) = size_at(c, t);
                    Shift { dx: c.slot.place.0 * (c.w - w), dy: c.slot.place.1 * (c.h - h), ..Shift::NONE }
                }
                _ => Shift::NONE,
            })
            .collect(),
    };
    for (i, c) in n.children.iter().enumerate() {
        let Some((&first, rest)) = c.slot.follow.as_deref().and_then(<[usize]>::split_first) else { continue };
        let Some(s) = out.get(first) else { continue };
        let (mut dx, mut dy) = (s.dx, s.dy);
        let mut node = &n.children[first];
        for &k in rest {
            let s = nth(&shifts(node, t), k);
            (dx, dy) = (dx + s.dx, dy + s.dy);
            let Some(next) = node.children.get(k) else { break };
            node = next;
        }
        out[i] = Shift { dx, dy, ..Shift::NONE };
    }
    out
}

/// The `i`th of `shifts`, or none.
pub fn nth(shifts: &[Shift], i: usize) -> Shift {
    shifts.get(i).copied().unwrap_or(Shift::NONE)
}

/// The container's background at `t`, the size it has then.
pub fn background(n: &LNode, t: f64) -> Option<Cow<'_, ShapeData>> {
    let Content::Container { bg: Some(bg), .. } = &n.content else { return None };
    let Some(g) = &n.grow else { return Some(Cow::Borrowed(bg)) };
    let (w, h) = size_at(n, t);
    Some(Cow::Owned(ShapeData {
        fade: bg.fade,
        block: bg.block,
        ..ShapeData::new(rounded_rect(w, h, g.radius), bg.fill, bg.stroke, bg.dash, true).printed(bg.print)
    }))
}

/// The size of the growing container `n` at `t` and how each of its children moves.
fn arrange(n: &LNode, g: &Grow, t: f64) -> ((f32, f32), Vec<Shift>) {
    let pad = n.pad;
    let start = [pad[3], pad[0]];
    let laid = [n.w - pad[1] - pad[3], n.h - pad[0] - pad[2]];
    let sizes: Vec<[f32; 2]> = n.children.iter().map(|c| size_at(c, t)).map(|(w, h)| [w, h]).collect();
    let shares: Vec<f32> = n.children.iter().map(|c| presence(c, t)).collect();
    let flow: Vec<usize> = (0..n.children.len()).filter(|&i| n.children[i].slot.follow.is_none()).collect();
    let fills = |i: usize, axis: usize| {
        let fill = n.children[i].slot.fill;
        if axis == 0 { fill.0 } else { fill.1 }
    };
    let shape = |i: usize| matches!(n.children[i].content, Content::Shape(_));
    let counted = |i: usize, axis: usize| match (fills(i, axis), g.axis) {
        (true, _) => !shape(i),
        (false, Axis::Over) => !fills(i, 1 - axis),
        (false, _) => true,
    };
    let widest = |axis: usize| {
        let sides = flow.iter().filter(|&&i| counted(i, axis)).map(|&i| shares[i] * sizes[i][axis]);
        sides.reduce(f32::max).unwrap_or(laid[axis])
    };
    let place = |i: usize, axis: usize| {
        let place = n.children[i].slot.place;
        if axis == 0 { place.0 } else { place.1 }
    };
    let mut inner = [0.0f32; 2];
    let mut at = vec![[0.0f32; 2]; n.children.len()];
    let stretch_axes: [bool; 2] = match g.axis {
        Axis::Over => {
            inner = [0, 1].map(|axis| g.fixed[axis].unwrap_or_else(|| widest(axis)));
            for &i in &flow {
                for axis in 0..2 {
                    at[i][axis] = start[axis] + place(i, axis) * (inner[axis] - sizes[i][axis]);
                }
            }
            [true, true]
        }
        Axis::Down | Axis::Across => {
            let main = usize::from(g.axis == Axis::Down);
            let cross = 1 - main;
            let present: f32 = flow.iter().map(|&i| shares[i]).sum();
            let total =
                flow.iter().map(|&i| shares[i] * (sizes[i][main] + g.gap)).sum::<f32>() - g.gap * present.min(1.0);
            inner[main] = g.fixed[main].unwrap_or(total);
            inner[cross] = g.fixed[cross].unwrap_or_else(|| widest(cross));
            let room = inner[main] - total;
            let (mut cursor, extra) = match flow.len() {
                n_flow if g.between && n_flow > 1 => (0.0, room / (n_flow - 1) as f32),
                _ => (g.justify * room, 0.0),
            };
            for &i in &flow {
                at[i][main] = start[main] + cursor;
                cursor += shares[i] * (sizes[i][main] + g.gap + extra);
                at[i][cross] = start[cross] + place(i, cross) * (inner[cross] - sizes[i][cross]);
            }
            if main == 1 { [true, false] } else { [false, true] }
        }
    };
    let mut out = vec![Shift::NONE; n.children.len()];
    for &i in &flow {
        let c = &n.children[i];
        let stretch = |axis: usize, laid_side: f32| {
            let stretches = stretch_axes[axis] && fills(i, axis) && shape(i) && laid_side > 0.0;
            if stretches { inner[axis] / laid_side } else { 1.0 }
        };
        out[i] = Shift { dx: at[i][0] - c.x, dy: at[i][1] - c.y, sx: stretch(0, c.w), sy: stretch(1, c.h) };
    }
    ((inner[0] + pad[1] + pad[3], inner[1] + pad[0] + pad[2]), out)
}
