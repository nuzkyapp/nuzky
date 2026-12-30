//! The 3D part of a motion graphic, a scene's `three`: bodies, extruded text, materials, lamps and a camera, written
//! in the words of three.js as plain data. Numbers may be keyframes or expressions (`expr`), so an agent can program
//! motion, swarms and surfaces without a project ever holding code that runs. A frame is worked out here on the CPU
//! (`Built::frame`) and drawn by the compositor's own device (`draw`), over the footage the scene mirrors and bends.

pub mod crown;
pub mod draw;
pub mod expr;
pub mod mesh;
pub mod spec;

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use crate::graphics::anim::Clock;
use crate::graphics::image::Picture;
use crate::graphics::layout::{NumFmt, parse_color};
use crate::graphics::scene::Theme;
use crate::graphics::text::{Fonts, Run, TextStyle, lay_out};
use expr::{Num, NumSpec, Vars};
use mesh::{Mesh, P3, add, cross, dot, length, mul, sub, unit};
use spec::{CameraSpec, EnvSpec, LightSpec, MotionSpec, ObjectSpec, PlaneSpec, Points, Sides, ThreeSpec};

/// The shorter side of the view at depth 0 with the camera an agent gets when it sets none, in scene units.
pub const VIEW: f32 = 10.0;
/// Letters lower than this share of the frame's shorter side are too small to read on a phone.
const MIN_LETTERS: f32 = 0.032;
const FOV: f32 = 30.0;
pub const MAX_LIGHTS: usize = 6;
pub const MAX_BOXES: usize = 6;
/// What a frame may hold: more is refused when the graphic is added.
pub const MAX_INSTANCES: usize = 20_000;
pub const MAX_TRIANGLES: usize = 3_000_000;
const MAX_OBJECTS: usize = 400;
const MAX_COUNT: usize = 5_000;
/// Copies and letters looked at in one frame, those that show nothing and groups among them.
const MAX_VISITS: usize = 60_000;
const MAX_NESTING: usize = 8;
/// How long the shutter stays open, in seconds: half a frame at 30 a second.
const SHUTTER: f64 = 1.0 / 60.0;
const MAX_MESHES: usize = 512;
const MAX_MESH_BYTES: usize = 96 << 20;

type M34 = [[f32; 4]; 3];
const IDENTITY: M34 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

fn compose(a: &M34, b: &M34) -> M34 {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c] + if c == 3 { a[r][3] } else { 0.0 }
        })
    })
}

fn apply(m: &M34, p: P3) -> P3 {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

/// Moved, then turned about x, y and z in degrees as three.js does, then scaled.
fn placed(position: P3, rotation: P3, scale: P3) -> M34 {
    let [(sx, cx), (sy, cy), (sz, cz)] = rotation.map(|d| d.to_radians().sin_cos());
    let r = [
        [cy * cz, -cy * sz, sy],
        [cx * sz + sx * cz * sy, cx * cz - sx * sz * sy, -sx * cy],
        [sx * sz - cx * cz * sy, sx * cz + cx * sz * sy, cx * cy],
    ];
    std::array::from_fn(|k| [r[k][0] * scale[0], r[k][1] * scale[1], r[k][2] * scale[2], position[k]])
}

pub fn linear(c: [f32; 4]) -> [f32; 4] {
    [c[0].powf(2.2), c[1].powf(2.2), c[2].powf(2.2), c[3]]
}

#[derive(Clone, Debug)]
struct Motion {
    position: [Num; 3],
    rotation: [Num; 3],
    scale: [Num; 3],
}

impl Motion {
    fn at(&self, vars: &Vars) -> M34 {
        let get = |n: &[Num; 3]| [n[0].at(vars), n[1].at(vars), n[2].at(vars)];
        placed(get(&self.position), get(&self.rotation), get(&self.scale))
    }
}

#[derive(Clone, Debug)]
struct Material {
    colors: Vec<[f32; 4]>,
    turns: Option<([f32; 4], Num)>,
    light: Num,
    /// The part of the frame that stays whole around the person: left, top, right and bottom, 0..1.
    keep: Option<[f32; 4]>,
    edge: Option<[f32; 4]>,
    metalness: Num,
    roughness: Num,
    emissive: Num,
    clearcoat: Num,
    glass: Num,
    opacity: Num,
    grain: f32,
    grain_size: f32,
    picture: Option<String>,
    shader: Option<u64>,
}

struct Lettering {
    runs: Vec<Run>,
    style: TextStyle,
    size: f32,
    max_width: Option<f32>,
    depth: f32,
    bevel: f32,
    value: Option<(Num, Num, NumFmt)>,
    /// The line is as wide as this.
    width: Option<f32>,
    /// The letters of each string it has shown: their bodies and where they stand.
    laid: Mutex<HashMap<String, Arc<Vec<Letter>>>>,
}

struct Letter {
    mesh: Arc<Mesh>,
    at: [f32; 2],
    color: usize,
}

enum Kind {
    Group,
    /// A box of any size: one mesh of its corners, pulled apart in the shader.
    Box {
        corners: Arc<Mesh>,
        size: Box<[Num; 3]>,
        own: f32,
    },
    Person(Arc<Mesh>),
    Mesh(Arc<Mesh>),
    /// A body whose measures differ between copies or change.
    Varied(Box<Measured>),
    Surface {
        at: Box<[Num; 3]>,
        cells: usize,
    },
    Text(Box<Lettering>),
}

/// What a body is, without its measures.
enum Shape {
    Plane,
    Sphere,
    Capsule,
    Cylinder,
    Cone,
    Torus,
    Extrude(String),
    Tube(Vec<P3>, bool),
}

/// A shape's measures as written: radius, radiusTop, height, tube, depth and bevel, then the sides of its size.
struct Measured {
    shape: Shape,
    dims: [Option<Num>; 6],
    sides: Vec<Num>,
}

impl Measured {
    fn at(&self, vars: &Vars, rounded: bool) -> Result<Arc<Mesh>, String> {
        // Copies of nearly one size share a body, so a crowd or a growing one makes a few dozen, not thousands.
        let near = |v: f32| {
            if !rounded || v <= 0.0 {
                return v;
            }
            let step = v.log2().floor().exp2() / 32.0;
            (v / step).round() * step
        };
        let names = ["radius", "radiusTop", "height", "tube", "depth", "bevel"];
        let mut given = [None; 6];
        for (k, dim) in self.dims.iter().enumerate() {
            let Some(dim) = dim else { continue };
            let v = near(dim.at(vars));
            if !rounded && !(0.0..=1000.0).contains(&v) {
                return Err(format!("{} is 0 to 1000", names[k]));
            }
            given[k] = Some(v.clamp(0.0, 1000.0));
        }
        let side = |k: usize, default: f32| {
            self.sides.get(k).or(self.sides.first()).map_or(default, |v| near(v.at(vars)).clamp(0.0, 1000.0))
        };
        let [radius, top, height, tube, depth, bevel] = given;
        let (r, h) = (radius.unwrap_or(0.5), height.unwrap_or(1.0));
        Ok(match &self.shape {
            Shape::Plane => {
                let (w, h) = (side(0, 1.0), side(1, side(0, 1.0)));
                made(("plane", bits(&[w, h])), || mesh::plane(w, h))
            }
            Shape::Sphere => made(("sphere", r.to_bits()), || mesh::lathe(&mesh::capsule(r, 0.0), mesh::around(r))),
            Shape::Capsule => made(("capsule", bits(&[r, h])), || mesh::lathe(&mesh::capsule(r, h), mesh::around(r))),
            Shape::Cylinder | Shape::Cone => {
                let top = top.unwrap_or(if matches!(self.shape, Shape::Cone) { 0.0 } else { r });
                let bevel = bevel.unwrap_or(h.min(r) * 0.06);
                made(("cylinder", bits(&[top, r, h, bevel])), || {
                    mesh::lathe(&mesh::cylinder(top, r, h, bevel), mesh::around(top.max(r)))
                })
            }
            Shape::Torus => {
                let tube = tube.unwrap_or(r * 0.3);
                made(("torus", bits(&[r, tube])), || mesh::torus(r, tube))
            }
            Shape::Extrude(d) => {
                let across = side(0, 2.0).max(0.001);
                let (depth, bevel) = (depth.unwrap_or(across * 0.2), bevel.unwrap_or(across * 0.02));
                if !rounded {
                    drawn(d, across)?;
                }
                made(("extrude", d, bits(&[across, depth, bevel])), || {
                    mesh::extrude(&drawn(d, across).unwrap_or_default(), depth, bevel, 4)
                })
            }
            Shape::Tube(path, closed) => {
                let thick = radius.unwrap_or(0.1);
                made(("tube", bits(path.as_flattened()), thick.to_bits(), closed), || mesh::tube(path, thick, *closed))
            }
        })
    }
}

struct Object {
    name: String,
    kind: Kind,
    count: usize,
    motion: Motion,
    each: Option<Motion>,
    material: Material,
    points: Option<Vec<(P3, [f32; 2])>>,
    look: Option<[Num; 3]>,
    shown: Option<Num>,
    stand: bool,
    shadow: bool,
    /// How much the shades of its copies differ.
    vary: Option<f64>,
    children: Vec<Object>,
}

struct Camera {
    position: [Num; 3],
    target: [Num; 3],
    fov: Num,
    roll: Num,
    focus: Option<Num>,
    aperture: Num,
}

struct Lamp {
    kind: LampKind,
    position: [Num; 3],
    target: [Num; 3],
    color: [f32; 4],
    turns: Option<([f32; 4], Num)>,
    intensity: Num,
    angle: Num,
    soft: f32,
    haze: Num,
    shadow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LampKind {
    Directional,
    Spot,
    Point,
}

struct Plane {
    at: Num,
    color: Option<[f32; 4]>,
    strength: Num,
    size: Option<f32>,
    roughness: f32,
}

/// A scene's `three`, checked, with its bodies made.
pub struct Built {
    camera: Camera,
    lamps: Vec<Lamp>,
    env: Env,
    floor: Option<Plane>,
    wall: Option<Plane>,
    background: Option<([f32; 4], Num)>,
    background_turns: Option<([f32; 4], Num)>,
    dim: Num,
    glow: Num,
    vignette: f32,
    opacity: Num,
    view: [f32; 4],
    feather: f32,
    objects: Vec<Object>,
    end: f64,
    pub shaders: Vec<(u64, Arc<str>)>,
    /// Pictures its materials show.
    pub pictures: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Env {
    pub top: [f32; 4],
    pub side: [f32; 4],
    pub bottom: [f32; 4],
    /// Light along the edges of bodies, and its strength.
    pub rim: [f32; 4],
    pub intensity: Num,
    pub footage: f32,
    pub shade: f32,
    pub boxes: Vec<SoftBox>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftBox {
    pub dir: P3,
    /// Half its width and height as seen from the scene, as tangents.
    pub half: [f32; 2],
    pub color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Instance {
    pub opens: M34,
    pub closes: M34,
    pub color: [f32; 4],
    pub edge: [f32; 4],
    pub mat: [f32; 4],
    pub more: [f32; 4],
    /// How far each corner of a box is pulled out, and half its width for its picture.
    pub pull: [f32; 4],
}

pub struct Batch {
    pub mesh: Arc<Mesh>,
    pub first: u32,
    pub count: u32,
    pub picture: Option<String>,
    pub shader: Option<u64>,
    pub layer: Layering,
    pub shadow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layering {
    Solid,
    Glass,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub position: P3,
    pub target: P3,
    pub fov: f32,
    pub roll: f32,
    pub focus: f32,
    pub aperture: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub kind: LampKind,
    pub position: P3,
    pub target: P3,
    pub color: [f32; 3],
    /// Degrees across the whole cone.
    pub angle: f32,
    pub soft: f32,
    pub haze: f32,
    pub shadow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Catcher {
    pub at: f32,
    pub color: Option<[f32; 4]>,
    pub strength: f32,
    pub size: f32,
    pub roughness: f32,
}

/// One moment of a 3D scene, ready to draw.
pub struct Frame {
    pub batches: Vec<Batch>,
    pub instances: Vec<Instance>,
    /// When the shutter opens and when it closes.
    pub eyes: [Eye; 2],
    pub lights: Vec<Light>,
    pub env: Env,
    pub env_intensity: f32,
    pub floor: Option<Catcher>,
    pub wall: Option<Catcher>,
    pub background: [f32; 4],
    pub dim: f32,
    pub glow: f32,
    /// How much the corners of a scene with a background of its own darken.
    pub vignette: f32,
    pub opacity: f32,
    pub view: [f32; 4],
    pub feather: f32,
    pub seconds: f32,
    pub centre: P3,
    pub radius: f32,
    pub shaders: Vec<(u64, Arc<str>)>,
    pub pictures: HashMap<String, Arc<Picture>>,
    /// The scene's 2D picture and its place in the layer: left, top, width and height, 0..1.
    pub overlay: Option<(crate::gpu::Image, [f32; 4])>,
    /// Each text and the person, by id or words, with the box around it in the scene.
    pub marks: Vec<Mark>,
    /// Some of the scene is left out: it asked for more than a frame may hold.
    pub over: bool,
    /// Pictures averaged for this frame.
    pub samples: u32,
    /// Pixels along a side of its shadow maps.
    pub shadow_side: u32,
    /// The share of the view's sides it is drawn at; the layer shows it at full size.
    pub detail: f32,
}

impl Light {
    /// Whether it gives any light; one turned off is drawn as if it were not there.
    fn shines(&self) -> bool {
        self.color.iter().any(|c| *c != 0.0)
    }
}

impl Frame {
    /// Whether what hides a body from the sky shows on anything.
    fn sky_shades(&self) -> bool {
        let caught = self.floor.is_some() || self.wall.is_some();
        let lit = self.env_intensity > 0.0 || self.env.rim[3] > 0.0;
        let bodies = self.batches.iter().any(|b| b.picture.as_deref() != Some(PERSON));
        self.env.shade > 0.0 && (caught || lit && bodies)
    }

    /// Whether no shadow, beam or lens makes the samples of the frame differ, as in a scene of glowing flat colours.
    fn is_flatly_lit(&self) -> bool {
        let shaded = self.env.shade > 0.0 && (self.env_intensity > 0.0 || self.floor.is_some() || self.wall.is_some());
        !shaded && !self.lights.iter().any(Light::shines) && self.eyes.iter().all(|eye| eye.aperture <= 0.0)
    }
}

/// The picture of the person cut out of the main footage, as a material names it.
pub const PERSON: &str = "@person";
/// How much wider and higher than the frame that picture is.
pub const PERSON_ROOM: f32 = 1.4;

fn turned(from: [f32; 4], turns: &Option<([f32; 4], Num)>, vars: &Vars) -> [f32; 4] {
    let Some((to, mix)) = turns else { return from };
    let k = mix.at(vars).clamp(0.0, 1.0);
    std::array::from_fn(|c| from[c] + (to[c] - from[c]) * k)
}

struct Maker<'a> {
    canvas: [f32; 2],
    clock: Clock<'a>,
    theme: &'a Theme,
    fonts: &'a mut Fonts,
    objects: usize,
    shaders: Vec<(u64, Arc<str>)>,
    pictures: Vec<String>,
}

/// Bodies made so far, by what they are made of, so the letters and boxes of a scene are built once.
struct Meshes {
    made: HashMap<u64, (Arc<Mesh>, u64)>,
    bytes: usize,
    clock: u64,
}

static MESHES: std::sync::LazyLock<Mutex<Meshes>> =
    std::sync::LazyLock::new(|| Mutex::new(Meshes { made: HashMap::new(), bytes: 0, clock: 0 }));

fn made(key: impl Hash, make: impl FnOnce() -> Mesh) -> Arc<Mesh> {
    let mut h = std::hash::DefaultHasher::new();
    key.hash(&mut h);
    let key = h.finish();
    {
        let mut meshes = MESHES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        meshes.clock += 1;
        let now = meshes.clock;
        if let Some((mesh, used)) = meshes.made.get_mut(&key) {
            *used = now;
            return mesh.clone();
        }
    }
    let mesh = Arc::new(make());
    let mut meshes = MESHES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = meshes.clock;
    if let Some((before, _)) = meshes.made.insert(key, (mesh.clone(), now)) {
        meshes.bytes -= before.bytes();
    }
    meshes.bytes += mesh.bytes();
    while meshes.made.len() > MAX_MESHES || (meshes.bytes > MAX_MESH_BYTES && meshes.made.len() > 1) {
        let Some(oldest) = meshes.made.iter().filter(|(k, _)| **k != key).min_by_key(|(_, m)| m.1).map(|(k, _)| *k)
        else {
            break;
        };
        if let Some((gone, _)) = meshes.made.remove(&oldest) {
            meshes.bytes -= gone.bytes();
        }
    }
    mesh
}

fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|v| v.to_bits()).collect()
}

impl Maker<'_> {
    fn num(&self, spec: &Option<NumSpec>, default: f64) -> Result<Num, String> {
        spec.as_ref().map_or(Ok(Num::Const(default)), |s| Num::of(s, &self.clock))
    }

    /// Three numbers, or one for all when `alike`.
    fn three(&self, spec: &Option<Sides>, default: [f64; 3], name: &str) -> Result<[Num; 3], String> {
        match spec {
            None => Ok(default.map(Num::Const)),
            Some(Sides::One(one)) if name == "scale" => {
                let n = Num::of(one, &self.clock)?;
                Ok([n.clone(), n.clone(), n])
            }
            Some(Sides::One(_)) => Err(format!("{name} is [x, y, z]")),
            Some(Sides::Each(all)) => {
                let [x, y, z] = &all[..] else { return Err(format!("{name} is [x, y, z]")) };
                Ok([Num::of(x, &self.clock)?, Num::of(y, &self.clock)?, Num::of(z, &self.clock)?])
            }
        }
    }

    fn motion(&self, spec: &MotionSpec) -> Result<Motion, String> {
        Ok(Motion {
            position: self.three(&spec.position, [0.0; 3], "position")?,
            rotation: self.three(&spec.rotation, [0.0; 3], "rotation")?,
            scale: self.three(&spec.scale, [1.0; 3], "scale")?,
        })
    }

    fn color(&self, text: &str) -> Result<[f32; 4], String> {
        parse_color(text, self.theme).map(linear)
    }

    fn turns(&self, to: &Option<String>, mix: &Option<NumSpec>) -> Result<Option<([f32; 4], Num)>, String> {
        match (to, mix) {
            (None, None) => Ok(None),
            (Some(to), Some(mix)) => Ok(Some((self.color(to)?, Num::of(mix, &self.clock)?))),
            _ => Err("colorTo and colorMix go together".into()),
        }
    }

    fn material(&mut self, spec: &ObjectSpec) -> Result<Material, String> {
        let colors = match (&spec.colors, &spec.color) {
            (Some(list), _) if !list.is_empty() => list.iter().map(|c| self.color(c)).collect::<Result<_, _>>()?,
            (_, Some(c)) => vec![self.color(c)?],
            _ => vec![self.color("text")?],
        };
        let shader = match &spec.shader {
            None => None,
            Some(source) => {
                draw::check_shader(source).map_err(|why| format!("shader: {why}"))?;
                let mut h = std::hash::DefaultHasher::new();
                source.hash(&mut h);
                let key = h.finish();
                if !self.shaders.iter().any(|(k, _)| *k == key) {
                    self.shaders.push((key, source.as_str().into()));
                }
                Some(key)
            }
        };
        if let Some(id) = &spec.map
            && !self.pictures.contains(id)
        {
            self.pictures.push(id.clone());
        }
        let glassy = spec.glass.is_some();
        Ok(Material {
            colors,
            turns: self.turns(&spec.color_to, &spec.color_mix)?,
            light: self.num(&spec.light, 0.7)?,
            keep: spec.keep,
            edge: spec.side_color.as_deref().map(|c| self.color(c)).transpose()?,
            metalness: self.num(&spec.metalness, 0.0)?,
            roughness: self.num(&spec.roughness, 0.45)?,
            emissive: self.num(&spec.emissive, 0.0)?,
            clearcoat: self.num(&spec.clearcoat, if glassy { 0.0 } else { 0.3 })?,
            glass: self.num(&spec.glass, 0.0)?,
            opacity: self.num(&spec.opacity, 1.0)?,
            grain: spec.grain.unwrap_or(if glassy { 0.0 } else { 0.05 }).clamp(0.0, 2.0),
            grain_size: 1.0 / spec.grain_size.unwrap_or(0.035).clamp(0.001, 10.0),
            picture: if spec.kind == "person" { Some(PERSON.into()) } else { spec.map.clone() },
            shader,
        })
    }

    fn objects(&mut self, specs: &[serde_json::Value], path: &str, depth: usize) -> Result<Vec<Object>, String> {
        if depth > MAX_NESTING {
            return Err(format!("{path}: groups nest at most {MAX_NESTING} deep"));
        }
        let mut made = Vec::with_capacity(specs.len());
        let mut wrong = Vec::new();
        for (k, spec) in specs.iter().enumerate() {
            let path = format!("{path}[{k}]");
            let object = spec::read::<ObjectSpec>(spec, &path).and_then(|spec| {
                let named = spec.id.as_ref().map(|id| format!(" (id \"{id}\")")).unwrap_or_default();
                self.object(&spec, &path, depth)
                    .map_err(|why| if why.starts_with("three.") { why } else { format!("{path}{named}: {why}") })
            });
            match object {
                Ok(object) => made.push(object),
                // All that is wrong at once, so it is put right in one step.
                Err(why) if wrong.len() < 6 => wrong.push(why),
                Err(_) => {}
            }
        }
        if wrong.is_empty() { Ok(made) } else { Err(wrong.join("; ")) }
    }

    fn object(&mut self, spec: &ObjectSpec, path: &str, depth: usize) -> Result<Object, String> {
        self.objects += 1;
        if self.objects > MAX_OBJECTS {
            return Err(format!("a scene holds at most {MAX_OBJECTS} objects; repeat one with count instead"));
        }
        let material = self.material(spec)?;
        let kind = self.body(spec)?;
        let points = spec.points.as_ref().map(|p| self.points(p, spec.count)).transpose()?;
        let count = points.as_ref().map_or(spec.count.unwrap_or(1), Vec::len);
        if !(1..=MAX_COUNT).contains(&count) {
            return Err(format!("count is 1 to {MAX_COUNT}"));
        }
        if spec.each.is_some() && !matches!(kind, Kind::Text(_)) {
            return Err("each moves the letters of a text; use count and expressions of i for copies".into());
        }
        let words = || spec.text.as_ref().or(spec.id.as_ref()).cloned().unwrap_or_else(|| spec.kind.clone());
        Ok(Object {
            name: spec.id.clone().unwrap_or_else(words),
            kind,
            count,
            motion: self.motion(&MotionSpec {
                position: spec.position.clone(),
                rotation: spec.rotation.clone(),
                scale: spec.scale.clone(),
            })?,
            each: spec.each.as_ref().map(|m| self.motion(m)).transpose()?,
            material,
            points,
            look: spec.look_at.is_some().then(|| self.three(&spec.look_at, [0.0; 3], "lookAt")).transpose()?,
            shown: spec.shown.as_ref().map(|s| Num::of(s, &self.clock)).transpose()?,
            stand: spec.stand.unwrap_or(false),
            shadow: spec.shadow.unwrap_or(true),
            // A crowd in one shade reads as a stamp.
            vary: spec.vary.map(|v| v.clamp(0.0, 1.0)).or((count >= 20).then_some(0.4)),
            children: self.objects(&spec.children, &format!("{path}.children"), depth + 1)?,
        })
    }

    fn points(&mut self, spec: &Points, count: Option<usize>) -> Result<Vec<(P3, [f32; 2])>, String> {
        if let Some([w, h]) = spec.tiles {
            let (rows, columns) = (spec.rows.unwrap_or(8).clamp(1, 60), spec.columns.unwrap_or(4).clamp(1, 60));
            if !(0.01..=1000.0).contains(&w) || !(0.01..=1000.0).contains(&h) {
                return Err("points.tiles is [width, height]".into());
            }
            let (gap, uneven) = (spec.gap.unwrap_or(0.08).clamp(0.0, 10.0), spec.uneven.unwrap_or(0.5).clamp(0.0, 1.0));
            return Ok(mesh::tiles([w, h], rows, columns, gap, uneven));
        }
        let count = count.unwrap_or(1000).clamp(1, MAX_COUNT);
        let shapes = match (&spec.text, &spec.d) {
            (Some(text), None) => {
                let style = style(spec.font.as_deref().unwrap_or(&self.theme.font), "center", self.fonts)?;
                let run = Run { text: text.clone(), color: [1.0; 4], weight: spec.weight.unwrap_or(800) };
                let laid = lay_out(self.fonts, &[run], &style, f32::MAX / 4.0, None);
                let k = spec.size.unwrap_or(3.0) / EM;
                let mut all = Vec::new();
                for g in &laid.glyphs {
                    for shape in outline(self.fonts, &g.glyph) {
                        let x = g.glyph.x + g.dx - laid.w / 2.0;
                        let y = laid.h / 2.0 - g.baseline;
                        let moved = |c: Vec<[f32; 2]>| c.iter().map(|p| [(p[0] + x) * k, (p[1] + y) * k]).collect();
                        all.push(shape.into_iter().map(moved).collect::<Vec<Vec<[f32; 2]>>>());
                    }
                }
                all
            }
            (None, Some(d)) => drawn(d, spec.size.unwrap_or(3.0))?,
            _ => return Err("points come from tiles, a text or a d".into()),
        };
        Ok(mesh::scatter(&shapes, count).into_iter().map(|p| (p, [0.0; 2])).collect())
    }

    fn body(&mut self, spec: &ObjectSpec) -> Result<Kind, String> {
        let sides = match &spec.size {
            None => Vec::new(),
            Some(Sides::One(v)) => vec![Num::of(v, &self.clock)?],
            Some(Sides::Each(all)) => all.iter().map(|v| Num::of(v, &self.clock)).collect::<Result<_, _>>()?,
        };
        let num = |v: &Option<NumSpec>| v.as_ref().map(|v| Num::of(v, &self.clock)).transpose();
        let dims = [
            num(&spec.radius)?,
            num(&spec.radius_top)?,
            num(&spec.height)?,
            num(&spec.tube)?,
            num(&spec.depth)?,
            num(&spec.bevel)?,
        ];
        let plain = Vars { end: self.clock.duration, n: 1.0, ..Default::default() };
        let positive = |v: f32, name: &str| {
            if v.is_finite() && (0.0..=1000.0).contains(&v) { Ok(v) } else { Err(format!("{name} is 0 to 1000")) }
        };
        let dim = |k: usize, name: &str| dims[k].as_ref().map(|v| positive(v.at(&plain), name)).transpose();
        let shape = match spec.kind.as_str() {
            "plane" => Some(Shape::Plane),
            "sphere" => Some(Shape::Sphere),
            "capsule" => Some(Shape::Capsule),
            "cylinder" => Some(Shape::Cylinder),
            "cone" => Some(Shape::Cone),
            "torus" => Some(Shape::Torus),
            "extrude" => Some(Shape::Extrude(spec.d.clone().ok_or("extrude needs d, an SVG path")?)),
            "tube" => {
                let path = self.path(spec, 3, "tube needs path, the points it runs through as [[x, y, z], …]")?;
                Some(Shape::Tube(path, spec.closed.unwrap_or(false)))
            }
            _ => None,
        };
        if let Some(shape) = shape {
            let varied = !dims.iter().flatten().chain(&sides).all(Num::constant);
            let body = Measured { shape, dims, sides };
            let first = body.at(&plain, false);
            if varied {
                if let Shape::Extrude(d) = &body.shape {
                    drawn(d, 2.0)?;
                }
                return Ok(Kind::Varied(Box::new(body)));
            }
            let mesh = first?;
            if mesh.vertices.len() > mesh::MAX_VERTICES {
                return Err("the body has too many points".into());
            }
            return Ok(Kind::Mesh(mesh));
        }
        let size = |k: usize, default: f32| sides.get(k).map_or(default, |v| v.at(&plain));
        let kind = match spec.kind.as_str() {
            "group" => Kind::Group,
            "text" => {
                if !sides.iter().chain(dims.iter().flatten()).all(Num::constant) {
                    return Err("a text's size, depth and bevel are plain numbers; change it with scale".into());
                }
                let size = size(0, 1.5);
                let bevel = dim(5, "bevel")?.unwrap_or(size * 0.022);
                Kind::Text(Box::new(self.lettering(spec, size, dim(4, "depth")?, bevel)?))
            }
            "box" => {
                let side = |k: usize| sides.get(k).or(sides.first()).cloned().unwrap_or(Num::Const(1.0));
                let size = [side(0), side(1), side(2)];
                let least = size.iter().filter(|n| n.constant()).map(|n| n.at(&plain)).fold(f32::MAX, f32::min);
                let bevel = dim(5, "bevel")?.unwrap_or(if least < f32::MAX { least * 0.08 } else { 0.05 });
                let corner = dim(0, "radius")?.unwrap_or(bevel * 1.5);
                let own = 2.0 * corner.max(bevel) + bevel + 0.002;
                let corners = made(("box", bits(&[bevel, corner])), || {
                    let ring = mesh::rounded(own - bevel, own - bevel, corner);
                    mesh::extrude(&[vec![ring]], 2.0 * bevel + 0.002, bevel, 4)
                });
                Kind::Box { corners, size: Box::new(size), own }
            }
            "person" => {
                let [w, h] = self.canvas.map(|v| v / self.canvas[0].min(self.canvas[1]) * VIEW * PERSON_ROOM);
                Kind::Person(made(("person", bits(&[w, h])), || mesh::plane(w, h)))
            }
            "lathe" => {
                let path =
                    self.path(spec, 2, "lathe needs path, its profile as [[radius, y], …] from top to bottom")?;
                let profile: Vec<[f32; 2]> = path.iter().map(|p| [p[0].max(0.0), p[1]]).collect();
                Kind::Mesh(made(("lathe", bits(profile.as_flattened())), || {
                    mesh::lathe(&profile, mesh::around(profile.iter().fold(0.0, |m, p| p[0].max(m))))
                }))
            }
            "surface" => {
                let at = spec.surface.as_ref().ok_or("surface needs surface: [x, y, z] as expressions of u and v")?;
                let [x, y, z] = &at[..] else { return Err("surface is [x, y, z]".into()) };
                let at = [Num::of(x, &self.clock)?, Num::of(y, &self.clock)?, Num::of(z, &self.clock)?];
                let cells = spec.cells.unwrap_or(64).clamp(2, 200);
                if at.iter().any(Num::timed) {
                    Kind::Surface { at: Box::new(at), cells }
                } else {
                    Kind::Mesh(Arc::new(formula(&at, cells, &Vars { end: self.clock.duration, ..Default::default() })))
                }
            }
            other => {
                return Err(format!(
                    "unknown type \"{other}\" (group, person, text, box, plane, sphere, capsule, cylinder, cone, torus, extrude, \
                     lathe, tube, surface)"
                ));
            }
        };
        if let Kind::Mesh(mesh) = &kind
            && mesh.vertices.len() > mesh::MAX_VERTICES
        {
            return Err("the body has too many points".into());
        }
        Ok(kind)
    }

    fn path(&self, spec: &ObjectSpec, wide: usize, missing: &str) -> Result<Vec<P3>, String> {
        let path = spec.path.as_ref().filter(|p| (2..=256).contains(&p.len())).ok_or(missing)?;
        path.iter()
            .map(|p| {
                if p.len() != wide || p.iter().any(|v| !v.is_finite() || v.abs() > 1000.0) {
                    return Err(missing.to_owned());
                }
                Ok([p[0], p[1], p.get(2).copied().unwrap_or(0.0)])
            })
            .collect()
    }

    fn lettering(&mut self, spec: &ObjectSpec, size: f32, depth: Option<f32>, bevel: f32) -> Result<Lettering, String> {
        if !(0.05..=100.0).contains(&size) {
            return Err("a text's size is 0.05 to 100".into());
        }
        let family = spec.font.clone().unwrap_or_else(|| self.theme.font.clone());
        let weight = spec.weight.unwrap_or(800);
        let value = match &spec.value {
            None => None,
            Some(value) => Some((
                Num::of(value, &self.clock)?,
                self.num(&spec.count_up, 1.0)?,
                NumFmt {
                    decimals: spec.decimals.unwrap_or(0).min(6),
                    separator: spec.separator.clone().unwrap_or_else(|| self.theme.separator.clone()),
                    prefix: spec.prefix.clone().unwrap_or_default(),
                    suffix: spec.suffix.clone().unwrap_or_default(),
                },
            )),
        };
        let text = spec.text.clone().unwrap_or_default();
        if value.is_none() && text.trim().is_empty() {
            return Err("a text needs text or value".into());
        }
        if text.chars().count() > 200 {
            return Err("a 3D text has at most 200 characters".into());
        }
        let mut style = style(&family, spec.align.as_deref().unwrap_or("center"), self.fonts)?;
        style.tnum = value.is_some();
        style.tracking = spec.tracking.unwrap_or(0.0).clamp(-0.5, 2.0);
        style.line_height = spec.line_height.unwrap_or(1.05).clamp(0.5, 4.0);
        let lettering = Lettering {
            runs: vec![Run { text, color: [1.0; 4], weight }],
            style,
            size,
            max_width: spec.max_width,
            width: spec.width,
            depth: depth.unwrap_or(size * 0.25).clamp(0.001, 100.0),
            bevel,
            value,
            laid: Mutex::default(),
        };
        if lettering.value.is_none() {
            lettering.letters(self.fonts, &lettering.runs[0].text);
        }
        Ok(lettering)
    }

    fn camera(&self, spec: &CameraSpec) -> Result<Camera, String> {
        let far = VIEW as f64 / 2.0 / (FOV as f64 / 2.0).to_radians().tan();
        Ok(Camera {
            position: self.three(&spec.position, [0.0, 0.0, far], "camera.position")?,
            target: self.three(&spec.target, [0.0; 3], "camera.target")?,
            fov: self.num(&spec.fov, FOV as f64)?,
            roll: self.num(&spec.roll, 0.0)?,
            focus: spec.focus.as_ref().map(|s| Num::of(s, &self.clock)).transpose()?,
            aperture: self.num(&spec.aperture, 0.0)?,
        })
    }

    fn lamp(&self, spec: &LightSpec) -> Result<Lamp, String> {
        let kind = match spec.kind.as_str() {
            "directional" => LampKind::Directional,
            "spot" => LampKind::Spot,
            "point" => LampKind::Point,
            other => return Err(format!("unknown light \"{other}\" (directional, spot, point)")),
        };
        Ok(Lamp {
            kind,
            position: self.three(&spec.position, [-4.0, 7.0, 8.0], "position")?,
            target: self.three(&spec.target, [0.0; 3], "target")?,
            color: self.color(spec.color.as_deref().unwrap_or("white"))?,
            turns: self.turns(&spec.color_to, &spec.color_mix)?,
            intensity: self.num(&spec.intensity, 1.0)?,
            angle: self.num(&spec.angle, 30.0)?,
            soft: spec.soft.unwrap_or(if kind == LampKind::Directional { 1.2 } else { 0.3 }).clamp(0.0, 20.0),
            haze: self.num(&spec.haze, 0.0)?,
            shadow: spec.shadow.unwrap_or(kind != LampKind::Point),
        })
    }

    fn env(&self, spec: &EnvSpec) -> Result<Env, String> {
        let color = |c: &Option<String>, default: &str| self.color(c.as_deref().unwrap_or(default));
        let boxes = match &spec.boxes {
            Some(list) => list
                .iter()
                .map(|b| {
                    let color = self.color(b.color.as_deref().unwrap_or("white"))?;
                    let strength = b.intensity.unwrap_or(2.0).clamp(0.0, 50.0);
                    let far = length(b.position).max(1e-3);
                    Ok(SoftBox {
                        dir: unit(b.position),
                        half: b.size.map(|s| (s / 2.0 / far).clamp(0.01, 10.0)),
                        color: [color[0] * strength, color[1] * strength, color[2] * strength],
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
            None => studio(),
        };
        if boxes.len() > MAX_BOXES {
            return Err(format!("env.boxes holds at most {MAX_BOXES}"));
        }
        Ok(Env {
            top: color(&spec.top, "#8E98A8")?,
            side: color(&spec.side, "#4A4E58")?,
            bottom: color(&spec.bottom, "#2A2622")?,
            rim: {
                let (tint, strength) = match &spec.rim {
                    Some(spec::Rim::Color(tint)) => (tint.as_str(), None),
                    Some(spec::Rim::Strength(v)) => ("#DCE6FF", Some(*v)),
                    None => ("#DCE6FF", None),
                };
                let [r, g, b, _] = self.color(tint)?;
                [r, g, b, spec.rim_intensity.or(strength).unwrap_or(0.7).clamp(0.0, 10.0)]
            },
            intensity: self.num(&spec.intensity, 1.0)?,
            footage: spec.footage.unwrap_or(0.45).clamp(0.0, 1.0),
            shade: spec.shade.unwrap_or(0.85).clamp(0.0, 1.0),
            boxes,
        })
    }

    fn plane(&self, spec: &Option<PlaneSpec>) -> Result<Option<Plane>, String> {
        let full = match spec {
            None => return Ok(None),
            Some(PlaneSpec::At(at)) => {
                spec::PlaneFull { at: at.clone(), color: None, shadow: None, size: None, roughness: None }
            }
            Some(PlaneSpec::Full(full)) => full.clone(),
        };
        Ok(Some(Plane {
            at: Num::of(&full.at, &self.clock)?,
            color: full.color.as_deref().map(|c| self.color(c)).transpose()?,
            strength: self.num(&full.shadow, 0.6)?,
            size: full.size,
            roughness: full.roughness.unwrap_or(0.5).clamp(0.05, 1.0),
        }))
    }
}

/// Two large lamps and a strip behind, as a product is lit in a studio.
fn studio() -> Vec<SoftBox> {
    let lamp =
        |at: P3, half: [f32; 2], k: f32, tint: [f32; 3]| SoftBox { dir: unit(at), half, color: tint.map(|c| c * k) };
    vec![
        lamp([-0.75, 0.75, 0.7], [0.55, 0.38], 3.4, [1.0, 0.97, 0.92]),
        lamp([1.0, 0.15, 0.35], [0.16, 0.9], 2.6, [0.86, 0.93, 1.0]),
        lamp([0.0, 1.0, -0.35], [1.1, 0.22], 2.8, [1.0, 1.0, 1.0]),
        lamp([-1.0, 0.0, -0.45], [0.14, 0.8], 2.0, [1.0, 0.94, 0.86]),
    ]
}

fn formula(at: &[Num; 3], cells: usize, vars: &Vars) -> Mesh {
    mesh::grid(cells, cells, mesh::FACE, |u, v| {
        let vars = Vars { u: u as f64, v: v as f64, ..*vars };
        [at[0].at(&vars), at[1].at(&vars), at[2].at(&vars)]
    })
}

/// Text is laid out this many u to the em, then scaled to its size.
const EM: f32 = 100.0;

fn style(family: &str, align: &str, fonts: &Fonts) -> Result<TextStyle, String> {
    if !fonts.families.iter().any(|f| f == family) {
        return Err(format!("unknown font \"{family}\" (fonts: {})", fonts.families.join(", ")));
    }
    Ok(TextStyle {
        family: family.to_owned(),
        size: EM,
        min_size: EM,
        max_lines: 20,
        tracking: 0.0,
        line_height: 1.05,
        align: match align {
            "left" => 0.0,
            "center" => 0.5,
            "right" => 1.0,
            other => return Err(format!("bad align \"{other}\" (left, center, right)")),
        },
        tnum: false,
        balance: false,
        ellipsis: false,
    })
}

/// A glyph's outlines at `EM`, y up from its baseline.
fn outline(fonts: &mut Fonts, glyph: &cosmic_text::LayoutGlyph) -> Vec<Vec<mesh::Contour>> {
    use cosmic_text::Command;
    let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
    let Some(commands) = fonts.swash.get_outline_commands_uncached(&mut fonts.fs, key) else { return Vec::new() };
    let mut path = kurbo::BezPath::new();
    for command in commands.iter() {
        match command {
            Command::MoveTo(a) => path.move_to((a.x as f64, a.y as f64)),
            Command::LineTo(a) => path.line_to((a.x as f64, a.y as f64)),
            Command::QuadTo(a, b) => path.quad_to((a.x as f64, a.y as f64), (b.x as f64, b.y as f64)),
            Command::CurveTo(a, b, c) => {
                path.curve_to((a.x as f64, a.y as f64), (b.x as f64, b.y as f64), (c.x as f64, c.y as f64))
            }
            Command::Close => path.close_path(),
        }
    }
    mesh::shapes(mesh::contours(&path, 0.05, false))
}

/// An SVG path centred on 0 with its longer side `across`, y up.
fn drawn(d: &str, across: f32) -> Result<Vec<Vec<mesh::Contour>>, String> {
    let path = kurbo::BezPath::from_svg(d).map_err(|e| format!("bad path d: {e}"))?;
    let b = kurbo::Shape::bounding_box(&path);
    let side = b.width().max(b.height());
    if !side.is_finite() || side <= 0.0 || path.elements().len() > 4000 {
        return Err("the path d is empty or too long".into());
    }
    let k = across as f64 / side;
    let centred = kurbo::Affine::scale(k) * kurbo::Affine::translate((-b.center().x, -b.center().y)) * path;
    let shapes = mesh::shapes(mesh::contours(&centred, across as f64 * 0.0006, true));
    if shapes.is_empty() { Err("the path d encloses nothing".into()) } else { Ok(shapes) }
}

impl Lettering {
    fn letters(&self, fonts: &mut Fonts, text: &str) -> Arc<Vec<Letter>> {
        if let Some(found) = self.laid.lock().unwrap().get(text) {
            return found.clone();
        }
        let runs = [Run { text: text.to_owned(), ..self.runs[0].clone() }];
        let avail = self.max_width.map_or(1e6, |w| w / self.size * EM);
        let tl = lay_out(fonts, &runs, &self.style, avail, None);
        // A word wider than the room it has gets smaller instead of running out of the picture.
        let fits = match self.width {
            Some(width) => width / self.size * EM / tl.w.max(1.0),
            None => (avail / tl.w.max(1.0)).min(1.0),
        };
        let k = self.size / EM * fits;
        let mut letters = Vec::new();
        for g in &tl.glyphs {
            let key = g.glyph.physical((0.0, 0.0), 1.0).cache_key;
            let what = ("letter", key.font_id, key.glyph_id, key.font_weight.0, bits(&[k, self.depth, self.bevel]));
            let mesh = made(what, || {
                let mut shapes = outline(fonts, &g.glyph);
                shapes.iter_mut().flatten().flatten().for_each(|p| *p = [p[0] * k, p[1] * k]);
                // Turned about its own middle.
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for p in shapes.iter().flatten().flatten() {
                    (lo, hi) = (lo.min(p[0]), hi.max(p[0]));
                }
                if lo <= hi {
                    shapes.iter_mut().flatten().flatten().for_each(|p| p[0] -= g.glyph.w * k / 2.0);
                }
                mesh::extrude(&shapes, self.depth, self.bevel, 5)
            });
            if mesh.indices.is_empty() {
                continue;
            }
            let x = (g.glyph.x + g.dx + g.glyph.w / 2.0 - tl.w / 2.0) * k;
            letters.push(Letter { mesh, at: [x, (tl.h / 2.0 - g.baseline) * k], color: letters.len() });
        }
        let letters = Arc::new(letters);
        let mut laid = self.laid.lock().unwrap();
        if laid.len() > 256 {
            laid.clear();
        }
        laid.insert(text.to_owned(), letters.clone());
        letters
    }
}

/// Reads a scene's `three`, refusing what it cannot draw with the path of what is wrong.
pub fn build(
    value: &serde_json::Value,
    theme: &Theme,
    cues: &BTreeMap<String, f64>,
    duration: f64,
    canvas: [f32; 2],
    fonts: &mut Fonts,
) -> Result<Built, String> {
    let spec: ThreeSpec = spec::read(value, "three")?;
    let camera: CameraSpec = spec::read(&spec.camera, "three.camera")?;
    let env: EnvSpec = spec::read(&spec.env, "three.env")?;
    let mut m = Maker {
        clock: Clock { cues, duration },
        canvas,
        theme,
        fonts,
        objects: 0,
        shaders: Vec::new(),
        pictures: Vec::new(),
    };
    let named = |name: &str| {
        let name = name.to_owned();
        move |why: String| format!("three.{name}: {why}")
    };
    let lamps = match &spec.lights {
        None => vec![LightSpec { kind: "directional".into(), ..Default::default() }],
        Some(list) => list
            .iter()
            .enumerate()
            .map(|(k, l)| spec::read(l, &format!("three.lights[{k}]")))
            .collect::<Result<_, _>>()?,
    };
    if lamps.len() > MAX_LIGHTS {
        return Err(format!("three.lights: at most {MAX_LIGHTS}"));
    }
    let lamps = lamps
        .iter()
        .enumerate()
        .map(|(k, l)| m.lamp(l).map_err(named(&format!("lights[{k}]"))))
        .collect::<Result<Vec<_>, _>>()?;
    let view = spec.view.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    if view[2] < 0.05 || view[3] < 0.05 || view.iter().any(|v| !v.is_finite() || !(-0.001..=1.001).contains(v)) {
        return Err("three.view is [left, top, width, height] as shares of the frame, 0 to 1".into());
    }
    let background = spec
        .background
        .as_deref()
        .map(|c| Ok::<_, String>((m.color(c)?, m.num(&spec.background_opacity, 1.0)?)))
        .transpose()
        .map_err(named("background"))?;
    let objects = m.objects(&spec.objects, "three.objects", 0)?;
    let built = Built {
        camera: m.camera(&camera).map_err(named("camera"))?,
        lamps,
        env: m.env(&env).map_err(named("env"))?,
        floor: m.plane(&spec.floor).map_err(named("floor"))?,
        wall: m.plane(&spec.wall).map_err(named("wall"))?,
        background,
        background_turns: m.turns(&spec.background_to, &spec.background_mix).map_err(named("background"))?,
        dim: m.num(&spec.dim, 0.0).map_err(named("dim"))?,
        glow: m.num(&spec.glow, 0.35).map_err(named("glow"))?,
        vignette: spec.vignette.unwrap_or(0.35).clamp(0.0, 1.0),
        opacity: m.num(&spec.opacity, 1.0).map_err(named("opacity"))?,
        view,
        feather: spec.feather.unwrap_or(0.0).clamp(0.0, 0.5),
        objects,
        end: duration,
        shaders: std::mem::take(&mut m.shaders),
        pictures: std::mem::take(&mut m.pictures),
    };
    for share in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let frame = built.frame(m.fonts, duration * share);
        if frame.over {
            return Err(format!(
                "three.objects: too much for one frame, which holds at most {MAX_INSTANCES} bodies, {MAX_TRIANGLES} \
                 triangles and {MAX_VISITS} copies and letters, those that show nothing included. Repeat fewer or simpler \
                 bodies"
            ));
        }
    }
    Ok(built)
}

type BatchKey = (Layering, u64, Option<String>, Option<u64>, bool);

/// Something of the scene that has to be seen: words, or the person.
#[derive(Clone, Debug)]
pub struct Mark {
    pub name: String,
    pub person: bool,
    pub corners: Vec<P3>,
    pub opacity: f32,
}

struct Gather<'a> {
    fonts: &'a mut Fonts,
    batches: BTreeMap<BatchKey, (Arc<Mesh>, Vec<Instance>)>,
    total: usize,
    marks: Vec<Mark>,
    low: P3,
    high: P3,
    visits: usize,
    triangles: usize,
    /// The scene asked for more than one frame may hold; the rest of it is left out.
    over: bool,
}

impl<'a> Gather<'a> {
    fn new(fonts: &'a mut Fonts) -> Self {
        Gather {
            fonts,
            batches: BTreeMap::new(),
            total: 0,
            marks: Vec::new(),
            low: [f32::MAX; 3],
            high: [f32::MIN; 3],
            visits: 0,
            triangles: 0,
            over: false,
        }
    }

    /// Whether a body of so many triangles still fits the frame.
    fn takes(&mut self, triangles: usize) -> bool {
        self.over |= self.total >= MAX_INSTANCES || self.triangles + triangles > MAX_TRIANGLES;
        !self.over
    }
}

impl Built {
    /// The scene `t` seconds in.
    pub fn frame(&self, fonts: &mut Fonts, t: f64) -> Frame {
        let opens = Vars { t, end: self.end, n: 1.0, ..Default::default() };
        let closes = Vars { t: t + SHUTTER, ..opens };
        let mut g = Gather::new(fonts);
        for object in &self.objects {
            object.gather([&IDENTITY, &IDENTITY], [opens, closes], &mut g);
        }
        let (centre, radius) = if g.low[0] <= g.high[0] {
            (mul(add(g.low, g.high), 0.5), (length(sub(g.high, g.low)) / 2.0).clamp(0.5, 400.0))
        } else {
            ([0.0; 3], 5.0)
        };
        let mut instances = Vec::with_capacity(g.total);
        let batches = g
            .batches
            .into_iter()
            .map(|((layer, _, picture, shader, shadow), (mesh, mut list))| {
                if layer == Layering::Clear {
                    list.sort_by(|a, b| a.opens[2][3].total_cmp(&b.opens[2][3]));
                }
                let first = instances.len() as u32;
                let count = list.len() as u32;
                instances.append(&mut list);
                Batch { mesh, first, count, picture, shader, layer, shadow }
            })
            .collect();
        let get = |n: &[Num; 3], v: &Vars| [n[0].at(v), n[1].at(v), n[2].at(v)];
        let eye = |v: &Vars| {
            let c = &self.camera;
            let (position, target) = (get(&c.position, v), get(&c.target, v));
            Eye {
                position,
                target,
                fov: c.fov.at(v).clamp(2.0, 120.0),
                roll: c.roll.at(v),
                focus: c.focus.as_ref().map_or(length(sub(target, position)), |f| f.at(v)).max(0.1),
                aperture: c.aperture.at(v).clamp(0.0, 5.0),
            }
        };
        let plane = |p: &Option<Plane>| {
            p.as_ref().map(|p| Catcher {
                at: p.at.at(&opens),
                color: p.color,
                strength: p.strength.at(&opens).clamp(0.0, 1.0),
                size: p.size.unwrap_or((radius * 3.0).max(VIEW * 1.5)).clamp(0.5, 500.0),
                roughness: p.roughness,
            })
        };
        Frame {
            batches,
            instances,
            eyes: [eye(&opens), eye(&closes)],
            lights: self
                .lamps
                .iter()
                .map(|l| {
                    let k = l.intensity.at(&opens).clamp(0.0, 100.0);
                    let color = turned(l.color, &l.turns, &opens);
                    Light {
                        kind: l.kind,
                        position: get(&l.position, &opens),
                        target: get(&l.target, &opens),
                        color: [color[0] * k, color[1] * k, color[2] * k],
                        angle: l.angle.at(&opens).clamp(1.0, 150.0),
                        soft: l.soft,
                        haze: l.haze.at(&opens).clamp(0.0, 10.0),
                        shadow: l.shadow,
                    }
                })
                .collect(),
            env: self.env.clone(),
            env_intensity: self.env.intensity.at(&opens).clamp(0.0, 20.0),
            floor: plane(&self.floor),
            wall: plane(&self.wall),
            background: self.background.as_ref().map_or([0.0; 4], |(c, a)| {
                let c = turned(*c, &self.background_turns, &opens);
                [c[0], c[1], c[2], c[3] * a.at(&opens).clamp(0.0, 1.0)]
            }),
            dim: self.dim.at(&opens).clamp(0.0, 1.0),
            glow: self.glow.at(&opens).clamp(0.0, 4.0),
            vignette: self.vignette,
            opacity: self.opacity.at(&opens).clamp(0.0, 1.0),
            view: self.view,
            feather: self.feather,
            seconds: t as f32,
            centre,
            radius,
            shaders: self.shaders.clone(),
            pictures: HashMap::new(),
            overlay: None,
            marks: g.marks,
            over: g.over,
            samples: 16,
            shadow_side: 2048,
            detail: 1.0,
        }
    }
}

impl Object {
    fn gather(&self, parents: [&M34; 2], vars: [Vars; 2], g: &mut Gather) {
        for i in 0..self.count {
            g.visits += 1;
            g.over |= g.visits > MAX_VISITS;
            if g.over {
                return;
            }
            let point = self.points.as_ref().map(|p| p[i]);
            let inner = vars.map(|v| {
                let (vary, copy) = self.vary.map_or((v.vary, v.copy), |vary| (vary, i as f64));
                let (point, tile) = point.map_or((v.point, v.tile), |(p, t)| (p.map(f64::from), t.map(f64::from)));
                // A single part of a copy counts as that copy.
                let (own, n) = if self.count == 1 { (v.i, v.n) } else { (i as f64, self.count as f64) };
                Vars { i: own, n, parent: v.i, point, tile, vary, copy, ..v }
            });
            if self.shown.as_ref().is_some_and(|s| s.at(&inner[0]) == 0.0) {
                continue;
            }
            let mut at = [0, 1].map(|k| compose(parents[k], &self.motion.at(&inner[k])));
            if let Some(look) = &self.look {
                for k in 0..2 {
                    let to = [0, 1, 2].map(|c| look[c].at(&inner[k]));
                    at[k] = facing(&at[k], to);
                }
            }
            // Each letter of a text has an opacity of its own.
            let clear = !matches!(self.kind, Kind::Text(_)) && self.material.opacity.at(&inner[0]) <= 0.002;
            if at.iter().all(flattened) || (clear && self.children.is_empty()) {
                continue;
            }
            // A body is charged for before it is known to show, as making it is the work.
            match &self.kind {
                Kind::Text(text) => g.visits += 8 + self.letters(text, &inner[0], g.fonts).len(),
                Kind::Varied(body) => {
                    g.visits += body.at(&inner[0], true).map_or(0, |mesh| mesh.indices.len() / 300);
                }
                _ => {}
            }
            if self.stand {
                let low = match &self.kind {
                    Kind::Mesh(mesh) => mesh.bounds[0][1],
                    Kind::Varied(body) => body.at(&inner[0], true).map_or(0.0, |mesh| mesh.bounds[0][1]),
                    Kind::Text(text) => {
                        self.letters(text, &inner[0], g.fonts).iter().fold(0.0f32, |low, l| low.min(l.at[1]))
                    }
                    Kind::Box { size, .. } => -size[1].at(&inner[0]) / 2.0,
                    Kind::Person(mesh) => mesh.bounds[0][1] / PERSON_ROOM,
                    Kind::Group | Kind::Surface { .. } => 0.0,
                };
                let up: M34 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -low], [0.0, 0.0, 1.0, 0.0]];
                at = at.map(|m| compose(&m, &up));
            }
            if !clear && matches!(self.kind, Kind::Text(_) | Kind::Person(_)) {
                self.mark(&at[0], &inner[0], g);
            }
            match &self.kind {
                Kind::Group => {}
                _ if clear => {}
                Kind::Mesh(mesh) | Kind::Person(mesh) => self.put(mesh, at, &inner[0], i, [0.0; 4], g),
                Kind::Varied(body) => {
                    if let Ok(mesh) = body.at(&inner[0], true) {
                        self.put(&mesh, at, &inner[0], i, [0.0; 4], g);
                    }
                }
                Kind::Box { corners, size, own } => {
                    let size = [0, 1, 2].map(|c| size[c].at(&inner[0]).clamp(0.0, 1000.0));
                    let deep = corners.bounds[1][2] * 2.0;
                    let pull = [(size[0] - own) / 2.0, (size[1] - own) / 2.0, (size[2] - deep) / 2.0]
                        .map(|v| v.max(-own * 0.45));
                    self.put(corners, at, &inner[0], i, [pull[0], pull[1], pull[2], 1.0], g)
                }
                Kind::Surface { at: formula_at, cells } => {
                    if g.takes(cells * cells * 2) {
                        let mesh = Mesh { fleeting: true, ..formula(formula_at, *cells, &inner[0]) };
                        self.put(&Arc::new(mesh), at, &inner[0], i, [0.0; 4], g)
                    }
                }
                Kind::Text(text) => {
                    let letters = self.letters(text, &inner[0], g.fonts);
                    for (k, letter) in letters.iter().enumerate() {
                        let of = inner.map(|v| Vars { i: k as f64, n: letters.len() as f64, parent: i as f64, ..v });
                        let there: M34 =
                            [[1.0, 0.0, 0.0, letter.at[0]], [0.0, 1.0, 0.0, letter.at[1]], [0.0, 0.0, 1.0, 0.0]];
                        let placed = [0, 1].map(|s| {
                            let own = self.each.as_ref().map_or(IDENTITY, |each| each.at(&of[s]));
                            compose(&compose(&at[s], &there), &own)
                        });
                        self.put(&letter.mesh, placed, &of[0], letter.color, [0.0; 4], g);
                    }
                }
            }
            for child in &self.children {
                child.gather([&at[0], &at[1]], inner, g);
            }
        }
    }

    fn mark(&self, at: &M34, vars: &Vars, g: &mut Gather) {
        let mut corners = Vec::new();
        let mut around = |[lo, hi]: [P3; 2], off: [f32; 2]| {
            for (x, y) in [(lo[0], lo[1]), (hi[0], lo[1]), (hi[0], hi[1]), (lo[0], hi[1])] {
                corners.push(apply(at, [x + off[0], y + off[1], hi[2]]));
            }
        };
        let person = match &self.kind {
            Kind::Text(text) => {
                self.letters(text, vars, g.fonts).iter().for_each(|l| around(l.mesh.bounds, l.at));
                false
            }
            Kind::Person(mesh) => {
                // The part of them in the frame, where the footage may end.
                around(mesh.bounds.map(|corner| mul(corner, 1.0 / PERSON_ROOM)), [0.0; 2]);
                true
            }
            _ => return,
        };
        let opacity = self.material.opacity.at(vars);
        g.marks.push(Mark { name: self.name.clone(), person, corners, opacity });
    }

    fn letters(&self, text: &Lettering, vars: &Vars, fonts: &mut Fonts) -> Arc<Vec<Letter>> {
        match &text.value {
            None => text.letters(fonts, &text.runs[0].text),
            Some((value, shown, format)) => {
                text.letters(fonts, &format.format(value.at(vars) as f64 * shown.at(vars) as f64))
            }
        }
    }

    fn put(&self, mesh: &Arc<Mesh>, at: [M34; 2], vars: &Vars, i: usize, pull: [f32; 4], g: &mut Gather) {
        let m = &self.material;
        let opacity = m.opacity.at(vars).clamp(0.0, 1.0);
        if opacity <= 0.002
            || mesh.indices.is_empty()
            || at.iter().all(flattened)
            || at.iter().flatten().flatten().any(|v| !v.is_finite())
            || !g.takes(mesh.indices.len() / 3)
        {
            return;
        }
        g.triangles += mesh.indices.len() / 3;
        let shade = |[r, g, b, a]: [f32; 4]| {
            let own = |k: f64| (expr::hash(vars.copy, k, 91.0) - 0.5) as f32 * 2.0 * vars.vary as f32;
            let (light, warm) = (1.0 + own(1.0) * 0.6, own(2.0) * 0.3);
            [r * light * (1.0 + warm), g * light, b * light * (1.0 - warm), a]
        };
        let person = matches!(self.kind, Kind::Person(_));
        let base = shade(turned(m.colors[i % m.colors.len()], &m.turns, vars));
        let edge = m.edge.map_or(base, shade);
        let glass = m.glass.at(vars).clamp(0.0, 1.0);
        let instance = Instance {
            opens: at[0],
            closes: at[1],
            color: [base[0], base[1], base[2], opacity * base[3]],
            edge: if person {
                m.keep.unwrap_or([2.0, 2.0, 2.0, 2.0])
            } else {
                [edge[0], edge[1], edge[2], m.emissive.at(vars).clamp(0.0, 50.0)]
            },
            mat: [
                if person { m.light.at(vars) } else { m.metalness.at(vars) }.clamp(0.0, 1.0),
                m.roughness.at(vars).clamp(0.0, 1.0),
                m.clearcoat.at(vars).clamp(0.0, 1.0),
                glass,
            ],
            more: [m.grain, m.grain_size, vars.i as f32, if person { 2.0 } else { m.picture.is_some() as u8 as f32 }],
            pull,
        };
        for x in [0, 1] {
            for y in [0, 1] {
                for z in [0, 1] {
                    let side = |k: usize, c: usize| mesh.bounds[k][c] + if k == 0 { -pull[c] } else { pull[c] };
                    let p = apply(&at[0], [side(x, 0), side(y, 1), side(z, 2)]);
                    (g.low, g.high) = (mesh::least(g.low, p), mesh::most(g.high, p));
                }
            }
        }
        let layer = if glass > 0.01 {
            Layering::Glass
        } else if person || instance.color[3] < 0.995 {
            Layering::Clear
        } else {
            Layering::Solid
        };
        let key = (layer, mesh.id, m.picture.clone(), m.shader, self.shadow && opacity > 0.5);
        g.batches.entry(key).or_insert_with(|| (mesh.clone(), Vec::new())).1.push(instance);
        g.total += 1;
    }
}

/// Whether nothing drawn at `m` has a size.
fn flattened(m: &M34) -> bool {
    (0..3).map(|c| m[0][c].abs() + m[1][c].abs() + m[2][c].abs()).fold(0.0, f32::max) < 1e-4
}

/// `m` turned so its front, z, points at `to`, as large as it was.
fn facing(m: &M34, to: P3) -> M34 {
    let at = [m[0][3], m[1][3], m[2][3]];
    let ahead = unit(sub(to, at));
    let right = unit(cross(if ahead[1].abs() < 0.98 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, -1.0] }, ahead));
    let up = cross(ahead, right);
    let size: P3 = std::array::from_fn(|c| length([m[0][c], m[1][c], m[2][c]]));
    std::array::from_fn(|r| [right[r] * size[0], up[r] * size[1], ahead[r] * size[2], at[r]])
}

/// How long the scene shows only its backdrop before anything else comes in, for one that hides the footage: the
/// objects that fill the view, such as a wall of tiles or a curtain, are its backdrop.
fn bare_start(built: &Built, fonts: &mut Fonts, aspect: f32) -> Option<f64> {
    const STEP: f64 = 0.04;
    const BACKDROP: f32 = 0.6;
    const BARE: f32 = 0.06;
    /// What has to come beside what was there, such as a title.
    const CAME: f32 = 0.02;
    let shares = |t: f64, fonts: &mut Fonts| -> Option<Vec<f32>> {
        let place = draw::projection(&built.frame(fonts, t), aspect);
        let vars = Vars { t, end: built.end, n: 1.0, ..Default::default() };
        let share = |object: &Object| {
            let mut g = Gather::new(fonts);
            object.gather([&IDENTITY, &IDENTITY], [vars, vars], &mut g);
            if g.marks.iter().any(|m| m.person) {
                return None;
            }
            let bodies = g.batches.values().flat_map(|(mesh, list)| list.iter().map(move |i| (mesh, i)));
            // Parts of one thing lie over each other, so it covers no more than the box around them all.
            let (mut sum, mut all) = (0.0, NOWHERE);
            for r in bodies.filter_map(|(mesh, i)| shown_box(mesh.bounds, i, &place)) {
                sum += share_of(r);
                all = [all[0].min(r[0]), all[1].min(r[1]), all[2].max(r[2]), all[3].max(r[3])];
            }
            Some(share_of(all).min(sum))
        };
        built.objects.iter().map(share).collect()
    };
    let first = shares(STEP / 2.0, fonts)?;
    let backdrop: Vec<bool> = first.iter().map(|&share| share >= BACKDROP).collect();
    if built.background.is_none() && !backdrop.contains(&true) {
        return None;
    }
    let content =
        |shares: &[f32]| shares.iter().zip(&backdrop).filter(|(_, back)| !**back).map(|(s, _)| s).sum::<f32>();
    if content(&first) >= BARE {
        return None;
    }
    let mut times = (1..75).map(|k| (k as f64 + 0.5) * STEP).take_while(|&t| t < built.end);
    let came = times.find_map(|t| match shares(t, fonts) {
        Some(shares) => (content(&shares) >= content(&first) + CAME).then_some(Some(t)),
        None => Some(None),
    })?;
    came.filter(|&bare| bare > super::check::MAX_EMPTY_S)
}

const NOWHERE: [f32; 4] = [1.0, 1.0, 0.0, 0.0];

fn share_of(r: [f32; 4]) -> f32 {
    (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0)
}

/// The box around a body on the view, as shares of it: left, top, right, bottom.
fn shown_box([low, high]: [P3; 2], body: &Instance, place: &impl Fn(P3) -> Option<[f32; 2]>) -> Option<[f32; 4]> {
    let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for corner in 0..8 {
        let at: P3 = std::array::from_fn(|c| {
            let far = corner >> c & 1 == 1;
            let pull = if body.pull[3] > 0.5 { body.pull[c] } else { 0.0 };
            if far { high[c] + pull } else { low[c] - pull }
        });
        let [x, y] = place(apply(&body.opens, at))?;
        r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
    }
    let r = r.map(|v| v.clamp(0.0, 1.0));
    (share_of(r) > 0.0).then_some(r)
}

/// What is wrong with how the scene shows its words and the person, at scene seconds: the kind, whose it is, when and
/// what. `captions` gives the captions' boxes on the frame at a time, as shares of it; `flat` says whether the scene has
/// a flat part, which may fill it meanwhile.
pub fn findings(
    built: &Built,
    fonts: &mut Fonts,
    canvas: [f32; 2],
    flat: bool,
    captions: impl Fn(f64) -> Vec<[f32; 4]>,
) -> Vec<(&'static str, String, f64, String)> {
    const STEP: f64 = 0.25;
    let [left, top, wide, high] = built.view;
    let shown = |t: f64, fonts: &mut Fonts| -> Vec<(Mark, [f32; 4])> {
        let frame = built.frame(fonts, t);
        let place = draw::projection(&frame, canvas[0] * wide / (canvas[1] * high));
        let boxed = |m: Mark| {
            let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for p in m.corners.iter().map(|&c| place(c)) {
                let [x, y] = p?;
                r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
            }
            Some((m, r))
        };
        frame.marks.into_iter().filter(|m| !m.corners.is_empty() && m.opacity > 0.5).filter_map(boxed).collect()
    };
    let mut out: Vec<(&'static str, String, f64, String)> = Vec::new();
    let mut found = |kind: &'static str, name: &str, at: f64, why: String| {
        if !out.iter().any(|(k, n, ..)| *k == kind && n == name) {
            out.push((kind, name.chars().take(40).collect(), (at * 100.0).round() / 100.0, why));
        }
    };
    if !flat && let Some(bare) = bare_start(built, fonts, canvas[0] * wide / (canvas[1] * high)) {
        let why = format!(
            "only its backdrop shows for {bare:.1} s before anything comes in; have something large in it from its first \
             frame, or start the graphic later"
        );
        found("empty_plate", "scene", 0.0, why);
    }
    let count = ((built.end / STEP) as usize).clamp(1, 60);
    for k in 0..count {
        let t = (k as f64 + 0.5) * built.end / count as f64;
        let (now, soon) = (shown(t, fonts), shown(t + 0.1, fonts));
        for (mark, r) in &now {
            // Only at rest: on its way in or out it may be anywhere.
            let still =
                soon.iter().any(|(m, s)| m.name == mark.name && r.iter().zip(s).all(|(a, b)| (a - b).abs() < 0.01));
            if !still || r[2] < 0.0 || r[0] > 1.0 || r[3] < 0.0 || r[1] > 1.0 {
                continue;
            }
            if mark.person {
                if r[3] < 0.985 {
                    found(
                        "person_cut",
                        "person",
                        t,
                        format!(
                            "the speaker ends {:.0}% above the frame's bottom, so they hang in the air; move them down",
                            (1.0 - r[3]) * 100.0
                        ),
                    );
                }
                continue;
            }
            let past = [-r[0], -r[1], r[2] - 1.0, r[3] - 1.0].into_iter().fold(0.0, f32::max);
            if past > 0.01 {
                found("outside_view", &mark.name, t, format!("{:.0}% of the view's side past its edge", past * 100.0));
            }
            let tall = (r[3] - r[1]) * high * canvas[1] / canvas[0].min(canvas[1]);
            // One scaled to nothing has not come in yet.
            if (0.004..MIN_LETTERS).contains(&tall) {
                found("text_small", &mark.name, t, "too small to read on a phone".into());
            }
            let on_frame = [left + r[0] * wide, top + r[1] * high, left + r[2] * wide, top + r[3] * high];
            let over =
                |c: &[f32; 4]| on_frame[0] < c[2] && c[0] < on_frame[2] && on_frame[1] < c[3] && c[1] < on_frame[3];
            if captions(t).iter().any(over) {
                found("covers_captions", &mark.name, t, "lies where the captions are".into());
            }
        }
    }
    out
}

/// Two axes across `d`.
pub fn across(d: P3) -> (P3, P3) {
    let right = unit(cross(d, if d[1].abs() < 0.95 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }));
    let up = cross(right, d);
    debug_assert!(dot(right, up).abs() < 1e-3);
    (right, up)
}

/// Moves the scene times written in expressions as a ripple edit moves the rest of the scene.
pub fn shift_expressions(value: &mut serde_json::Value, shift: &impl Fn(f64) -> f64) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if matches!(key.as_str(), "at" | "text" | "d" | "shader" | "id" | "map" | "prefix" | "suffix") {
                    continue;
                }
                shift_expressions(value, shift);
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| shift_expressions(v, shift)),
        serde_json::Value::String(text) if text.contains('(') => *text = expr::shift_times(text, shift),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn built(three: serde_json::Value) -> Result<Built, String> {
        let cues = BTreeMap::from([("word".to_owned(), 1.0)]);
        build(&three, &Theme::default(), &cues, 4.0, [1080.0, 1920.0], &mut Fonts::bundled())
    }

    #[test]
    fn a_czech_word_becomes_a_letter_body_each_and_a_line_fills_its_width() {
        let scene = built(json!({"objects": [{"type": "text", "text": "Žluťoučký kůň", "width": 8}]})).unwrap();
        let frame = scene.frame(&mut Fonts::bundled(), 0.0);
        assert_eq!(frame.instances.len(), 12);
        let mark = &frame.marks[0];
        let (lo, hi) = mark.corners.iter().fold((f32::MAX, f32::MIN), |(lo, hi), c| (lo.min(c[0]), hi.max(c[0])));
        assert!((hi - lo - 8.0).abs() < 0.4, "{lo} to {hi}");
    }

    #[test]
    fn a_backdrop_without_anything_in_it_is_told_and_a_scene_that_is_full_from_the_start_is_not() {
        let curtain = json!({"type": "cylinder", "count": 26, "radius": 0.46, "height": 28,
            "position": ["-8.6+i*0.69", 0, "-3.4+0.25*mod(i,2)"]});
        let title =
            |from: &str| json!({"type": "text", "text": "SPOTLIGHT", "width": 8, "scale": format!("out({from}, 0.1)")});
        let bare = |objects: serde_json::Value| {
            let scene = built(json!({"background": "#1C0F18", "objects": objects})).unwrap();
            let found = findings(&scene, &mut Fonts::bundled(), [1080.0, 1920.0], false, |_| Vec::new());
            found.into_iter().any(|(kind, ..)| kind == "empty_plate")
        };
        assert!(bare(json!([curtain, title("0.3")])));
        assert!(!bare(json!([curtain, title("0")])));
        let lamp = json!({"type": "group", "position": [-4, 7, 1], "children": [
            {"type": "cylinder", "radius": 0.6, "count": 9}, {"type": "sphere", "radius": 0.6, "count": 9}]});
        assert!(bare(json!([curtain, lamp, title("0.3")])));
        let crowd =
            json!({"type": "capsule", "count": 19, "height": 1.5, "position": ["rnd(1)*8-4", "rnd(2)*10-5", 0]});
        assert!(!bare(json!([curtain, crowd, title("2")])));
        assert!(!bare(json!([curtain, {"type": "person"}, title("2")])));
    }

    #[test]
    fn a_scene_that_asks_for_too_much_is_refused_before_it_is_made() {
        let group = |inner: serde_json::Value| json!({"type": "group", "count": 5000, "children": [inner]});
        let empty = group(group(group(json!({"type": "group"}))));
        assert!(built(json!({"objects": [empty]})).err().unwrap().contains("too much for one frame"));
        let flags = json!({"type": "surface", "surface": ["u*4", "v*4", "sin(t+u*6)"], "cells": 200, "count": 5000});
        assert!(built(json!({"objects": [flags]})).err().unwrap().contains("too much for one frame"));
        for unseen in ["opacity", "scale"] {
            let mut flags = flags.clone();
            flags[unseen] = json!(0);
            let started = std::time::Instant::now();
            built(json!({"objects": [flags]})).ok();
            assert!(started.elapsed().as_secs_f32() < 2.0, "surfaces of {unseen} 0 are not made");
        }
        let deep = format!("{}1{}", "max(i,1,2,3,4,5,6,".repeat(8), ")".repeat(8));
        assert!(built(json!({"objects": [{"type": "sphere", "radius": deep}]})).err().unwrap().contains("at once"));
    }

    #[test]
    fn letters_fade_one_by_one() {
        let scene = built(json!({"objects": [{"type": "text", "text": "SPOTLIGHT", "opacity": "i < t*4 ? 0 : 1"}]}));
        let scene = scene.ok().unwrap();
        let shown = |t: f64| scene.frame(&mut Fonts::bundled(), t).instances.len();
        assert_eq!([shown(0.0), shown(0.6), shown(3.0)], [9, 6, 0]);
    }

    #[test]
    fn motion_follows_its_cue_and_a_number_counts_up_to_its_value() {
        let scene = built(json!({"objects": [
            {"type": "sphere", "position": ["5*step(word, t)", 0, 0]},
            {"type": "text", "value": 1200, "countUp": "linear(word, 1)"}]}))
        .unwrap();
        let mut fonts = Fonts::bundled();
        let x = |t: f64, fonts: &mut Fonts| {
            let frame = scene.frame(fonts, t);
            let ball = frame.batches.iter().find(|b| (b.mesh.bounds[1][1] - 0.5).abs() < 1e-3).unwrap();
            (frame.instances[ball.first as usize].opens[0][3], frame.instances.len())
        };
        assert_eq!(x(0.5, &mut fonts), (0.0, 2));
        assert_eq!(x(3.0, &mut fonts), (5.0, 1 + "1,200".len()));
    }

    #[test]
    fn a_wall_has_uneven_pieces_and_only_some_carry_a_detail() {
        let scene = built(json!({"objects": [{"type": "box", "points": {"tiles": [10, 6], "rows": 6, "columns": 4},
            "position": ["px", "py", 0], "size": ["pw", "ph", 0.5],
            "children": [{"type": "sphere", "radius": 0.1, "if": "rnd(1) < 0.5"}]}]}))
        .unwrap();
        let frame = scene.frame(&mut Fonts::bundled(), 0.0);
        let boxes: Vec<&Instance> = frame.instances.iter().filter(|i| i.pull[3] > 0.5).collect();
        let details = frame.instances.len() - boxes.len();
        assert!((18..=30).contains(&boxes.len()) && details > 2 && details < boxes.len(), "{} {details}", boxes.len());
        let widths: std::collections::BTreeSet<u32> = boxes.iter().map(|b| b.pull[0].to_bits()).collect();
        assert!(widths.len() > boxes.len() / 2);
        assert!((frame.radius - 5.9).abs() < 0.3, "{}", frame.radius);
    }

    #[test]
    fn copies_differ_in_size_by_an_expression_and_share_a_few_bodies() {
        let scene = built(json!({"objects": [
            {"type": "group", "count": 200, "position": ["i", 0, 0], "children": [
                {"type": "sphere", "radius": "0.5+0.5*rnd(1)"}]},
            {"type": "cylinder", "radius": "1+t", "height": 2},
            {"type": "sphere", "radius": "max(0, t-2)"}]}))
        .unwrap();
        let mut fonts = Fonts::bundled();
        let frame = scene.frame(&mut fonts, 1.0);
        assert_eq!(frame.instances.len(), 201);
        assert!((8..=36).contains(&frame.batches.len()), "{} bodies", frame.batches.len());
        let widest = frame.batches.iter().map(|b| b.mesh.bounds[1][0]).fold(0.0, f32::max);
        assert!((widest - 2.0).abs() < 0.05, "{widest}");
    }

    #[test]
    fn a_front_turns_to_the_point_it_looks_at() {
        let m = facing(&placed([1.0, 2.0, 0.0], [30.0, 10.0, 5.0], [2.0; 3]), [1.0, 2.0, 9.0]);
        assert!((m[2][2] - 2.0).abs() < 1e-4 && m[0][2].abs() < 1e-4 && m[1][1] > 1.99);
    }

    #[test]
    fn a_broken_scene_names_what_is_wrong() {
        for (three, why) in [
            (json!({"objects": [{"type": "sphere", "radios": 2}]}), "unknown field `radios`"),
            (json!({"objects": [{"type": "group", "children": [{"type": "blob"}]}]}), "three.objects[0].children[0]"),
            (json!({"objects": [{"type": "sphere", "position": ["foo", 0, 0]}]}), "unknown name \"foo\""),
            (json!({"objects": [{"type": "text", "text": "a", "font": "Comic Sans"}]}), "unknown font"),
            (
                json!({"objects": [{"type": "sphere", "count": 5000, "radius": 2, "children": [{"type": "sphere"}]}]}),
                "at most",
            ),
            (
                json!({"objects": [{"type": "box", "shader": "fn surface(s: Surface) -> Surface { loop {} return s; }"}]}),
                "loops",
            ),
            (json!({"lights": [{"type": "neon"}]}), "three.lights[0]"),
            (json!({"objects": [{"type": "box", "vary": "x"}, {"type": "sphere", "map": 1}]}), "three.objects[1].map"),
            (json!({"env": {"top": 0.5}}), "three.env.top: invalid type"),
            (json!({"objects": [{"type": "box", "size": {"w": 1}}]}), "three.objects[0].size: write a number"),
        ] {
            let error = built(three).err().expect("it is refused");
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn a_material_reads_no_texture_and_no_setting_of_nuzky() {
        for (code, why) in [
            ("fn surface(s: Surface) -> Surface { var o = s; o.color = nuzky.eye.xyz; return o; }", "cannot use"),
            (
                "fn surface(s: Surface) -> Surface { var o = s; o.color = nuzky_behind(s.uv, 0.0); return o; }",
                "call only",
            ),
            ("fn surface(s: Surface) -> Surface { return s", "expected"),
            ("fn other(s: Surface) -> Surface { return s; }", "surface"),
        ] {
            let error = draw::check_shader(code).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
        draw::check_shader(
            "fn surface(s: Surface) -> Surface { var o = s; o.color *= nuzky_noise3(s.position * 4.0); return o; }",
        )
        .unwrap();
    }

    #[test]
    fn findings_name_words_past_the_edge_and_a_speaker_in_the_air() {
        let scene = built(json!({"objects": [
            {"type": "text", "id": "title", "text": "Too wide here", "size": 4},
            {"type": "text", "text": "fits", "size": 1.5},
            {"type": "person", "scale": 0.7}]}))
        .unwrap();
        let found = findings(&scene, &mut Fonts::bundled(), [1080.0, 1920.0], false, |_| Vec::new());
        let kinds: Vec<(&str, &str)> = found.iter().map(|(kind, name, ..)| (*kind, name.as_str())).collect();
        assert_eq!(kinds, [("outside_view", "title"), ("person_cut", "person")]);
    }
}
