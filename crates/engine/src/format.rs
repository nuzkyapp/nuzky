//! The project file as Nuzky reads and writes it. `version` is its format, what a reader has to know to read it whole;
//! `savedBy` is the Nuzky that wrote it. A file in an older format is brought up to this one step by step
//! (`MIGRATIONS`). A file from a newer Nuzky is read as far as this one understands it, and says so (`Opened::newer`),
//! so that nothing saves it again and loses what this Nuzky left out.
//!
//! Nuzky 0.1.15 and older read format 1 only, refuse any other, and drop what they do not know when they save. So a
//! file says format 1 for as long as format 1 holds all of it: a format that adds a field makes the files of projects
//! that use it say that format (`Project::format`, `ADDS_ONLY`), and a format that changes how something is kept makes
//! every file say it, with a step in `MIGRATIONS` from the format before.
use std::collections::{HashMap, VecDeque};

use anyhow::{Context, Error, Result, anyhow};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::model::{PROJECT_VERSION, Project};

/// This Nuzky, as the files it saves name it.
pub const NUZKY_VERSION: &str = env!("CARGO_PKG_VERSION");

/// One step from format `from` to the next, on the file's JSON before it is read as a project. It renames, moves or
/// fills in what the next format keeps differently; the reader sets `version` after it.
pub struct Migration {
    pub from: u32,
    pub run: fn(&mut Map<String, Value>) -> Result<()>,
}

/// Every step, oldest first. Formats in `ADDS_ONLY` need none.
pub const MIGRATIONS: &[Migration] = &[];

/// Formats that only add what files of the format before leave out, so those files read as they are: 2 adds unlinked
/// tracks (`Project::unlinked`), 3 layer copies (`Clip::layer`), 4 transcript cuts kept to restore
/// (`Project::speech_cuts`), 5 looping animations (`Clip::anim_loop`) and 3D scenes, colour fields and marked images in
/// graphics (`scene::needs_format_5`), 6 chroma keys (`ClipContent::Media::chroma_key`),
/// 7 clips that play the voice or the background alone (`ClipContent::Media::stem`),
/// 8 stabilization (`ClipContent::Media::stabilize`), 9 a template's empty shots and caption look (`Asset::empty_shot`,
/// `Project::caption_look`), 10 enhanced clips (`ClipContent::Media::enhance`), 11 the text a sound was read aloud from
/// and the captions of it (`Asset::speech`, `Clip::reading`), 12 keyframe curves of the user's own (`Ease::Curve`), 13
/// voice effects, equalizers and rooms (`ClipContent::Media::voice_effect`, `equalizer`, `room`), 14 objects cut out
/// of clips (`ClipContent::Media::cutout`), 15 several masks on a clip, the mirror, heart, star and path among their
/// shapes, and masks that take away (`Transform::masks`), 16 more than one timeline
/// (`Project::timelines`), 17 locked tracks (`Track::locked`) and flipped pictures (`Clip::flips`), 18 a dimmed room
/// (`Background::Blur::dim`), key words on a line of their own (`Keywords::line`) and letters that sharpen out of a colour
/// (`TextStyle::arrive_from`), 19 the team a video is made for (`Project::team`), 20 words that fade in one by one
/// (`TextStyle::word_fade`).
const ADDS_ONLY: &[u32] = &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20];

/// The formats from `version` on that a step brings a file up from.
fn steps(version: u32) -> impl Iterator<Item = u32> {
    (version..PROJECT_VERSION).filter(|from| !ADDS_ONLY.contains(&(from + 1)))
}

/// A project file as this Nuzky reads it.
#[derive(Debug)]
pub struct Opened {
    /// In this Nuzky's format, `version` included.
    pub project: Project,
    /// The format of the file, before any step.
    pub version: u32,
    /// The Nuzky that saved it; none from Nuzky 0.1.15 and older, which did not say.
    pub saved_by: Option<String>,
    /// Where the file holds what this Nuzky does not know, such as `tracks[1].clips[0].content.glow`.
    pub unknown: Vec<String>,
}

impl Opened {
    /// The file is in an older format, which the project has been brought up from.
    pub fn migrated(&self) -> bool {
        steps(self.version).next().is_some()
    }

    /// A newer Nuzky saved it with what this one does not know, which saving it here would lose.
    pub fn newer(&self) -> bool {
        self.version > PROJECT_VERSION || !self.unknown.is_empty()
    }

    /// Why this Nuzky must not save the project, in words for the person; none when it may.
    pub fn refusal(&self) -> Option<String> {
        self.newer().then(|| {
            let by = self.saved_by.as_deref().map_or_else(|| "a newer Nuzky".into(), |v| format!("Nuzky {v}"));
            format!(
                "“{}” was saved by {by} with things this Nuzky ({NUZKY_VERSION}) doesn't know, which saving it here would lose. Update Nuzky to edit it.",
                self.project.name
            )
        })
    }

    /// The project once `check` finds it sound; one a newer Nuzky saved that fails it is not damaged, only unreadable
    /// here, and says so.
    pub fn checked(self, check: impl FnOnce(&Project) -> Result<()>) -> Result<Self> {
        match check(&self.project) {
            Err(error) if by_newer(self.version, self.saved_by.as_deref()) => {
                Err(unreadable(&self.project.name, self.version, self.saved_by.as_deref(), &error))
            }
            checked => checked.map(|()| self),
        }
    }
}

/// Whether a file of format `version` that `saved_by` wrote comes from a Nuzky newer than this one.
fn by_newer(version: u32, saved_by: Option<&str>) -> bool {
    version > PROJECT_VERSION || saved_by.is_some_and(newer_than_this)
}

/// What a person reads about a newer Nuzky's project that this one cannot read, for `error`, which goes to the log.
fn unreadable(name: &str, version: u32, saved_by: Option<&str>, error: &dyn std::fmt::Display) -> Error {
    let by = saved_by.map_or_else(|| "a newer Nuzky".into(), |v| format!("Nuzky {v}"));
    log::warn!("Cannot read a project of format {version} from {by}: {error:#}");
    anyhow!(
        "NEWER_FORMAT: “{name}” was saved by {by}, and this Nuzky ({NUZKY_VERSION}) can't read it. Update Nuzky to open it."
    )
}

/// The project in `bytes`, brought up to this Nuzky's format.
pub fn read(bytes: &[u8]) -> Result<Opened> {
    read_with(bytes, MIGRATIONS)
}

/// As `read`, with `migrations` in place of `MIGRATIONS`.
pub fn read_with(bytes: &[u8], migrations: &[Migration]) -> Result<Opened> {
    read_value_with(serde_json::from_slice(bytes).context("Parsing project")?, migrations)
}

/// As `read_with`, of a project another file holds, such as an unfinished AI edit's checkpoint.
pub fn read_value_with(mut value: Value, migrations: &[Migration]) -> Result<Opened> {
    let file = value.as_object_mut().context("Parsing project: not a project")?;
    let saved_by = match file.remove("savedBy") {
        Some(Value::String(by)) => Some(by),
        _ => None,
    };
    let version = file
        .get("version")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .context("Parsing project: no format version")?;
    for from in steps(version) {
        let step = migrations.iter().find(|m| m.from == from).context("INVALID_PROJECT: unsupported version")?;
        (step.run)(file).with_context(|| format!("Bringing the project up from format {from}"))?;
        file.insert("version".into(), (from + 1).into());
    }
    let mut project: Project = match serde_json::from_value(value.clone()) {
        Ok(project) => project,
        // A newer Nuzky's file, with something this one cannot read at all.
        Err(error) if by_newer(version, saved_by.as_deref()) => {
            let name = value.get("name").and_then(Value::as_str).unwrap_or("This project");
            return Err(unreadable(name, version, saved_by.as_deref(), &error));
        }
        Err(error) => return Err(error).context("Parsing project"),
    };
    project.version = project.format();
    let unknown = unknown(&value, &project)?;
    Ok(Opened { project, version, saved_by, unknown })
}

/// Whether the Nuzky `by` is newer than this one, by its numbers ("0.1.16" in "0.1.16-alpha"); one that does not say
/// them counts as newer.
fn newer_than_this(by: &str) -> bool {
    let numbers = |version: &str| -> Option<Vec<u64>> {
        version.split(['-', '+']).next()?.split('.').map(|n| n.parse().ok()).collect()
    };
    numbers(by).zip(numbers(NUZKY_VERSION)).is_none_or(|(by, this)| by > this)
}

/// The project as its file holds it, with the Nuzky that saves it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved<'a> {
    #[serde(flatten)]
    project: &'a Project,
    saved_by: &'static str,
}

impl<'a> Saved<'a> {
    pub fn new(project: &'a Project) -> Self {
        Self { project, saved_by: NUZKY_VERSION }
    }
}

struct Absent {
    pointer: String,
    path: String,
    /// The same field of every clip, word or track, which needs checking once.
    pattern: String,
}

impl Absent {
    /// `key` of the object at this place, whose `kind` is its `type`, if any.
    fn key(&self, kind: &str, key: &str) -> Self {
        Self {
            pointer: format!("{}/{}", self.pointer, key.replace('~', "~0").replace('/', "~1")),
            path: if self.path.is_empty() { key.to_owned() } else { format!("{}.{key}", self.path) },
            pattern: format!("{}{kind}.{key}", self.pattern),
        }
    }

    fn item(&self, i: usize) -> Self {
        Self {
            pointer: format!("{}/{i}", self.pointer),
            path: format!("{}[{i}]", self.path),
            pattern: format!("{}[]", self.pattern),
        }
    }
}

/// The same key can be a field of one kind of clip and not of another.
fn kind(object: &Map<String, Value>) -> String {
    object.get("type").and_then(Value::as_str).map_or_else(String::new, |t| format!("<{t}>"))
}

/// The keys of `file` that the project read from it does not keep, less those of fields it knows and leaves out of
/// its JSON because they hold their default; inside those, every key is checked the same way.
fn unknown(file: &Value, project: &Project) -> Result<Vec<String>> {
    let kept = serde_json::to_value(project).context("Serializing project")?;
    let mut absent = VecDeque::new();
    let root = Absent { pointer: String::new(), path: String::new(), pattern: String::new() };
    walk(file, &kept, &root, &mut absent);
    let mut known: HashMap<String, bool> = HashMap::new();
    let mut unknown = Vec::new();
    while let Some(field) = absent.pop_front() {
        if !*known.entry(field.pattern.clone()).or_insert_with(|| knows(file, &field.pointer)) {
            unknown.push(field.path);
        } else if let Some(value) = file.pointer(&field.pointer) {
            keys(value, &field, &mut absent);
        }
    }
    Ok(unknown)
}

fn walk(file: &Value, kept: &Value, at: &Absent, out: &mut VecDeque<Absent>) {
    match (file, kept) {
        (Value::Object(file), Value::Object(kept)) => {
            let kind = kind(file);
            for (key, value) in file {
                let field = at.key(&kind, key);
                match kept.get(key) {
                    Some(kept) => walk(value, kept, &field, out),
                    None => out.push_back(field),
                }
            }
        }
        (Value::Array(file), Value::Array(kept)) => {
            for (i, (value, kept)) in file.iter().zip(kept).enumerate() {
                walk(value, kept, &at.item(i), out);
            }
        }
        _ => {}
    }
}

/// The keys right under `value`, a field the project knows but left out, with nothing kept to compare them with.
fn keys(value: &Value, at: &Absent, out: &mut VecDeque<Absent>) {
    match value {
        Value::Object(object) => {
            let kind = kind(object);
            out.extend(object.keys().map(|key| at.key(&kind, key)));
        }
        Value::Array(items) => items.iter().enumerate().for_each(|(i, item)| keys(item, &at.item(i), out)),
        _ => {}
    }
}

/// Whether the project knows the field at `pointer`: a field it knows refuses one of two values no field takes both
/// of, while one it does not know is skipped whatever it holds.
fn knows(file: &Value, pointer: &str) -> bool {
    [Value::from("\u{0}nuzky"), serde_json::json!({ "\u{0}nuzky": 0 })].into_iter().any(|probe| {
        let mut value = file.clone();
        let Some(slot) = value.pointer_mut(pointer) else { return false };
        *slot = probe;
        serde_json::from_value::<Project>(value).is_err()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project as Nuzky 0.1.15 saved it, with fields it wrote at their defaults, which Nuzky now leaves out.
    const OLD: &str = r##"{"version":1,"name":"Trip","canvas":{"width":1080,"height":1920,"fps":30,"background":"#000000","backgroundBlur":0.0},"assets":[],"tracks":[{"id":"main","kind":"video","name":"Main","muted":false,"hidden":false,"clips":[]},{"id":"t","kind":"text","name":"Text","muted":false,"hidden":false,"keepInPlace":false,"clips":[{"id":"c","startUs":0,"durationUs":1000000,"content":{"type":"text","text":"Hi","style":{"fontFamily":null,"fontSize":95.0,"color":"#ffffff","bold":false,"strokeWidth":7.5,"strokeColor":"#000000","background":null,"align":"center","letterCase":"none","boxRadius":0.25},"transform":{"x":0.0,"y":0.15,"scale":1.0,"rotation":0.0,"opacity":1.0}}}]}],"wordCorrections":[],"script":""}"##;

    /// `OLD` as this Nuzky saves it.
    fn today() -> Value {
        serde_json::to_value(Saved::new(&read(OLD.as_bytes()).unwrap().project)).unwrap()
    }

    #[test]
    fn a_project_of_0_1_15_reads_whole_and_saves_as_it_was_with_the_nuzky_that_saved_it() {
        let opened = read(OLD.as_bytes()).unwrap();
        assert!(opened.unknown.is_empty(), "{:?}", opened.unknown);
        assert!(!opened.migrated() && !opened.newer() && opened.refusal().is_none());
        assert_eq!((opened.version, opened.saved_by.as_deref()), (1, None));
        assert_eq!(opened.project, serde_json::from_str::<Project>(OLD).unwrap());

        // Format 1 still: Nuzky 0.1.15 opens it again, and drops only which Nuzky saved it.
        let saved = today();
        assert_eq!((saved["version"].clone(), saved["savedBy"].clone()), (1.into(), NUZKY_VERSION.into()));
        let mut without = saved.clone();
        without.as_object_mut().unwrap().remove("savedBy");
        assert_eq!(without, serde_json::to_value(&opened.project).unwrap());
        let again = read(&serde_json::to_vec_pretty(&saved).unwrap()).unwrap();
        assert_eq!(again.project, opened.project);
        assert_eq!((again.version, again.saved_by.as_deref()), (1, Some(NUZKY_VERSION)));
        assert!(!again.newer());
    }

    #[test]
    fn unlinked_tracks_save_in_format_2_which_opens_as_this_nuzky_own_and_linked_ones_in_format_1_again() {
        let mut project = read(OLD.as_bytes()).unwrap().project;
        project.apply(crate::edit::EditCmd::LinkTracks { linked: false }).unwrap();
        let opened = read(&serde_json::to_vec(&Saved::new(&project)).unwrap()).unwrap();
        assert_eq!((opened.version, opened.project.unlinked), (2, true));
        assert!(!opened.migrated() && !opened.newer());
        project.apply(crate::edit::EditCmd::LinkTracks { linked: true }).unwrap();
        assert_eq!(serde_json::to_value(Saved::new(&project)).unwrap(), today());
    }

    /// A project keeping transcript cuts says format 4 and reads back whole; once they all came back it is format 1
    /// again, which older Nuzky opens. Files of formats 1 to 3 open as they were, with no cuts to show.
    #[test]
    fn transcript_cuts_save_in_format_4_and_older_files_open_without_them() {
        use crate::edit::{EditCmd, SpeechCutRange};
        let mut project = read(OLD.as_bytes()).unwrap().project;
        let asset = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4", "kind": "video",
            "durationUs": 4_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true});
        project.apply(EditCmd::AddAssets { assets: vec![serde_json::from_value(asset).unwrap()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let before = project.clone();
        let cuts = vec![SpeechCutRange { start_us: 1_000_000, end_us: 1_500_000, kind: crate::model::CutKind::Filler }];
        project.apply(EditCmd::CutSpeech { cuts, keep_track_ids: vec![] }).unwrap();
        let saved = serde_json::to_vec(&Saved::new(&project)).unwrap();
        let opened = read(&saved).unwrap();
        assert_eq!((opened.version, opened.project.speech_cuts.len()), (4, 1));
        assert!(opened.unknown.is_empty() && !opened.migrated() && !opened.newer());
        assert_eq!(opened.project, project);
        let id = project.speech_cuts[0].id.clone();
        project.apply(EditCmd::RestoreSpeechCuts { ids: vec![id] }).unwrap();
        assert_eq!((project.version, &project), (1, &before));

        for version in 1..=3 {
            let mut file = today();
            file["version"] = version.into();
            let opened = read(&serde_json::to_vec(&file).unwrap()).unwrap();
            assert!(!opened.newer() && !opened.migrated() && opened.project.speech_cuts.is_empty());
        }
    }

    /// A stabilized clip needs a format of its own: a Nuzky that knows split sound but not stabilization must see a newer
    /// file, not open it and drop the setting.
    #[test]
    fn split_sound_and_stabilization_save_in_formats_of_their_own_and_read_back_whole_together() {
        use crate::edit::EditCmd;
        use crate::model::{ClipContent, Stabilize, Stem};
        let mut project = read(OLD.as_bytes()).unwrap().project;
        let asset = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4", "kind": "video",
            "durationUs": 4_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true});
        project.apply(EditCmd::AddAssets { assets: vec![serde_json::from_value(asset).unwrap()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let clip_id = project.tracks[0].clips[0].id.clone();
        let steady = |how: Stabilize| -> EditCmd {
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": clip_id, "stabilize": how}))
                .unwrap()
        };
        project.apply(steady(Stabilize::Smooth { strength: 0.7 })).unwrap();
        project.apply(EditCmd::SplitSound { clip_id: clip_id.clone() }).unwrap();

        let opened = read(&serde_json::to_vec(&Saved::new(&project)).unwrap()).unwrap();
        assert_eq!(opened.version, 8);
        assert!(opened.unknown.is_empty() && !opened.migrated() && !opened.newer());
        assert_eq!(opened.project, project);
        let of = |project: &Project| -> Vec<(Stem, Stabilize)> {
            let clips = project.tracks.iter().flat_map(|t| &t.clips);
            clips
                .filter_map(|c| match &c.content {
                    ClipContent::Media { stem, stabilize, .. } => Some((*stem, *stabilize)),
                    _ => None,
                })
                .collect()
        };
        let clips = of(&opened.project);
        assert_eq!(clips.len(), 3);
        for clip in [
            (Stem::Full, Stabilize::Smooth { strength: 0.7 }),
            (Stem::Voice, Stabilize::None),
            (Stem::Background, Stabilize::None),
        ] {
            assert!(clips.contains(&clip), "{clip:?} in {clips:?}");
        }

        let enhance = |on: bool| -> EditCmd {
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": clip_id, "enhance": on})).unwrap()
        };
        project.apply(enhance(true)).unwrap();
        assert_eq!(project.version, 10);
        project.apply(enhance(false)).unwrap();
        assert_eq!(project.version, 8);

        // Without stabilization the split sound is all it holds, which format 7 says.
        project.apply(steady(Stabilize::None)).unwrap();
        assert_eq!(project.version, 7);
    }

    #[test]
    fn a_keyframe_curve_of_its_own_saves_in_format_12_and_the_presets_as_before() {
        let mut project = read(OLD.as_bytes()).unwrap().project;
        let mut set = |ease: Value| {
            let transform = crate::model::Transform::default();
            let keys = serde_json::json!([{"tUs": 0, "transform": transform, "ease": ease},
                {"tUs": 500_000, "transform": transform}]);
            let edit = serde_json::json!({"type": "setKeyframes", "clipId": "c", "keyframes": keys});
            project.apply(serde_json::from_value(edit).unwrap()).unwrap();
            let opened = read(&serde_json::to_vec(&Saved::new(&project)).unwrap()).unwrap();
            assert!(opened.unknown.is_empty() && !opened.migrated() && !opened.newer());
            assert_eq!(opened.project, project);
            (
                opened.version,
                serde_json::to_value(&opened.project).unwrap()["tracks"][1]["clips"][0]["keyframes"][0]["ease"].clone(),
            )
        };
        for ease in ["linear", "smooth", "easeIn", "easeOut"] {
            assert_eq!(set(ease.into()), (1, ease.into()));
        }
        assert_eq!(
            set(serde_json::json!({"curve": [0.25, 1.5, 0.5, 1.0]})),
            (12, serde_json::json!({"curve": [0.25, 1.5, 0.5, 1.0]}))
        );
    }

    /// A project with one mask of the first three shapes is as every Nuzky saved it; what older Nuzky would drop or draw
    /// otherwise needs format 15.
    #[test]
    fn one_plain_mask_saves_as_before_and_new_ones_in_format_15() {
        let circle = serde_json::json!({"kind": "circle", "x": 0.1, "y": 0.0, "width": 0.5, "height": 0.25,
            "rotation": 0.0, "feather": 0.5});
        let with = |key: &str, value: Value| {
            let mut file = today();
            file["tracks"][1]["clips"][0]["content"]["transform"][key] = value;
            file
        };
        let old = with("mask", circle.clone());
        let opened = read(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(opened.unknown.is_empty() && !opened.newer());
        assert_eq!(opened.project.version, 1);
        let kept =
            |p: &Project| serde_json::to_value(p).unwrap()["tracks"][1]["clips"][0]["content"]["transform"].clone();
        assert_eq!(kept(&opened.project)["mask"]["kind"], "circle");
        assert!(kept(&opened.project).get("masks").is_none());

        let changed = |key: &str, value: Value| {
            let mut mask = circle.clone();
            mask[key] = value;
            mask
        };
        for masks in [
            vec![circle.clone(), circle.clone()],
            vec![changed("kind", "heart".into())],
            vec![changed("mode", "subtract".into())],
        ] {
            let opened = read(&serde_json::to_vec(&with("masks", masks.clone().into())).unwrap()).unwrap();
            assert!(opened.unknown.is_empty() && !opened.newer(), "{:?}", opened.unknown);
            assert_eq!(opened.project.version, 15);
            let again = read(&serde_json::to_vec(&Saved::new(&opened.project)).unwrap()).unwrap();
            assert_eq!(again.project, opened.project);
            assert_eq!(again.project.tracks[1].clips[0].own_transform().unwrap().masks.len(), masks.len());
        }
        let mut both = with("mask", circle.clone());
        both["tracks"][1]["clips"][0]["content"]["transform"]["masks"] = vec![circle.clone()].into();
        assert!(format!("{:#}", read(&serde_json::to_vec(&both).unwrap()).unwrap_err()).contains("not both"));
    }

    /// Nuzky 0.1.21 reads formats up to 4 and exports the video without such a graphic, saying nothing.
    #[test]
    fn graphics_older_nuzky_leaves_out_save_in_format_5() {
        let flat = serde_json::json!({"artboard": {"anchor": "center"}, "root": {"type": "text", "text": "Hi"}});
        let deep = serde_json::json!({"three": {"objects": [{"type": "box"}]}});
        let marked = serde_json::json!({"artboard": {"anchor": "center"}, "root": {"type": "stack", "children": [
            {"type": "image", "assetId": "a", "parts": [[0.0, 0.0, 0.5, 0.5]], "mark": {}}]}});
        for (scene, format) in [(flat, 1), (deep, 5), (marked, 5)] {
            let mut file = today();
            file["tracks"][0]["clips"] = serde_json::json!([{"id": "g", "startUs": 0, "durationUs": 1_000_000,
                "content": {"type": "graphic", "sceneUs": 1_000_000, "scene": scene}}]);
            assert_eq!(read(&serde_json::to_vec(&file).unwrap()).unwrap().project.version, format, "{scene}");
        }
    }

    #[test]
    fn locked_tracks_save_in_format_17_and_letters_that_sharpen_in_18_and_neither_as_before() {
        let mut project = read(OLD.as_bytes()).unwrap().project;
        assert!(project.tracks.iter().all(|t| !t.locked));
        let lock = |on: bool| crate::edit::EditCmd::UpdateTrack {
            track_id: "t".into(),
            muted: None,
            hidden: None,
            keep_in_place: None,
            locked: Some(on),
        };
        project.apply(lock(true)).unwrap();
        let saved = serde_json::to_value(Saved::new(&project)).unwrap();
        assert_eq!((saved["version"].clone(), saved["tracks"][1]["locked"].clone()), (17.into(), true.into()));
        let opened = read(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(opened.project.tracks[1].locked && !opened.migrated() && !opened.newer());
        project.apply(lock(false)).unwrap();
        assert_eq!(serde_json::to_value(Saved::new(&project)).unwrap(), today());

        // Nuzky before format 18 would save such a text without its look.
        let restyle = serde_json::json!({"type": "restyleTrack", "trackId": "t", "style": {"arriveFrom": "#e8152e"}});
        project.apply(serde_json::from_value(restyle).unwrap()).unwrap();
        let saved = serde_json::to_value(Saved::new(&project)).unwrap();
        assert_eq!(saved["version"], 18);
        let opened = read(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(opened.project.format() == 18 && !opened.migrated() && !opened.newer());

        // Nuzky before format 20 would save such a text without its word fade.
        let restyle = serde_json::json!({"type": "restyleTrack", "trackId": "t", "style": {"wordFade": true}});
        project.apply(serde_json::from_value(restyle).unwrap()).unwrap();
        let saved = serde_json::to_value(Saved::new(&project)).unwrap();
        assert_eq!(saved["version"], 20);
        let opened = read(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(opened.project.format() == 20 && !opened.migrated() && !opened.newer());
        assert_eq!(opened.project, project);
    }

    /// The bundled caption style Fade in uses word fade, so a project with it saves in format 20.
    #[test]
    fn fade_in_caption_preset_loads_with_word_fade() {
        let preset = crate::edit::caption_preset("Fade in").expect("Fade in caption style");
        assert!(preset.style.word_fade);
        assert_eq!(preset.style.font_family.as_deref(), Some("Lexend"));
        assert_eq!(preset.style.shadow.as_ref().map(|shadow| shadow.blur), Some(24.0));
        let out = preset.anim_out.as_ref().expect("Fade in exit animation");
        assert_eq!((out.kind, out.duration_us), (crate::model::AnimationKind::Fade, 150_000));
        let mut project = read(OLD.as_bytes()).unwrap().project;
        let restyle = serde_json::json!({"type": "restyleTrack", "trackId": "t", "style": {"wordFade": true}});
        project.apply(serde_json::from_value(restyle).unwrap()).unwrap();
        assert_eq!(project.format(), 20);
    }

    #[test]
    fn what_a_newer_nuzky_added_is_found_wherever_it_is() {
        let mut file = today();
        file["savedBy"] = "0.3.0".into();
        file["grade"] = serde_json::json!({ "look": "warm" });
        file["tracks"][1]["clips"][0]["content"]["style"]["glow"] = 0.5.into();
        file["tracks"][1]["clips"][0]["content"]["style"]["outline"] = false.into();
        // Known fields a newer Nuzky wrote at their defaults are not new, but what it added inside them is.
        file["tracks"][1]["clips"][0]["content"]["style"]["letterSpacing"] = 0.0.into();
        file["script"] = "".into();
        file["tracks"][1]["clips"][0]["content"]["style"]["background"] = Value::Null;
        file["thumbnails"] = serde_json::json!([]);
        file["tracks"][0]["clips"] = serde_json::json!([{"id": "m", "startUs": 0, "durationUs": 1_000_000, "content": {
            "type": "media", "assetId": "a", "sourceInUs": 0, "volume": 1.0, "speed": 1.0, "fadeInUs": 0, "fadeOutUs": 0,
            "transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0, "opacity": 1.0}, "cleanVoice": false,
            "background": {"type": "none", "edge": 0.2}}}]);
        let opened = read(&serde_json::to_vec(&file).unwrap()).unwrap();
        assert_eq!(
            opened.unknown,
            [
                "grade",
                "tracks[1].clips[0].content.style.glow",
                "tracks[1].clips[0].content.style.outline",
                "tracks[0].clips[0].content.background.edge"
            ]
        );
        assert!(opened.newer() && !opened.migrated());
        let refusal = opened.refusal().unwrap();
        assert!(refusal.starts_with("“Trip” was saved by Nuzky 0.3.0 with things this Nuzky"), "{refusal}");

        // A newer format is read as far as this Nuzky knows it, and in its own format.
        let mut file = today();
        file["version"] = (PROJECT_VERSION + 1).into();
        file.as_object_mut().unwrap().remove("savedBy");
        let opened = read(&serde_json::to_vec(&file).unwrap()).unwrap();
        assert!(opened.newer() && opened.unknown.is_empty());
        assert_eq!((opened.version, opened.project.version), (PROJECT_VERSION + 1, 1));
        assert!(opened.refusal().unwrap().contains("a newer Nuzky"));

        // One it cannot read at all says why.
        file["tracks"][1]["clips"][0]["content"]["type"] = "hologram".into();
        file["savedBy"] = "0.3.0".into();
        file["version"] = 1.into();
        let error = read(&serde_json::to_vec(&file).unwrap()).unwrap_err().to_string();
        assert!(error.starts_with("NEWER_FORMAT: “Trip” was saved by Nuzky 0.3.0, and this Nuzky"), "{error}");
        // A damaged file of an older Nuzky is not taken for a newer one's.
        file["savedBy"] = "0.1.0".into();
        let error = read(&serde_json::to_vec(&file).unwrap()).unwrap_err().to_string();
        assert!(error.starts_with("Parsing project"), "{error}");
        assert!(newer_than_this("99.0.0-alpha") && newer_than_this("next") && !newer_than_this(NUZKY_VERSION));
    }

    #[test]
    fn an_older_format_is_brought_up_step_by_step() {
        fn title_to_name(file: &mut Map<String, Value>) -> Result<()> {
            let title = file.remove("title").context("no title")?;
            file.insert("name".into(), title);
            Ok(())
        }
        let steps = [Migration { from: 0, run: title_to_name }];
        let old = OLD.replace(r#""version":1,"name""#, r#""version":0,"title""#);
        let opened = read_with(old.as_bytes(), &steps).unwrap();
        assert_eq!((opened.version, opened.project.version, opened.project.name.as_str()), (0, 1, "Trip"));
        assert!(opened.migrated() && !opened.newer());
        // Without a step from its format it is not read.
        assert!(read(old.as_bytes()).unwrap_err().to_string().contains("unsupported version"));
    }
}
