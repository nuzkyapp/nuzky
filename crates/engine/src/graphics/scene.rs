//! The scene an agent writes, as the guide's motion-graphics topic describes it. Unknown fields are errors, so a typo fails
//! when the graphic is added instead of being drawn wrong.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde_json::Value;

use crate::model::GraphicValue;

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum At {
    Secs(f64),
    Expr(String),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub at: At,
    pub value: f64,
    #[serde(default)]
    pub ease: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum AnimSpec {
    Const(f64),
    Keys(Vec<Key>),
}

impl AnimSpec {
    pub fn keys(&self) -> usize {
        match self {
            AnimSpec::Const(_) => 1,
            AnimSpec::Keys(keys) => keys.len(),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum PresetSpec {
    Name(String),
    Full(PresetFull),
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PresetFull {
    pub preset: String,
    pub at: Option<At>,
    pub dur: Option<f64>,
    pub stagger: Option<f64>,
    pub from: Option<String>,
    pub distance: Option<f32>,
    pub ease: Option<String>,
    pub from_value: Option<f64>,
}

impl PresetSpec {
    pub fn full(&self) -> PresetFull {
        match self {
            PresetSpec::Name(n) => PresetFull { preset: n.clone(), ..Default::default() },
            PresetSpec::Full(f) => f.clone(),
        }
    }
}

/// A size in u, `"fill"`, or a share of the largest of some numbers, so a bar keeps true proportions after one of
/// them changes: `{"value": "p2", "of": ["p1", "p2", "p3"], "max": 600}`.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Dim {
    U(f32),
    Word(String),
    Share(Share),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub value: String,
    pub of: Vec<String>,
    pub max: f32,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Pad {
    All(f32),
    List(Vec<f32>),
    Word(String),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Pivot {
    Name(String),
    Frac([f32; 2]),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum SpanSpec {
    Plain(String),
    Styled(StyledSpan),
}

impl SpanSpec {
    fn text(&self) -> &str {
        match self {
            SpanSpec::Plain(t) => t,
            SpanSpec::Styled(s) => &s.text,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct StyledSpan {
    pub text: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub weight: Option<u16>,
}

/// The side of a thick shape or text: how deep in u, in its own colour's shade, or in `color`.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum BlockSpec {
    Depth(f32),
    Full(BlockFull),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct BlockFull {
    pub depth: f32,
    pub color: Option<String>,
}

/// What a fill is printed with: `dots` or `grain`, or dots in a colour of their own.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum PrintSpec {
    Name(String),
    Full(PrintFull),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct PrintFull {
    pub kind: String,
    pub color: Option<String>,
    pub step: Option<f32>,
}

/// A node's shadow: `true` for the theme's, or its colour, blur and offset in u.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum ShadowSpec {
    On(bool),
    Drop(DropSpec),
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct DropSpec {
    pub color: Option<String>,
    pub blur: Option<f32>,
    pub x: Option<f32>,
    pub y: Option<f32>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NodeSpec {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: Option<String>,
    pub text: Option<String>,
    pub spans: Option<Vec<SpanSpec>>,
    pub role: Option<String>,
    pub size: Option<f32>,
    pub weight: Option<u16>,
    pub color: Option<String>,
    pub font: Option<String>,
    pub case: Option<String>,
    pub tracking: Option<f32>,
    pub line_height: Option<f32>,
    pub text_align: Option<String>,
    pub max_lines: Option<usize>,
    pub shadow: Option<ShadowSpec>,
    pub value: Option<AnimSpec>,
    pub decimals: Option<u32>,
    pub separator: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub w: Option<Dim>,
    pub h: Option<Dim>,
    pub fill: Option<String>,
    pub fade: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: Option<f32>,
    pub dash: Option<[f32; 2]>,
    pub radius: Option<f32>,
    pub d: Option<String>,
    pub trim: Option<AnimSpec>,
    pub trim_start: Option<AnimSpec>,
    pub cap: Option<String>,
    pub on: Option<String>,
    pub pad: Option<f32>,
    #[serde(default)]
    pub children: Vec<Value>,
    pub gap: Option<f32>,
    pub align: Option<String>,
    pub justify: Option<String>,
    pub padding: Option<Pad>,
    pub clip: Option<bool>,
    pub grow: Option<bool>,
    pub place: Option<String>,
    pub x: Option<AnimSpec>,
    pub y: Option<AnimSpec>,
    pub scale: Option<AnimSpec>,
    pub scale_x: Option<AnimSpec>,
    pub scale_y: Option<AnimSpec>,
    pub rotation: Option<AnimSpec>,
    pub opacity: Option<AnimSpec>,
    pub tilt_x: Option<AnimSpec>,
    pub tilt_y: Option<AnimSpec>,
    pub blur: Option<AnimSpec>,
    pub pivot: Option<Pivot>,
    pub enter: Option<PresetSpec>,
    pub exit: Option<PresetSpec>,
    pub note: Option<String>,
    pub asset_id: Option<String>,
    pub crop: Option<[f32; 4]>,
    pub blend: Option<String>,
    pub name: Option<String>,
    /// The side of a thick shape or text (`BlockSpec`).
    pub block: Option<Value>,
    /// What a fill is printed with (`PrintSpec`).
    pub print: Option<Value>,
    /// A paper edge around a picture, in u.
    pub rim: Option<f32>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
pub struct Theme {
    pub font: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    pub plate: String,
    pub ink: String,
    pub radius: f32,
    pub shadow: bool,
    pub separator: String,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            font: "Inter".into(),
            text: "#FFFFFF".into(),
            muted: "#FFFFFFB8".into(),
            accent: "#FFD400".into(),
            plate: "#0C0C0EE0".into(),
            ink: "#0C0C0E".into(),
            radius: 14.0,
            shadow: true,
            separator: ",".into(),
        }
    }
}

impl Default for ArtboardSpec {
    fn default() -> Self {
        ArtboardSpec { anchor: "center".into(), area: None, w: None, h: None, offset: None }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ArtboardSpec {
    pub anchor: String,
    /// What it is placed in: `safe`, the title-safe area, or `canvas`, the whole picture to its edges.
    #[serde(default)]
    pub area: Option<String>,
    #[serde(default)]
    pub w: Option<f32>,
    #[serde(default)]
    pub h: Option<f32>,
    #[serde(default)]
    pub offset: Option<[f32; 2]>,
}

/// How far the video under a graphic moves while the graphic takes a part of the picture for itself, in u.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct PushSpec {
    #[serde(default)]
    pub x: Option<AnimSpec>,
    #[serde(default)]
    pub y: Option<AnimSpec>,
    /// How large it is drawn, about the middle of the picture's bottom edge.
    #[serde(default)]
    pub scale: Option<AnimSpec>,
    /// Whether the room it leaves is filled with the video, blurred. Said once, for every canvas.
    #[serde(default)]
    pub fill: bool,
}

/// What a scene changes on vertical canvases.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Portrait {
    #[serde(default)]
    pub artboard: Option<ArtboardSpec>,
    #[serde(default)]
    pub root: Option<Value>,
    #[serde(default)]
    pub push: Option<PushSpec>,
    #[serde(default)]
    pub front: Option<Value>,
    /// Keys of `three` a vertical canvas replaces, such as its camera.
    #[serde(default)]
    pub three: Option<serde_json::Map<String, Value>>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SceneSpec {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub api: Option<u32>,
    /// What a designed graphic was made from (`kit`); only an agent reads it.
    #[serde(default)]
    pub kit: Option<Value>,
    /// Whether who speaks on the main track stands in front of the graphic, cut out of their picture.
    #[serde(default)]
    pub behind: bool,
    /// With `behind`, a root of its own drawn in front of who speaks, placed on the same artboard.
    #[serde(default)]
    pub front: Option<Value>,
    #[serde(default)]
    pub theme: Theme,
    /// Input name to the id of the text or number node it changes.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub artboard: ArtboardSpec,
    #[serde(default)]
    pub portrait: Option<Portrait>,
    /// Moves the video on the tracks below; a scene with a `portrait` layout says there how it moves on vertical canvases.
    #[serde(default)]
    pub push: Option<PushSpec>,
    /// The flat part; a scene without one has a `three`.
    #[serde(default)]
    pub root: Value,
    /// Its 3D part, under the flat one (`crate::graphics::three`).
    #[serde(default)]
    pub three: Option<Value>,
}

pub fn parse_node(v: &Value, path: &str) -> Result<NodeSpec, String> {
    NodeSpec::deserialize(v).map_err(|e| {
        let id = v.get("id").and_then(|i| i.as_str()).map(|s| format!(" (id \"{s}\")")).unwrap_or_default();
        format!("{path}{id}: {e}")
    })
}

fn find_node<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
    if v.get("id").and_then(|i| i.as_str()) == Some(id) {
        return Some(v);
    }
    v.get("children")?.as_array()?.iter().find_map(|c| find_node(c, id))
}

/// Whether `scene` has an input `name` that takes `value`: a number for a number node, a text for a text node.
pub fn takes(scene: &Value, name: &str, value: &GraphicValue) -> bool {
    let Some(id) = scene.get("inputs").and_then(|i| i.get(name)).and_then(Value::as_str) else { return false };
    if let Some(objects) = scene.pointer("/three/objects")
        && let Some(object) = find_object_mut(&mut objects.clone(), id)
    {
        return object.get("value").is_some() == matches!(value, GraphicValue::Number(_));
    }
    let roots = [scene.get("root"), scene.get("portrait").and_then(|p| p.get("root"))];
    roots.into_iter().flatten().filter_map(|root| find_node(root, id)).any(|node| {
        matches!(
            (node.get("type").and_then(Value::as_str), value),
            (Some("number"), GraphicValue::Number(_)) | (Some("text"), GraphicValue::Text(_))
        )
    })
}

/// The media every image node of the scene shows, in both of its layouts.
pub fn images(scene: &Value) -> std::collections::BTreeSet<String> {
    fn walk(v: &Value, out: &mut std::collections::BTreeSet<String>) {
        if v.get("type").and_then(Value::as_str) == Some("image")
            && let Some(id) = v.get("assetId").and_then(Value::as_str)
        {
            out.insert(id.to_owned());
        }
        for c in v.get("children").and_then(Value::as_array).into_iter().flatten() {
            walk(c, out);
        }
    }
    fn maps(v: &Value, out: &mut std::collections::BTreeSet<String>) {
        for object in v.as_array().into_iter().flatten() {
            if let Some(id) = object.get("map").and_then(Value::as_str) {
                out.insert(id.to_owned());
            }
            maps(object.get("children").unwrap_or(&Value::Null), out);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    let roots = [scene.get("root"), scene.get("portrait").and_then(|p| p.get("root"))];
    for root in roots.into_iter().flatten() {
        walk(root, &mut out);
    }
    maps(scene.get("three").and_then(|t| t.get("objects")).unwrap_or(&Value::Null), &mut out);
    out
}

/// Puts `value` at `path` in the scene: keys and list places from its top, `three.lights[1].haze`, or from the node or
/// object with an id, `#lamp.position`. Null takes the part out; `[+]` adds to a list. The error says where it ends.
pub fn set(scene: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let (mut at, rest) = match path.strip_prefix('#') {
        None => (scene, path),
        Some(named) => {
            let end = named.find(['.', '[']).unwrap_or(named.len());
            let node =
                find_id_mut(scene, &named[..end]).ok_or_else(|| format!("nothing has the id \"{}\"", &named[..end]))?;
            (node, named[end..].trim_start_matches('.'))
        }
    };
    let steps: Vec<&str> = rest.split(['.', '[']).map(|s| s.trim_end_matches(']')).filter(|s| !s.is_empty()).collect();
    let Some((last, before)) = steps.split_last() else { return Err("give the part of the scene to change".into()) };
    let missing = |step: &str| format!("there is no {step}");
    for step in before {
        at = match step.parse::<usize>() {
            Ok(k) if at.is_array() => at.get_mut(k),
            _ => at.as_object_mut().map(|map| map.entry(*step).or_insert_with(|| Value::Object(Default::default()))),
        }
        .ok_or_else(|| missing(step))?;
    }
    match at {
        Value::Array(list) => match (last.parse::<usize>(), value) {
            (Ok(k), Value::Null) if k < list.len() => drop(list.remove(k)),
            (Ok(k), value) if k < list.len() => list[k] = value,
            (_, value) if *last == "+" && !value.is_null() => list.push(value),
            _ => return Err(missing(last)),
        },
        Value::Object(map) if value.is_null() => {
            map.remove(*last).ok_or_else(|| missing(last))?;
        }
        Value::Object(map) => {
            map.insert((*last).to_owned(), value);
        }
        _ => return Err(missing(last)),
    }
    Ok(())
}

fn find_id_mut<'a>(value: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if value.get("id").and_then(Value::as_str) == Some(id) {
        return Some(value);
    }
    match value {
        Value::Object(map) => map.values_mut().find_map(|v| find_id_mut(v, id)),
        Value::Array(list) => list.iter_mut().find_map(|v| find_id_mut(v, id)),
        _ => None,
    }
}

fn find_object_mut<'a>(objects: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    objects.as_array_mut()?.iter_mut().find_map(|o| {
        if o.get("id").and_then(Value::as_str) == Some(id) {
            return Some(o);
        }
        find_object_mut(o.get_mut("children")?, id)
    })
}

/// Puts the user's values into the 3D part's texts and numbers, and gives back the values its flat part takes.
pub fn apply_to_three(
    three: &mut Value,
    inputs: &BTreeMap<String, String>,
    values: &BTreeMap<String, GraphicValue>,
) -> Result<BTreeMap<String, GraphicValue>, String> {
    let mut left = BTreeMap::new();
    for (name, value) in values {
        let object = inputs.get(name).and_then(|id| find_object_mut(three.get_mut("objects")?, id));
        let Some(object) = object else {
            left.insert(name.clone(), value.clone());
            continue;
        };
        let number = object.get("value").is_some();
        match value {
            GraphicValue::Text(text) if !number => object["text"] = Value::String(text.clone()),
            GraphicValue::Number(n) if number => object["value"] = (*n).into(),
            _ => return Err(format!("input \"{name}\" needs a {}", if number { "number" } else { "text" })),
        }
    }
    Ok(left)
}

fn find_node_mut<'a>(v: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if v.get("id").and_then(|i| i.as_str()) == Some(id) {
        return Some(v);
    }
    v.get_mut("children")?.as_array_mut()?.iter_mut().find_map(|c| find_node_mut(c, id))
}

/// For each text whose words an input changed, where each of its old spans went: `None` for a span whose words are
/// gone, so a path drawn `on` it disappears instead of breaking the scene.
pub type SpanMoves = HashMap<String, Vec<Option<usize>>>;

/// Puts the user's input values into the scene's nodes. A number sets the node's value, or the last keyframe's when it
/// animates; a text replaces the node's text and keeps each of its spans on its words where they are still there.
/// With `every`, each input must name a node of `root`; without, as in a scene's portrait layout, one it lacks is skipped.
pub fn apply_values(
    root: &mut Value,
    inputs: &BTreeMap<String, String>,
    values: &BTreeMap<String, GraphicValue>,
    every: bool,
) -> Result<SpanMoves, String> {
    let mut moves = SpanMoves::new();
    for (name, value) in values {
        let node_id = inputs.get(name).ok_or_else(|| format!("the scene has no input \"{name}\""))?;
        let Some(node) = find_node_mut(root, node_id) else {
            if every {
                return Err(format!("input \"{name}\" names no node id \"{node_id}\""));
            }
            continue;
        };
        match (node.get("type").and_then(Value::as_str), value) {
            (Some("number"), GraphicValue::Number(n)) => match node.get_mut("value") {
                Some(Value::Array(keys)) => {
                    if let Some(last) = keys.last_mut() {
                        last["value"] = (*n).into();
                    }
                }
                _ => node["value"] = (*n).into(),
            },
            (Some("text"), GraphicValue::Text(text)) => {
                let Some(obj) = node.as_object_mut() else { continue };
                let old = obj
                    .remove("spans")
                    .map(|s| serde_json::from_value::<Vec<SpanSpec>>(s).map_err(|e| e.to_string()))
                    .transpose()?;
                match old {
                    Some(old) => {
                        let (spans, moved) = respan(&old, text);
                        obj.insert("spans".into(), serde_json::to_value(spans).map_err(|e| e.to_string())?);
                        moves.insert(node_id.clone(), moved);
                    }
                    None => {
                        obj.insert("text".into(), Value::String(text.clone()));
                    }
                }
            }
            (Some(kind @ ("number" | "text")), _) => {
                return Err(format!(
                    "input \"{name}\" is a {kind} and needs a {}",
                    if kind == "number" { "number" } else { "text" }
                ));
            }
            _ => return Err(format!("input \"{name}\" names node \"{node_id}\", which is not a text or a number")),
        }
    }
    Ok(moves)
}

/// `text` split into spans that keep the old spans' looks on their words, found in order, with the rest plain.
fn respan(old: &[SpanSpec], text: &str) -> (Vec<Value>, Vec<Option<usize>>) {
    let mut spans: Vec<Value> = Vec::new();
    let mut moved = Vec::with_capacity(old.len());
    let mut cursor = 0;
    for span in old {
        let words = span.text();
        let found = (!words.trim().is_empty()).then(|| text[cursor..].find(words)).flatten();
        let Some(at) = found.map(|i| cursor + i) else {
            moved.push(None);
            continue;
        };
        if at > cursor {
            spans.push(Value::String(text[cursor..at].to_owned()));
        }
        moved.push(Some(spans.len()));
        spans.push(match span {
            SpanSpec::Plain(t) => Value::String(t.clone()),
            SpanSpec::Styled(s) => {
                let mut styled = serde_json::Map::from_iter([("text".to_owned(), Value::String(s.text.clone()))]);
                if let Some(color) = &s.color {
                    styled.insert("color".into(), Value::String(color.clone()));
                }
                if let Some(weight) = s.weight {
                    styled.insert("weight".into(), weight.into());
                }
                Value::Object(styled)
            }
        });
        cursor = at + words.len();
    }
    if cursor < text.len() || spans.is_empty() {
        spans.push(Value::String(text[cursor..].to_owned()));
    }
    (spans, moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_scene_changes_by_its_path_or_id() {
        let mut scene = serde_json::json!({"three": {"lights": [{"haze": 1}, {"haze": 2}],
            "objects": [{"type": "group", "children": [{"id": "lamp", "color": "#fff"}]}]}});
        set(&mut scene, "three.lights[1].haze", 0.2.into()).unwrap();
        set(&mut scene, "#lamp.color", "#000".into()).unwrap();
        set(&mut scene, "three.lights[0]", Value::Null).unwrap();
        set(&mut scene, "three.objects[+]", serde_json::json!({"type": "box"})).unwrap();
        set(&mut scene, "three.camera.fov", 40.into()).unwrap();
        assert_eq!(
            scene,
            serde_json::json!({"three": {"lights": [{"haze": 0.2}], "camera": {"fov": 40},
            "objects": [{"type": "group", "children": [{"id": "lamp", "color": "#000"}]}, {"type": "box"}]}})
        );
        for (path, why) in [("three.lights[4].haze", "no 4"), ("#sun.color", "the id \"sun\""), ("", "give the part")] {
            let error = set(&mut scene, path, 1.into()).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn an_edited_text_keeps_the_accent_on_its_word() {
        let mut root = serde_json::json!({"type": "text", "id": "t", "spans": ["Cut ", {"text": "silences", "color": "accent"}, " fast"]});
        let inputs = BTreeMap::from([("line".to_owned(), "t".to_owned())]);
        let values = BTreeMap::from([("line".to_owned(), GraphicValue::Text("Remove all silences now".into()))]);
        let moves = apply_values(&mut root, &inputs, &values, true).unwrap();
        assert_eq!(root["spans"], serde_json::json!(["Remove all ", {"text": "silences", "color": "accent"}, " now"]));
        assert_eq!(moves["t"], vec![None, Some(1), None]);
        let values = BTreeMap::from([("line".to_owned(), GraphicValue::Text("Nothing left".into()))]);
        let mut root =
            serde_json::json!({"type": "text", "id": "t", "spans": ["Cut ", {"text": "silences", "color": "accent"}]});
        let moves = apply_values(&mut root, &inputs, &values, true).unwrap();
        assert_eq!(root["spans"], serde_json::json!(["Nothing left"]));
        assert_eq!(moves["t"], vec![None, None]);
    }
}
