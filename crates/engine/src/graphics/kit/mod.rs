//! Designed graphics an agent asks for by what they say instead of drawing them: `{"kind": "number", "title": …}` in
//! place of a scene. Each is made into an ordinary scene when it is added, so what draws, checks and edits scenes knows
//! nothing of kits, a project keeps the graphic it was saved with when a later Nuzky changes a design, and the user
//! changes its words and numbers as in any graphic. The scene keeps what it was made from in `kit`, so an agent changes
//! one value of it by sending that value alone.

mod actor;
mod collage;
mod kinds;
mod ledger;
mod look;
mod nodes;
mod poster;
mod studio;
mod world;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Parts;
use crate::model::{Clip, ClipContent, Cue, Project};

pub use actor::Act;
pub use look::Look;

/// The most items a list, a comparison or a chart holds, so each stays large enough to read on a phone.
const MAX_ITEMS: usize = 6;
/// How long a graphic stays after its last word is said, before it has been read, and how it leaves.
const HOLD_S: f64 = 1.6;
/// How long after its word what happens to a picture is over.
const ACT_S: f64 = 2.7;
const READ_CHARS_PER_S: f64 = 15.0;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// One figure, large.
    Number,
    /// Bars as long as their values.
    Compare,
    /// So many of so many.
    Share,
    /// Items one after another, each with its picture.
    List,
    /// Pictures put together so they say one thing.
    Scene,
    Quote,
    Title,
    /// A picture of the project, with the part that matters marked.
    Proof,
}

/// How the pictures of a scene stand to each other.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    /// The first in the middle, the others around it.
    Around,
    Row,
    /// The first in front, the others behind it on both sides.
    Crowd,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    /// Beside who speaks, or above them on a vertical video.
    Side,
    /// The whole picture.
    Full,
    /// The whole picture, with who speaks cut out and standing in it.
    Set,
}

#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    #[default]
    Left,
    Right,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
pub struct Item {
    pub text: String,
    /// What its picture shows, in English.
    pub icon: Option<String>,
    /// What happens to it, and the other thing in that.
    pub act: Option<Act>,
    pub with: Option<String>,
    pub value: Option<f64>,
    /// Crossed out once it has been read.
    pub no: bool,
    /// The timeline time its word is said, in microseconds.
    pub at: Option<f64>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Spec {
    pub kind: Kind,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub of: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub decimals: Option<u32>,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default)]
    pub at: Option<f64>,
    #[serde(default)]
    pub asset_id: Option<String>,
    #[serde(default)]
    pub crop: Option<[f32; 4]>,
    /// The part of the picture a highlighter marks: left, top, right and bottom, shares of the whole picture.
    #[serde(default)]
    pub mark: Option<[f32; 4]>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub act: Option<Act>,
    #[serde(default)]
    pub with: Option<String>,
    #[serde(default)]
    pub layout: Option<Layout>,
    #[serde(default)]
    pub size: Option<Size>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub look: Option<Look>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub side: Option<Side>,
}

/// What a kit is made into.
pub struct Made {
    pub scene: Value,
    pub cues: Vec<Cue>,
    pub duration_us: i64,
}

/// Whether `scene` asks for a designed graphic instead of describing one.
pub fn is_kit(scene: &Value) -> bool {
    scene.get("kind").is_some()
}

/// The name of the cue that ties item `i` to its word; the graphic's own word is `at`.
fn cue_name(i: Option<usize>) -> String {
    i.map_or("at".to_owned(), |i| format!("at{i}"))
}

/// When things come in, as the scene writes times: on their word where one is given, else one after another.
pub(super) struct Times {
    pub at: String,
    pub items: Vec<String>,
    /// The least time one item has before the next, in seconds.
    pub pace: f64,
    /// How long after the graphic starts its ground comes in, so it never stands empty before its first picture.
    pub wait: f64,
    /// The last of them in seconds from the graphic's start.
    last: f64,
}

impl Times {
    /// Whether each of `items` stays long enough to be read before the next takes its place.
    pub fn unhurried(&self, items: &[Item]) -> bool {
        let longest = items.iter().map(|i| i.text.chars().count()).max().unwrap_or(0);
        items.len() < 2 || self.pace >= 1.15 + longest as f64 / READ_CHARS_PER_S
    }
}

/// Seconds after the graphic starts that what has no word of its own comes in, and between two such items.
const FIRST_S: f64 = 0.5;
/// How long before the first thing on it the ground starts to come in.
const GROUND_S: f64 = 0.65;
const EACH_S: f64 = 0.45;

fn times(spec: &Spec, start_us: i64) -> (Times, Vec<Cue>) {
    let mut cues = Vec::new();
    let mut place = |at: Option<f64>, i: Option<usize>, fallback: f64| match at {
        Some(us) => {
            let time_us = Some(us as i64);
            cues.push(Cue { name: cue_name(i), asset_id: String::new(), source_us: 0, at_us: 0, time_us });
            (cue_name(i), ((us - start_us as f64) / 1e6).max(0.0))
        }
        None => (format!("{fallback:.2}"), fallback),
    };
    let (at, own) = place(spec.at, None, FIRST_S);
    let mut last = own;
    let mut first = if spec.at.is_some() { own } else { f64::MAX };
    let mut items = Vec::new();
    let mut pace = f64::MAX;
    for (i, item) in spec.items.iter().enumerate() {
        let next = if i == 0 { own } else { last + EACH_S };
        let (name, time) = place(item.at, Some(i), next);
        items.push(name);
        first = first.min(time);
        pace = if i == 0 { pace } else { pace.min(time - last) };
        last = last.max(time);
    }
    // A title or a picture of its own shows at once; without one the ground waits for the first word.
    let shows = spec.title.is_some() && spec.kind != Kind::Title && spec.kind != Kind::Quote || spec.icon.is_some();
    let wait = if shows || first == f64::MAX { 0.0 } else { (first - GROUND_S).max(0.0) };
    (Times { at, items, pace, wait, last }, cues)
}

/// The kit graphic that decides how the next one looks: the one before `start_us` nearest it, else the first after.
fn family<'a>(project: &'a Project, start_us: i64, but: Option<&str>) -> Option<&'a Map<String, Value>> {
    project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .filter(|clip| Some(clip.id.as_str()) != but)
        .filter_map(|clip| match &clip.content {
            ClipContent::Graphic { scene, .. } => Some((clip.start_us, scene.get("kit")?.as_object()?)),
            _ => None,
        })
        .min_by_key(|(at, _)| (*at > start_us, (*at - start_us).abs()))
        .map(|(_, kit)| kit)
}

/// Makes the graphic `kit` asks for, from `start_us`. What it leaves out of its look comes from the graphics the
/// project has, so a video keeps one look without being told; `clip` is the graphic it replaces.
pub fn make(
    project: &Project,
    start_us: i64,
    duration_us: Option<i64>,
    mut kit: Value,
    clip: Option<&str>,
) -> Result<Made, String> {
    let fields = kit.as_object_mut().ok_or("a scene is an object")?;
    for (key, value) in family(project, start_us, clip).into_iter().flatten() {
        if matches!(key.as_str(), "look" | "color" | "accent" | "font") && !fields.contains_key(key) {
            fields.insert(key.clone(), value.clone());
        }
    }
    let spec: Spec = serde_json::from_value(kit.clone()).map_err(|e| format!("graphic: {e}"))?;
    if spec.items.len() > MAX_ITEMS {
        return Err(format!("a graphic holds at most {MAX_ITEMS} items; show fewer, or two graphics"));
    }
    let look = spec.look.unwrap_or_default();
    let (times, cues) = times(&spec, start_us);
    let mut style = look.style();
    if let Some(font) = &spec.font {
        let families = &crate::text::BUNDLED_FONT_FAMILIES;
        let family = families.iter().find(|f| f.eq_ignore_ascii_case(font));
        let family =
            family.ok_or_else(|| format!("font \"{font}\" is not bundled (fonts: {})", families.join(", ")))?;
        (style.display.family, style.text.family) = (family, family);
        // Room for the widest of them, as a brand's font may be.
        style.display.digit = 0.72;
    }
    let seed = project.assets.first().map_or("", |asset| asset.id.as_str());
    let (own_color, own_accent) = look::fallback(seed);
    let color = spec.color.as_deref().unwrap_or(own_color);
    let accent = spec.accent.as_deref().or(spec.color.is_none().then_some(own_accent));
    let colors = look::palette(&style, color, accent)?;
    // The canvas in u; a vertical one has a layout of its own, beside the one for a wide picture.
    let (width, height) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let short = width.min(height) / 1080.0;
    let canvas = if project.canvas.safe_area().is_some() { (1920.0, 1080.0) } else { (width / short, height / short) };
    let shot = spec.asset_id.as_deref().and_then(|id| project.asset(id)).filter(|a| a.width > 0 && a.height > 0);
    let shot = shot.map(|asset| {
        let [l, t, r, b] = spec.crop.unwrap_or([0.0; 4]);
        asset.width as f32 * (1.0 - l - r).max(0.05) / (asset.height as f32 * (1.0 - t - b).max(0.05))
    });
    let built = match spec.kind {
        Kind::Proof => false,
        // A long one has to be read more than looked at.
        Kind::Quote => spec.title.as_deref().is_some_and(|t| t.chars().count() <= 64),
        _ => true,
    };
    let mut scene = if look == Look::Studio && built {
        kinds::set(&spec, &style, &colors, &times)?
    } else {
        kinds::scene(&spec, &style, &colors, &times, (canvas, shot))?
    };
    let fields = kit.as_object_mut().expect("read above");
    fields.insert("look".into(), json!(look.name()));
    fields.entry("color").or_insert_with(|| json!(color));
    if let Some(accent) = accent {
        fields.entry("accent").or_insert_with(|| json!(accent));
    }
    strip_times(fields);
    scene["kit"] = kit;
    let read = characters(&spec) as f64 / READ_CHARS_PER_S;
    let longest =
        spec.items.iter().map(|i| &i.text).chain(&spec.title).chain(&spec.note).map(|t| t.chars().count()).max();
    let settle = 1.1 + longest.unwrap_or(0) as f64 / READ_CHARS_PER_S;
    // What happens to a picture takes its time after its word.
    let acts = spec.act.is_some() || spec.items.last().is_some_and(|item| item.act.is_some());
    let needed = (times.last + settle.max(if acts { ACT_S } else { 0.0 })).max(FIRST_S + read) + look::LEAVE_S;
    let natural = needed.max(times.last + HOLD_S + look::LEAVE_S);
    // One asked for shorter than it takes to read lasts that long, up to the next graphic.
    let next = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| Some(c.id.as_str()) != clip);
    let next = next
        .filter(|c| matches!(c.content, ClipContent::Graphic { .. }) && c.start_us > start_us)
        .map(|c| c.start_us)
        .min();
    let asked = duration_us.map_or(natural, |d| (d as f64 / 1e6).max(needed));
    let room = next.map_or(f64::MAX, |next| (next - start_us) as f64 / 1e6).max(duration_us.unwrap_or(0) as f64 / 1e6);
    Ok(Made { scene, cues, duration_us: (asked.min(room) * 1e6) as i64 })
}

fn characters(spec: &Spec) -> usize {
    let own = [&spec.title, &spec.note, &spec.unit].into_iter().flatten().map(|t| t.chars().count()).sum::<usize>();
    own + spec.items.iter().map(|i| i.text.chars().count() + if i.value.is_some() { 6 } else { 0 }).sum::<usize>()
}

/// The kit without its times: cues keep those, as they follow their words through later cuts.
fn strip_times(kit: &mut Map<String, Value>) {
    kit.remove("at");
    for item in kit.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(item) = item.as_object_mut() {
            item.remove("at");
        }
    }
}

/// What the graphic `clip` was made from, each time where its word plays now, or `None` for one written as a scene.
pub fn told(project: &Project, clip: &Clip) -> Option<Value> {
    let parts = Parts::of(clip)?;
    let mut kit = parts.scene.get("kit")?.clone();
    let start = clip.start_us - parts.offset_us;
    let now = super::cue_times(project, clip);
    let at = |i: Option<usize>| now.get(&cue_name(i)).map(|t| json!(start + (t * 1e6).round() as i64));
    if let Some(at) = at(None) {
        kit["at"] = at;
    }
    for (i, item) in kit.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        if let Some(at) = at(Some(i)) {
            item["at"] = at;
        }
    }
    Some(kit)
}

/// `patch` over what the graphic `clip` was made from: a value it gives replaces the old one, null takes it out.
pub fn patched(project: &Project, clip: &Clip, patch: &Value) -> Option<Value> {
    let mut kit = told(project, clip)?;
    let fields = kit.as_object_mut()?;
    for (key, value) in patch.as_object()? {
        match value {
            Value::Null => fields.remove(key),
            value => fields.insert(key.clone(), value.clone()),
        };
    }
    Some(kit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::EditCmd;
    use crate::graphics::check::findings;

    const LOOKS: [&str; 5] = ["poster", "studio", "shot", "clean", "paper"];

    fn project(size: (u32, u32)) -> Project {
        let mut project = Project::new("kits");
        (project.canvas.width, project.canvas.height) = size;
        let asset = json!({"id": "pic", "name": "pic", "path": "/pic.png", "kind": "image", "durationUs": 0,
            "width": 1600, "height": 900, "fps": 0.0, "hasAudio": false});
        project.assets.push(serde_json::from_value(asset).unwrap());
        project
    }

    fn add(project: &mut Project, scene: Value) -> Clip {
        let add = EditCmd::AddGraphic {
            start_us: 1_000_000,
            duration_us: None,
            scene: scene.clone(),
            values: None,
            cues: None,
            transform: None,
        };
        let out = project.apply(add).unwrap_or_else(|why| panic!("{why:#}: {scene}"));
        project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == out.select[0]).unwrap().clone()
    }

    fn kinds() -> Vec<Value> {
        let items = |n: usize, value: bool| -> Vec<Value> {
            let texts = ["Nejdražší příčky", "Splacený dluh", "Rezerva na účtu", "Dovolená u moře"];
            (0..n)
                .map(|i| {
                    let mut item =
                        json!({"text": texts[i], "icon": "piggy-bank", "at": 2_000_000 + i as i64 * 900_000});
                    if value {
                        item["value"] = json!(37_900 + i * 6_600);
                    }
                    item
                })
                .collect()
        };
        vec![
            json!({"kind": "number", "title": "Medián mzdy", "value": 41115, "unit": "Kč", "note": "hrubého měsíčně", "icon": "wallet"}),
            json!({"kind": "compare", "title": "Kdo bere víc", "unit": "Kč", "items": items(2, true)}),
            json!({"kind": "compare", "title": "Čtyři roky", "items": items(4, true)}),
            json!({"kind": "share", "title": "Bez rezervy", "value": 35}),
            json!({"kind": "share", "value": 3, "of": 10, "icon": "person sad", "note": "nemají rezervu"}),
            json!({"kind": "list", "title": "Na co šetříš?", "items": items(4, false)}),
            json!({"kind": "scene", "layout": "around", "items": items(4, false)}),
            json!({"kind": "scene", "layout": "row", "title": "Od nápadu k penězům", "items": items(3, false)}),
            json!({"kind": "scene", "layout": "crowd", "items": items(4, false)}),
            json!({"kind": "scene", "size": "set", "title": "Všichni *koukají*", "items": items(4, false)}),
            json!({"kind": "title", "title": "Peníze *nespí*", "note": "a ty taky ne", "icon": "moon", "size": "full"}),
            json!({"kind": "quote", "title": "Průměr je hloupá metrika", "note": "Andrew"}),
            json!({"kind": "proof", "title": "Psali o tom", "assetId": "pic", "mark": [0.1, 0.2, 0.6, 0.3]}),
        ]
    }

    #[test]
    fn every_kind_reads_in_every_look_on_every_canvas() {
        let mut wrong = Vec::new();
        for size in [(1920, 1080), (1080, 1920), (1080, 1080), (1080, 1350)] {
            for look in LOOKS {
                for mut scene in kinds() {
                    scene["look"] = json!(look);
                    let mut project = project(size);
                    let clip = add(&mut project, scene.clone());
                    let found = findings(&project, &clip).into_iter();
                    let named = |f: crate::graphics::check::Finding| {
                        format!("{size:?} {look} {} {}: {} {}", scene["kind"], scene["layout"], f.node, f.message)
                    };
                    wrong.extend(found.map(named));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Where a face is on a vertical set, in its units: nothing said may hang there.
    #[test]
    fn a_vertical_set_keeps_words_off_the_face() {
        let mut project = project((1080, 1920));
        for mut scene in kinds() {
            scene["look"] = json!("studio");
            let clip = add(&mut project, scene.clone());
            let ClipContent::Graphic { scene: made, .. } = &clip.content else { unreachable!() };
            let Some(objects) = made.pointer("/portrait/three/objects").and_then(Value::as_array) else { continue };
            for text in objects.iter().filter(|o| o["type"] == "text") {
                let at = |k: usize| text["position"][k].as_f64().unwrap_or(0.0);
                assert!(at(0).abs() > 2.4 || !(-1.5..3.7).contains(&at(1)), "{scene}: {text}");
            }
        }
    }

    #[test]
    fn a_text_twice_as_long_is_never_cut() {
        for size in [(1920, 1080), (1080, 1920)] {
            for (mut scene, look) in kinds().into_iter().flat_map(|scene| LOOKS.map(|look| (scene.clone(), look))) {
                scene["look"] = json!(look);
                for field in ["title", "note"] {
                    if let Some(text) = scene[field].as_str().filter(|_| scene["kind"] != "quote") {
                        scene[field] = json!(format!("{text} {text}"));
                    }
                }
                let mut project = project(size);
                let clip = add(&mut project, scene.clone());
                let cut: Vec<_> = findings(&project, &clip).into_iter().filter(|f| f.kind == "text_cut").collect();
                assert_eq!(cut, [], "{size:?} {scene}");
            }
        }
    }

    #[test]
    fn a_video_keeps_the_look_and_colours_of_its_first_graphic() {
        let mut project = project((1920, 1080));
        add(&mut project, json!({"kind": "number", "value": 3, "look": "paper", "color": "#1F4D3A"}));
        let next = add(&mut project, json!({"kind": "number", "value": 4}));
        let kit = told(&project, &next).unwrap();
        assert_eq!((&kit["look"], &kit["color"]), (&json!("paper"), &json!("#1F4D3A")));
        let own = add(&mut project, json!({"kind": "number", "value": 5, "color": "#E8472B"}));
        assert_eq!(told(&project, &own).unwrap()["color"], "#E8472B");
    }

    #[test]
    fn one_value_changes_without_the_rest() {
        let mut project = project((1920, 1080));
        let items = json!([{"text": "One", "at": 2_000_000}, {"text": "Two", "at": 3_000_000}]);
        let clip = add(&mut project, json!({"kind": "list", "title": "Before", "items": items}));
        let change = |scene: Value| EditCmd::UpdateGraphic {
            clip_id: clip.id.clone(),
            scene: Some(scene),
            set: None,
            values: None,
            cues: None,
        };
        project.apply(change(json!({"title": "After", "side": "right"}))).unwrap();
        let now = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip.id).unwrap();
        let kit = told(&project, now).unwrap();
        assert_eq!((&kit["title"], &kit["side"]), (&json!("After"), &json!("right")));
        assert_eq!(kit["items"], items);
        assert_eq!(now.duration_us, clip.duration_us);
        assert!(project.apply(change(json!({"tilte": "typo"}))).is_err());
    }
}
