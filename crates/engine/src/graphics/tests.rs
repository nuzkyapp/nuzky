use serde_json::json;

use super::*;
use crate::edit::{EditCmd, TimeRange};
use crate::model::{Asset, AssetKind, Canvas, Keyframe, Transform};

fn talk() -> Asset {
    Asset {
        id: "talk".into(),
        name: "talk".into(),
        path: "/tmp/talk.mp4".into(),
        kind: AssetKind::Video,
        duration_us: 20_000_000,
        width: 1920,
        height: 1080,
        fps: 30.0,
        has_audio: true,
        rotation: 0,
        mirror: false,
        credit: None,
        part: None,
    }
}

fn project() -> Project {
    let mut p = Project::new("graphics");
    p.canvas = Canvas {
        width: 1920,
        height: 1080,
        fps: 30,
        background: "#000000".into(),
        background_blur: 0.0,
        quality_chosen: false,
    };
    p.apply(EditCmd::AddAssets { assets: vec![talk()] }).unwrap();
    p.apply(EditCmd::AddClip { asset_id: "talk".into(), start_us: None, track_id: None }).unwrap();
    p
}

fn lower_third() -> Value {
    json!({
        "name": "Lower third",
        "inputs": {"name": "name"},
        "artboard": {"anchor": "bottomLeft"},
        "root": {"type": "plate", "enter": {"preset": "wipe", "dur": 0.6}, "exit": {"preset": "fade", "dur": 0.4}, "children": [
            {"type": "text", "id": "name", "role": "title", "text": "Dianne Glavaš", "y": [{"at": 2.0, "value": 0}, {"at": 3.0, "value": -40, "ease": "out"}]},
        ]},
    })
}

fn add(p: &mut Project, scene: Value, start_us: i64, duration_us: i64, cues: Option<Vec<Cue>>) -> String {
    let cmd =
        EditCmd::AddGraphic { start_us, duration_us: Some(duration_us), scene, values: None, cues, transform: None };
    p.apply(cmd).unwrap().select[0].clone()
}

fn clip<'a>(p: &'a Project, id: &str) -> &'a Clip {
    p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id).unwrap()
}

fn graphics(p: &Project) -> Vec<&Clip> {
    p.tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(c.content, ClipContent::Graphic { .. })).collect()
}

fn pixels(p: &Project, id: &str, t_us: i64) -> Vec<u8> {
    let c = p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id || (c.contains(t_us) && Parts::of(c).is_some()));
    picture(p, c.unwrap(), t_us, 0.5).unwrap().data.to_vec()
}

/// The graphic shown at `t_us`, whichever of its pieces holds it.
fn shown(p: &Project, t_us: i64) -> Vec<u8> {
    let c = graphics(p).into_iter().find(|c| c.contains(t_us)).unwrap();
    picture(p, c, t_us, 0.5).unwrap().data.to_vec()
}

#[test]
fn a_split_graphic_carries_its_motion_on_instead_of_starting_again() {
    let mut p = project();
    let id = add(&mut p, lower_third(), 1_000_000, 5_000_000, None);
    let before: Vec<_> = [1_300_000, 1_500_000, 3_500_000, 5_800_000].map(|t| pixels(&p, &id, t)).into();
    p.apply(EditCmd::SplitClip { clip_id: id.clone(), at_us: 1_300_000 }).unwrap();
    assert_eq!(graphics(&p).len(), 2);
    let after: Vec<_> = [1_300_000, 1_500_000, 3_500_000, 5_800_000].map(|t| shown(&p, t)).into();
    assert_eq!(before, after, "the wipe, the move and the fade go on as they did");
}

#[test]
fn trimming_the_end_keeps_the_exit_and_trimming_a_split_edge_shows_less() {
    let mut p = project();
    let id = add(&mut p, lower_third(), 1_000_000, 5_000_000, None);
    let fading = pixels(&p, &id, 5_800_000);
    p.apply(EditCmd::TrimClip { clip_id: id.clone(), start_us: 1_000_000, duration_us: 4_000_000, source_in_us: None })
        .unwrap();
    let Some(parts) = Parts::of(clip(&p, &id)) else { panic!() };
    assert_eq!((parts.scene_us, parts.offset_us), (4_000_000, 0));
    assert_eq!(pixels(&p, &id, 4_800_000), fading, "the fade now plays before the new end");

    p.apply(EditCmd::SplitClip { clip_id: id.clone(), at_us: 3_000_000 }).unwrap();
    let second = graphics(&p).into_iter().find(|c| c.start_us == 3_000_000).unwrap().id.clone();
    let shown = pixels(&p, &second, 4_000_000);
    p.apply(EditCmd::TrimClip {
        clip_id: second.clone(),
        start_us: 3_500_000,
        duration_us: 1_500_000,
        source_in_us: None,
    })
    .unwrap();
    let Some(parts) = Parts::of(clip(&p, &second)) else { panic!() };
    assert_eq!((parts.scene_us, parts.offset_us), (4_000_000, 2_500_000));
    assert_eq!(pixels(&p, &second, 4_000_000), shown, "the scene stays where it was under the trimmed edge");
}

#[test]
fn a_cut_inside_a_graphic_keeps_one_clip_and_moves_its_later_times_with_the_footage() {
    let mut p = project();
    let id = add(&mut p, lower_third(), 1_000_000, 6_000_000, None);
    let keys = vec![
        Keyframe { t_us: 0, transform: Transform::default(), ease: Default::default() },
        Keyframe { t_us: 4_000_000, transform: Transform { x: 0.1, ..Transform::default() }, ease: Default::default() },
    ];
    p.apply(EditCmd::SetKeyframes { clip_id: id.clone(), keyframes: keys }).unwrap();
    let moving = pixels(&p, &id, 3_600_000);
    p.apply(EditCmd::RippleDeleteRanges {
        ranges: vec![TimeRange { start_us: 1_500_000, end_us: 2_000_000 }],
        keep_track_ids: None,
    })
    .unwrap();
    let pieces = graphics(&p);
    assert_eq!(pieces.len(), 1, "twenty cut words under a lower third leave one lower third");
    let c = pieces[0];
    assert_eq!((c.start_us, c.duration_us), (1_000_000, 5_500_000));
    let Some(parts) = Parts::of(c) else { panic!() };
    assert_eq!(parts.scene_us, 5_500_000);
    assert_eq!(c.keyframes[1].t_us, 3_500_000);
    assert_eq!(pixels(&p, &id, 3_100_000), moving, "the move after the cut plays over the same footage");
}

#[test]
fn a_cue_follows_its_word_through_a_cut_and_says_when_the_word_is_gone() {
    let mut p = project();
    let cue = Cue { name: "said".into(), asset_id: String::new(), source_us: 0, at_us: 0, time_us: Some(4_000_000) };
    let id = add(&mut p, lower_third(), 1_000_000, 6_000_000, Some(vec![cue]));
    assert_eq!(cue_times(&p, clip(&p, &id))["said"], 3.0);
    p.apply(EditCmd::RippleDeleteRanges {
        ranges: vec![TimeRange { start_us: 1_500_000, end_us: 2_000_000 }],
        keep_track_ids: None,
    })
    .unwrap();
    assert_eq!(cue_times(&p, clip(&p, &id))["said"], 2.5, "the word now plays half a second earlier in the scene");
    p.apply(EditCmd::RippleDeleteRanges {
        ranges: vec![TimeRange { start_us: 3_000_000, end_us: 4_000_000 }],
        keep_track_ids: None,
    })
    .unwrap();
    assert_eq!(cue_times(&p, clip(&p, &id))["said"], 2.0, "a cue whose word was cut stays where the cut is");
    assert!(issues(&p).iter().any(|(c, m)| *c == id && m.contains("plays nowhere")));
}

#[test]
fn a_scene_this_nuzky_cannot_draw_is_refused_by_an_edit_and_kept_in_a_project() {
    let mut p = project();
    let mut broken = lower_third();
    broken["root"]["children"][0]["colour"] = json!("red");
    let cmd = EditCmd::AddGraphic {
        start_us: 0,
        duration_us: None,
        scene: broken.clone(),
        values: None,
        cues: None,
        transform: None,
    };
    let error = p.apply(cmd).unwrap_err().to_string();
    assert!(error.contains("GRAPHIC_BROKEN") && error.contains("colour"), "{error}");

    let id = add(&mut p, lower_third(), 0, 3_000_000, None);
    let mut newer = lower_third();
    newer["api"] = json!(API + 1);
    for scene in [broken, newer] {
        let mut saved = p.clone();
        let c = saved.tracks.iter_mut().flat_map(|t| &mut t.clips).find(|c| c.id == id).unwrap();
        let ClipContent::Graphic { scene: s, .. } = &mut c.content else { panic!() };
        *s = scene;
        assert!(picture(&saved, clip(&saved, &id), 1_000_000, 0.5).is_none());
        assert!(issues(&saved).iter().any(|(c, m)| *c == id && m.starts_with("draws nothing")));
    }
}

#[test]
fn a_new_number_keeps_a_chart_in_proportion_and_an_edited_name_keeps_its_place() {
    let chart = json!({
        "inputs": {"a": "a", "b": "b"},
        "artboard": {"anchor": "center"},
        "root": {"type": "stack", "gap": 8, "children": [
            {"type": "number", "id": "a", "value": 50, "role": "label"},
            {"type": "box", "id": "barA", "w": {"value": "a", "of": ["b"], "max": 600}, "h": 20},
            {"type": "number", "id": "b", "value": 100, "role": "label"},
            {"type": "box", "id": "barB", "w": {"value": "b", "of": ["a"], "max": 600}, "h": 20},
        ]},
    });
    let widths = |values: BTreeMap<String, GraphicValue>| {
        let parts = Parts { scene: &chart, values: &values, cues: &[], scene_us: 3_000_000, offset_us: 0 };
        let (spec, moves) = spec(parts).unwrap();
        let laid =
            layout::lay_out_scene(&mut state().fonts, &spec, &moves, &project().canvas, &BTreeMap::new(), 3.0).unwrap();
        [1, 3].map(|i| laid.root.children[i].w)
    };
    assert_eq!(widths(BTreeMap::new()), [300.0, 600.0]);
    assert_eq!(widths(BTreeMap::from([("a".into(), GraphicValue::Number(400.0))])), [600.0, 150.0]);

    let mut p = project();
    let id = add(&mut p, lower_third(), 0, 3_000_000, None);
    let at = frame(&p, clip(&p, &id)).unwrap();
    let values =
        BTreeMap::from([("name".into(), GraphicValue::Text("Dianne Glavaš and the whole creative team".into()))]);
    p.apply(EditCmd::UpdateGraphic { clip_id: id.clone(), scene: None, values: Some(values), cues: None }).unwrap();
    let longer = frame(&p, clip(&p, &id)).unwrap();
    let left = |f: Frame| f.centre[0] - f.size.0 / 2.0;
    assert_eq!(left(longer), left(at), "a longer name widens the plate from where it is anchored");
    assert!(longer.size.0 > at.size.0);
    assert!(
        longer.centre[0] + longer.size.0 / 2.0 <= 1920.0 * 0.95 + draw::MARGIN,
        "and stays inside the title-safe area"
    );
}

#[test]
fn a_cue_keeps_the_occurrence_it_was_tied_to_and_a_fixed_cue_moves_with_a_cut() {
    let mut p = project();
    let first = p.tracks[0].clips[0].id.clone();
    p.apply(EditCmd::SplitClip { clip_id: first.clone(), at_us: 4_000_000 }).unwrap();
    p.apply(EditCmd::DuplicateClip { clip_id: first }).unwrap();
    let said = Cue { name: "said".into(), asset_id: String::new(), source_us: 0, at_us: 0, time_us: Some(5_290_000) };
    let id = add(&mut p, lower_third(), 2_500_000, 5_000_000, Some(vec![said]));
    assert_eq!(cue_times(&p, clip(&p, &id))["said"], 2.79, "the repeat at 5.29 s, not the first take at 1.29 s");

    let mut p = Project::new("silent");
    p.canvas = project().canvas;
    p.apply(EditCmd::AddAssets { assets: vec![Asset { id: "silent".into(), has_audio: false, ..talk() }] }).unwrap();
    p.apply(EditCmd::AddClip { asset_id: "silent".into(), start_us: None, track_id: None }).unwrap();
    let fixed = Cue { name: "fixed".into(), asset_id: String::new(), source_us: 0, at_us: 0, time_us: Some(4_000_000) };
    let id = add(&mut p, lower_third(), 1_000_000, 6_000_000, Some(vec![fixed]));
    p.apply(EditCmd::RippleDeleteRanges {
        ranges: vec![TimeRange { start_us: 1_500_000, end_us: 2_000_000 }],
        keep_track_ids: None,
    })
    .unwrap();
    assert_eq!(cue_times(&p, clip(&p, &id))["fixed"], 2.5, "a cue tied to no speech moves with the footage");
}
