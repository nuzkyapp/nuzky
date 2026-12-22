//! The poster look's ground: a place rather than a field, with a sky, a sun, hills, a floor things stand on and
//! something close to the viewer. Its layers move apart as the camera goes from one thing to the next.

use serde_json::{Value, json};

use super::actor::chance;
use super::look::Palette;
use super::nodes::{group, later, with};

pub struct World<'a> {
    pub w: f32,
    pub h: f32,
    /// How far down the floor starts, in u.
    pub floor: f32,
    pub colors: &'a Palette,
    /// Where the camera goes, in u along the world, and when.
    pub stops: &'a [(f32, String)],
    /// Another number for each graphic, so no two worlds are alike.
    pub seed: usize,
    /// How far past its sides the place goes on, in u.
    pub spread: f32,
}

impl World<'_> {
    /// A layer's way as the camera goes, `depth` of its speed: 0 stands still as the sky does, 1 goes with the things
    /// on the floor, more is nearer.
    fn travel(&self, depth: f32) -> Value {
        let mut keys: Vec<Value> = Vec::new();
        let mut x = self.stops.first().map_or(0.0, |s| s.0);
        keys.push(json!({"at": 0, "value": -x * depth}));
        for (to, at) in self.stops.iter().skip(1) {
            keys.push(json!({"at": later(at, -0.42), "value": -x * depth, "ease": "hold"}));
            keys.push(json!({"at": later(at, 0.36), "value": -to * depth, "ease": "swift"}));
            x = *to;
        }
        // The camera never stops quite dead.
        keys.push(json!({"at": "end", "value": -(x + 26.0) * depth, "ease": "out"}));
        json!(keys)
    }

    fn length(&self) -> f32 {
        self.stops.iter().map(|s| s.0).fold(0.0, f32::max) + self.w
    }

    /// Rolling hills from `top` to the bottom, a wave of `rise` every `wave` u.
    fn hills(&self, top: f32, rise: f32, wave: f32, fill: &str, depth: f32, salt: usize) -> Value {
        let from = -self.w * 0.3 - self.spread;
        let long = self.length() * depth.max(0.3) + self.w * 1.4 + 2.0 * self.spread;
        let steps = (long / wave).ceil().clamp(2.0, 14.0) as usize;
        let y = |i: usize| top - rise * chance(i + self.seed * 7, salt);
        let mut d = format!("M{from:.0} {:.0}", y(0));
        for i in 1..=steps {
            let (x0, x1) = (from + (i - 1) as f32 * wave, from + i as f32 * wave);
            let mid = (x0 + x1) / 2.0;
            d += &format!(" C{mid:.0} {:.0} {mid:.0} {:.0} {x1:.0} {:.0}", y(i - 1), y(i), y(i));
        }
        d += &format!(" V{:.0} H{from:.0} Z", self.h + 40.0);
        json!({"type": "path", "d": d, "fill": fill, "x": self.travel(depth), "print": "grain"})
    }

    /// Everything behind the things on the floor.
    pub fn back(&self) -> Vec<Value> {
        let c = self.colors;
        let (w, h) = (self.w, self.h);
        let sun = w.min(h) * (0.62 + 0.2 * chance(self.seed, 11));
        let left = chance(self.seed, 12) > 0.5;
        let sun_x = if left { w * 0.06 } else { w * 0.94 - sun };
        let mut out = vec![
            json!({"type": "box", "w": w + 2.0 * self.spread, "h": h, "x": -self.spread, "fill": c.ground, "print": {"kind": "dots", "color": c.shade, "step": 26}}),
            json!({"type": "ellipse", "w": sun, "h": sun, "fill": c.sun, "x": self.shifted(sun_x, 0.12), "print": "dots",
                "y": [{"at": 0.1, "value": self.floor}, {"at": 1.3, "value": self.floor - sun * 0.86, "ease": "outQuint"}]}),
        ];
        // Marks in the sky, small enough to be found the second time.
        for i in 0..7 {
            let (x, y) =
                (chance(i, self.seed + 21) * self.length() * 0.6, chance(i, self.seed + 22) * self.floor * 0.55);
            let s = 12.0 + 16.0 * chance(i, 23);
            let d = if i % 3 == 0 {
                format!("M0 {s:.0} Q{:.0} 0 {s:.0} {s:.0} Q{:.0} 0 {:.0} {s:.0}", s / 2.0, s * 1.5, s * 2.0)
            } else {
                format!("M{:.0} 0 V{s:.0} M0 {:.0} H{s:.0}", s / 2.0, s / 2.0)
            };
            out.push(
                json!({"type": "path", "d": d, "stroke": c.shade, "strokeWidth": 4, "y": y, "x": self.shifted(x, 0.3)}),
            );
        }
        out.push(self.hills(self.floor - h * 0.03, h * 0.2, w * 0.62, &c.far, 0.45, 31));
        out.push(self.hills(self.floor + h * 0.02, h * 0.09, w * 0.4, &c.near, 0.72, 32));
        out.push(with(
            group(self.length() + w * 1.2 + 2.0 * self.spread, h - self.floor, self.floor_marks()),
            json!({"y": self.floor, "x": self.shifted(-w * 0.5 - self.spread, 1.0), "fill": c.floor, "print": "grain"}),
        ));
        out
    }

    fn shifted(&self, at: f32, depth: f32) -> Value {
        let mut keys = self.travel(depth);
        for key in keys.as_array_mut().into_iter().flatten() {
            key["value"] = json!(key["value"].as_f64().unwrap_or(0.0) as f32 + at);
        }
        keys
    }

    /// Strokes and pebbles on the floor, denser towards the viewer.
    fn floor_marks(&self) -> Vec<Value> {
        let deep = self.h - self.floor;
        (0..16)
            .map(|i| {
                let near = chance(i, self.seed + 41);
                let (x, y) = (chance(i, self.seed + 42) * (self.length() + self.w), 14.0 + near * (deep - 30.0));
                let long = 20.0 + 70.0 * near;
                json!({"type": "path", "d": format!("M0 0 H{long:.0}"), "stroke": self.colors.near, "strokeWidth": 3.0 + 4.0 * near, "x": x, "y": y})
            })
            .collect()
    }

    /// What is close to the viewer: leaning blades at both corners, out of focus, passing fast.
    pub fn front(&self) -> Vec<Value> {
        let (w, h) = (self.w, self.h);
        (0..self.stops.len() + 1)
            .flat_map(|i| {
                let x = i as f32 * w * 0.95 - w * 0.12;
                [(0.0, 1.0), (44.0, 0.72), (-40.0, 0.6)].into_iter().enumerate().map(move |(k, (dx, tall))| {
                    let up = h * 0.27 * tall;
                    let lean = if (i + k) % 2 == 0 { 34.0 } else { -26.0 };
                    let d = format!("M0 0 C{:.0} {:.0} {:.0} {:.0} {lean:.0} {:.0} C{:.0} {:.0} {:.0} {:.0} 46 0 Z", -12.0, -up * 0.4, lean * 0.3, -up * 0.8, -up, lean * 0.5 + 34.0, -up * 0.7, 40.0, -up * 0.3);
                    (x + dx, d, k, i)
                })
            })
            .map(|(x, d, k, i)| {
                json!({"type": "path", "d": d, "fill": self.colors.edge, "x": self.shifted(x, 1.35), "y": h + 30.0, "blur": 5, "pivot": [0.5, 1.0],
                    "rotation": super::nodes::sway(2.4, i + k)})
            })
            .collect()
    }
}
