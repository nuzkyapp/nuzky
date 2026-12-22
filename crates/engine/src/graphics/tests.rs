use serde_json::json;

use super::*;
use crate::edit::{CaptionSegment, EditCmd, TimeRange};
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

/// A picture of the project whose file need not be there: laying out reads only its size.
fn picture_asset(id: &str, (width, height): (u32, u32)) -> Asset {
    Asset {
        id: id.into(),
        name: id.into(),
        path: format!("/tmp/nuzky-test-missing/{id}.png"),
        kind: AssetKind::Image,
        duration_us: 0,
        width,
        height,
        fps: 0.0,
        has_audio: false,
        ..talk()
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
        let (spec, moves) = spec(parts, false).unwrap();
        let laid = layout::lay_out_scene(
            &mut state().fonts,
            &spec,
            &moves,
            &project().canvas,
            &BTreeMap::new(),
            3.0,
            &Default::default(),
        )
        .unwrap();
        [1, 3].map(|i| laid.root.children[i].w)
    };
    assert_eq!(widths(BTreeMap::new()), [300.0, 600.0]);
    assert_eq!(widths(BTreeMap::from([("a".into(), GraphicValue::Number(400.0))])), [600.0, 150.0]);

    let mut p = project();
    let id = add(&mut p, lower_third(), 0, 3_000_000, None);
    let at = frame(&p, clip(&p, &id)).unwrap();
    let values =
        BTreeMap::from([("name".into(), GraphicValue::Text("Dianne Glavaš and the whole creative team".into()))]);
    p.apply(EditCmd::UpdateGraphic { clip_id: id.clone(), scene: None, set: None, values: Some(values), cues: None })
        .unwrap();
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

/// The scenes of the guide's examples, in order.
fn guide_examples() -> Vec<Value> {
    include_str!("../../../../skills/nuzky-edit/motion-graphics.md")
        .replace("\r\n", "\n")
        .split("```json\n")
        .skip(1)
        .filter_map(|block| serde_json::from_str::<Value>(block.split("\n```").next()?).ok())
        .filter(|scene| scene.get("root").is_some() || scene.get("three").is_some())
        .collect()
}

/// The counter example's cue on the word said at timeline time `time_us`.
fn twelve(time_us: i64) -> Cue {
    Cue { name: "twelve".into(), asset_id: String::new(), source_us: 0, at_us: 0, time_us: Some(time_us) }
}

fn kinds(p: &Project, id: &str) -> Vec<&'static str> {
    check::findings(p, clip(p, id)).into_iter().map(|f| f.kind).collect()
}

#[test]
fn the_guide_examples_and_a_lower_third_have_no_findings_and_mistakes_each_have_theirs() {
    let mut p = project();
    p.apply(EditCmd::AddAssets { assets: vec![picture_asset("headline", (1200, 1100))] }).unwrap();
    let examples = guide_examples();
    assert_eq!(examples.len(), 4);
    let said = Cue { name: "said".into(), asset_id: String::new(), source_us: 0, at_us: 0, time_us: Some(8_000_000) };
    for (scene, cues) in [
        (examples[0].clone(), None),
        (examples[1].clone(), Some(vec![twelve(7_120_000)])),
        (examples[3].clone(), Some(vec![said])),
    ] {
        let id = add(&mut p, scene, 6_500_000, 5_000_000, cues);
        assert_eq!(check::findings(&p, clip(&p, &id)), vec![]);
    }

    let mut vertical = project();
    (vertical.canvas.width, vertical.canvas.height) = (1080, 1920);
    let steps = [("press", 7_500_000), ("drill", 9_000_000), ("drive", 10_500_000)].map(|(name, at)| Cue {
        name: name.into(),
        asset_id: String::new(),
        source_us: 0,
        at_us: 0,
        time_us: Some(at),
    });
    let id = add(&mut vertical, examples[2].clone(), 6_500_000, 6_000_000, Some(steps.into()));
    assert_eq!(check::findings(&vertical, clip(&vertical, &id)), vec![]);

    let mut cut = examples[0].clone();
    cut["artboard"]["w"] = 420.into();
    cut["root"]["children"][0]["children"][1]["children"][0]["text"] = "Dianne Glavaš-Montgomery Wellingtonová".into();
    let id = add(&mut p, cut, 12_000_000, 5_000_000, None);
    assert_eq!(kinds(&p, &id), ["text_cut"]);

    let mut fast = examples[0].clone();
    fast["root"]["children"][0]["children"][1]["enter"] = json!({"preset": "rise", "at": 0.25, "dur": 0.1});
    let id = add(&mut p, fast, 18_000_000, 5_000_000, None);
    assert_eq!(kinds(&p, &id), ["fast_move"]);

    let linear = json!({"artboard": {"anchor": "center"}, "root": {"type": "text", "role": "title", "text": "Slide",
        "x": [{"at": 1.0, "value": 0}, {"at": 1.25, "value": 100, "ease": "linear"}, {"at": 1.5, "value": 200, "ease": "linear"}]}});
    let id = add(&mut p, linear, 0, 3_000_000, None);
    assert_eq!(kinds(&p, &id), ["speed_jump", "speed_jump"], "where it starts and stops, not where it carries on");

    let empty = json!({"artboard": {"anchor": "left"}, "root": {"type": "plate", "enter": "fade", "children": [
        {"type": "text", "role": "body", "text": "Late", "enter": {"preset": "rise", "at": 1.5}}]}});
    let id = add(&mut p, empty, 0, 4_000_000, None);
    assert_eq!(kinds(&p, &id), ["empty_plate"]);

    let said = json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "enter": "fade", "children": [
        {"type": "text", "role": "title", "text": "Said on the cue", "enter": {"preset": "words", "at": 1.5}}]}});
    let id = add(&mut p, said, 0, 4_000_000, None);
    assert_eq!(kinds(&p, &id), ["empty_plate"], "a text whose words have not come in shows nothing");

    let ring = json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "enter": "fade", "children": [
        {"type": "ellipse", "w": 80, "h": 80, "stroke": "accent", "fill": "transparent", "strokeWidth": 6,
            "enter": {"preset": "draw", "at": 1.5}}]}});
    let id = add(&mut p, ring, 0, 4_000_000, None);
    assert_eq!(kinds(&p, &id), ["empty_plate"], "a path that draws itself shows nothing before it starts");

    let underline = json!({"artboard": {"anchor": "center"}, "root": {"type": "group", "children": [
        {"type": "text", "id": "line", "role": "title", "spans": ["The ", {"text": "spotlight", "color": "accent"}]},
        {"type": "path", "on": "line#1", "d": "M0 120 L100 120", "stroke": "accent", "strokeWidth": 8,
            "enter": {"preset": "draw", "at": 1.0, "dur": 0.1}}]}});
    let id = add(&mut p, underline, 0, 4_000_000, None);
    assert_eq!(kinds(&p, &id), ["fast_move"], "a flat line shows by its stroke");

    let quick = json!({"artboard": {"anchor": "center"}, "root": {"type": "text", "role": "body",
        "text": "A sentence far too long to read in this little time"}});
    let id = add(&mut p, quick, 0, 1_200_000, None);
    assert_eq!(kinds(&p, &id), ["reading_time"]);
}

#[test]
fn findings_see_the_safe_area_of_a_vertical_video_and_a_pop_overshooting_its_edge() {
    let mut p = project();
    (p.canvas.width, p.canvas.height) = (1080, 1920);
    let past = json!({"artboard": {"anchor": "right", "offset": [90, 0]}, "root": {"type": "text", "id": "line",
        "role": "title", "text": "Light from the window"}});
    let id = add(&mut p, past, 0, 3_000_000, None);
    let found = check::findings(&p, clip(&p, &id));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].kind, found[0].node.as_str()), ("outside_safe_area", "line"));
    assert!(found[0].message.contains("right edge"), "{}", found[0].message);

    let pop = json!({"artboard": {"anchor": "right"}, "root": {"type": "text", "role": "display", "text": "WOW",
        "enter": "pop"}});
    let id = add(&mut p, pop.clone(), 4_000_000, 3_000_000, None);
    assert_eq!(kinds(&p, &id), ["outside_safe_area"], "only while it overshoots");
    let mut still = pop;
    still["root"]["enter"] = "fade".into();
    let id = add(&mut p, still, 8_000_000, 3_000_000, None);
    assert_eq!(kinds(&p, &id), Vec::<&str>::new());
}

#[test]
fn a_label_a_phone_cannot_show_readably_is_small_on_a_vertical_video_only() {
    let label = |size: f32| json!({"artboard": {"anchor": "topLeft"}, "root": {"type": "text", "role": "label", "size": size, "text": "Tip"}});
    let mut p = project();
    let id = add(&mut p, label(24.0), 0, 3_000_000, None);
    assert_eq!(kinds(&p, &id), Vec::<&str>::new());
    (p.canvas.width, p.canvas.height) = (1080, 1920);
    assert_eq!(kinds(&p, &id), ["text_small"]);
    let id = add(&mut p, label(32.0), 4_000_000, 3_000_000, None);
    assert_eq!(kinds(&p, &id), Vec::<&str>::new());
}

#[test]
fn a_centred_graphic_a_little_beside_centred_captions_is_off_centre() {
    let mut p = project();
    (p.canvas.width, p.canvas.height) = (1080, 1920);
    p.apply(EditCmd::AddCaptions {
        segments: vec![CaptionSegment { start_us: 0, end_us: 9_000_000, text: "said here".into(), words: Vec::new() }],
        style: serde_json::from_value(json!({"fontSize": 60, "color": "#ffffff"})).unwrap(),
        anim_in: None,
        anim_out: None,
        transform: None,
        translation: None,
    })
    .unwrap();
    let title =
        |artboard: Value| json!({"artboard": artboard, "root": {"type": "text", "role": "title", "text": "Title"}});
    let id = add(&mut p, title(json!({"anchor": "top"})), 0, 3_000_000, None);
    let found = check::findings(&p, clip(&p, &id));
    assert_eq!(found.iter().map(|f| f.kind).collect::<Vec<_>>(), ["off_centre"], "{found:?}");
    assert!(found[0].message.contains("add 48 "), "{}", found[0].message);
    let moving = |enter: &str| {
        let mut scene = title(json!({"anchor": "top", "offset": [48, 0]}));
        scene["root"]["enter"] = enter.into();
        scene["root"]["exit"] = enter.into();
        scene
    };
    for fine in [
        title(json!({"anchor": "top", "offset": [48, 0]})),
        title(json!({"anchor": "topLeft"})),
        title(json!({"anchor": "top", "w": 672})),
        json!({"three": {"objects": [{"type": "sphere", "radius": 2}]}}),
        moving("slide"),
        moving("wipe"),
    ] {
        let id = add(&mut p, fine, 4_000_000, 3_000_000, None);
        assert_eq!(kinds(&p, &id), Vec::<&str>::new());
        p.apply(EditCmd::DeleteClips { clip_ids: vec![id] }).unwrap();
    }
}

#[test]
fn a_graphic_hides_its_texts_and_filled_plates_and_says_which_still_move() {
    let mut p = project();
    let card = json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "enter": {"preset": "rise", "dur": 0.6},
        "children": [
            {"type": "text", "role": "title", "text": "Spotlight"},
            {"type": "ellipse", "w": 80, "h": 80, "stroke": "accent", "fill": "transparent", "strokeWidth": 6}]}});
    let id = add(&mut p, card, 1_000_000, 4_000_000, None);
    assert_eq!(check::solid_parts(&p, clip(&p, &id), 1_000_000), vec![], "nothing before it fades in");
    let rising = check::solid_parts(&p, clip(&p, &id), 1_150_000);
    assert!(rising.len() == 2 && rising.iter().all(|s| s.moving), "{rising:?}");
    let rest = check::solid_parts(&p, clip(&p, &id), 3_000_000);
    assert_eq!(rest.len(), 2, "the plate and the title, not the ring's outline: {rest:?}");
    assert!(rest.iter().all(|s| !s.moving), "{rest:?}");
    let (plate, title) = (rest[0].rect, rest[1].rect);
    assert!(plate[0] < title[0] && title[0] + title[2] < plate[0] + plate[2] && plate[3] > title[3], "{rest:?}");

    let c = p.tracks.iter_mut().flat_map(|t| &mut t.clips).find(|c| c.id == id).unwrap();
    let ClipContent::Graphic { transform, .. } = &mut c.content else { panic!() };
    transform.x = 0.1;
    let moved = check::solid_parts(&p, clip(&p, &id), 3_000_000);
    for (before, after) in rest.iter().zip(&moved) {
        assert!((after.rect[0] - before.rect[0] - 192.0).abs() < 0.5 && after.rect[1] == before.rect[1], "{moved:?}");
    }
}

#[test]
fn a_wipe_settles_when_it_ends_and_numbers_show_their_progress_at_each_frame() {
    let mut p = project();
    let examples = guide_examples();
    let lower = add(&mut p, lower_third(), 1_000_000, 5_000_000, None);
    let times = [1_000_000, 1_300_000, 1_600_000, 3_000_000];
    let seen = check::inspect(&p, clip(&p, &lower), &times).unwrap();
    let plate = seen.motion.iter().find(|m| m.node == "root").unwrap();
    assert_eq!((plate.enter, plate.settle, plate.overshoot), (0.0, 0.6, 0.0));
    let reveal = plate.reveal.as_ref().unwrap();
    assert!(reveal[0] == 0.0 && reveal[1] > 0.5 && reveal[1] < 1.0 && reveal[3] == 1.0, "{reveal:?}");
    let texts: Vec<&str> = seen.texts.iter().map(|t| t.node.as_str()).collect();
    assert_eq!(texts, ["name"]);
    assert!(seen.without_texts["root"]["children"][0]["opacity"] == 0, "{}", seen.without_texts);

    let counter = add(&mut p, examples[1].clone(), 1_000_000, 5_000_000, Some(vec![twelve(2_000_000)]));
    let seen = check::inspect(&p, clip(&p, &counter), &[1_000_000, 2_000_000, 5_000_000]).unwrap();
    let count = seen.motion.iter().find(|m| m.node == "count").unwrap();
    assert_eq!(count.value.as_deref(), Some(&[0.0, 0.0, 12400.0][..]));
}

#[test]
fn contrast_is_the_wcag_ratio_of_text_over_what_is_behind_it() {
    let black = [[0u8, 0, 0, 255]; 16].concat();
    let (white, lowest) = check::contrast(&black, 4, [0.0, 0.0, 4.0, 4.0], [1.0, 1.0, 1.0, 1.0]).unwrap();
    assert!((white - 21.0).abs() < 1e-3 && white == lowest, "{white} {lowest}");
    let (half, _) = check::contrast(&black, 4, [0.0, 0.0, 4.0, 4.0], [1.0, 1.0, 1.0, 0.5]).unwrap();
    assert!((5.0..6.0).contains(&half), "{half}");
    assert_eq!(check::contrast(&black, 4, [8.0, 8.0, 9.0, 9.0], [1.0; 4]), None);
}

#[test]
fn a_new_scene_keeps_the_values_it_still_takes() {
    let values_of = |p: &Project, id: &str| match &clip(p, id).content {
        ClipContent::Graphic { values, .. } => values.clone(),
        _ => unreachable!(),
    };
    let mut p = project();
    let id = add(&mut p, lower_third(), 1_000_000, 5_000_000, None);
    let renamed = BTreeMap::from([("name".to_owned(), GraphicValue::Text("Tomáš Mach".into()))]);
    let rename = EditCmd::UpdateGraphic {
        clip_id: id.clone(),
        scene: None,
        set: None,
        values: Some(renamed.clone()),
        cues: None,
    };
    p.apply(rename).unwrap();

    let mut rebuilt = lower_third();
    rebuilt["root"]["enter"] = json!("fade");
    p.apply(EditCmd::UpdateGraphic { clip_id: id.clone(), scene: Some(rebuilt), set: None, values: None, cues: None })
        .unwrap();
    assert_eq!(values_of(&p, &id), renamed, "a rebuilt scene keeps the name the user typed");

    let mut counter = lower_third();
    counter["root"]["children"] = json!([{"type": "number", "id": "name", "value": 12}]);
    p.apply(EditCmd::UpdateGraphic { clip_id: id.clone(), scene: Some(counter), set: None, values: None, cues: None })
        .unwrap();
    assert!(values_of(&p, &id).is_empty(), "a text cannot set the number that took its input's place");
}

fn laid(scene: &Value) -> layout::Laid {
    let values = BTreeMap::new();
    let parts = Parts { scene, values: &values, cues: &[], scene_us: 4_000_000, offset_us: 0 };
    let (spec, moves) = spec(parts, false).unwrap();
    layout::lay_out_scene(
        &mut state().fonts,
        &spec,
        &moves,
        &project().canvas,
        &BTreeMap::new(),
        4.0,
        &Default::default(),
    )
    .unwrap()
}

#[test]
fn a_growing_stack_makes_room_for_a_late_item_ahead_of_its_entrance_and_its_underline_moves_with_it() {
    let list = json!({"artboard": {"anchor": "bottomLeft"}, "root": {"type": "plate", "grow": true, "children": [
        {"type": "text", "role": "title", "text": "Checklist"},
        {"type": "text", "role": "body", "text": "Arrives late", "enter": {"preset": "rise", "at": 2.0}},
        {"type": "text", "id": "last", "role": "body", "text": "Shown from the start"},
        {"type": "path", "on": "last", "d": "M0 120 L100 120", "stroke": "accent"},
    ]}});
    let laid = laid(&list);
    let root = &laid.root;
    let (late, last) = (&root.children[1], &root.children[2]);
    let room = last.y - late.y;
    let size = |t: f64| grow::size_at(root, t);
    assert!((size(1.0).1 - (root.h - room)).abs() < 0.01, "{:?} {} {room}", size(1.0), root.h);
    assert!((size(3.0).0 - root.w).abs() < 0.01 && (size(3.0).1 - root.h).abs() < 0.01, "whole once it is in");
    let moved = |t: f64| grow::shifts(root, t)[2].dy;
    assert!((moved(1.0) + room).abs() < 0.01 && moved(3.0).abs() < 0.01);
    let path: Vec<f32> = [1.0, 2.1, 2.3, 3.0].map(|t| grow::shifts(root, t)[3].dy).into();
    assert_eq!(path, [1.0, 2.1, 2.3, 3.0].map(moved), "the underline stays on its line");
    let heights: Vec<f32> = (0..=80).map(|i| size(2.0 + i as f64 * 0.01).1).collect();
    assert!(heights.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 8.0), "grows without a jump: {heights:?}");
    for t in [1.0, 2.2, 3.0] {
        let bottom = root.y + grow::root_shift(root, t).dy + size(t).1;
        assert!((bottom - (root.y + root.h)).abs() < 0.01, "keeps the anchored bottom edge at {t}");
    }
}

fn term_card(grow: bool) -> Value {
    json!({"artboard": {"anchor": "right"}, "root": {"type": "plate", "grow": grow, "enter": "wipe", "children": [
        {"type": "text", "role": "label", "color": "muted", "text": "In psychology", "enter": {"preset": "rise", "at": 0.15}},
        {"type": "text", "id": "term", "role": "title", "text": "The spotlight effect", "enter": {"preset": "rise", "at": 0.25}},
        {"type": "text", "role": "body", "color": "muted", "text": "Feeling like everyone is watching you",
            "enter": {"preset": "rise", "at": 2.5}},
    ]}})
}

#[test]
fn a_plate_that_waits_half_empty_for_its_last_line_says_so_unless_it_grows() {
    let mut p = project();
    let id = add(&mut p, term_card(false), 0, 6_000_000, None);
    let found = check::findings(&p, clip(&p, &id));
    assert_eq!(found.iter().map(|f| f.kind).collect::<Vec<_>>(), ["largely_empty"], "{found:?}");
    assert!(found[0].message.contains("\"grow\": true"), "{}", found[0].message);
    let id = add(&mut p, term_card(true), 7_000_000, 6_000_000, None);
    assert_eq!(kinds(&p, &id), Vec::<&str>::new());
    let padded = json!({"artboard": {"anchor": "bottomRight"}, "root": {"type": "plate",
        "enter": {"preset": "wipe", "dur": 0.6, "from": "right"}, "exit": {"preset": "wipe", "from": "right"},
        "children": [{"type": "row", "gap": 20, "children": [
            {"type": "box", "w": 6, "h": "fill", "radius": 3, "fill": "accent",
                "enter": {"preset": "grow", "at": 0.2, "dur": 0.5, "from": "top"}},
            {"type": "stack", "gap": 12, "clip": true, "enter": {"preset": "rise", "at": 0.25, "stagger": 0.08},
                "children": [
                    {"type": "text", "role": "title", "text": "Dianne Glavaš", "maxLines": 1},
                    {"type": "text", "role": "label", "color": "muted", "text": "Solo Table Theory"}]}]}]}});
    let id = add(&mut p, padded, 14_000_000, 5_000_000, None);
    assert_eq!(kinds(&p, &id), Vec::<&str>::new(), "a padded lower third is not empty");

    for (bad, why) in [
        (json!({"type": "text", "text": "Hi", "grow": true}), "grow works on a stack, row, plate or group"),
        (json!({"type": "stack", "grow": "yes", "children": []}), "expected a boolean"),
    ] {
        let mut scene = term_card(true);
        scene["root"]["children"][0] = bad;
        let cmd =
            EditCmd::AddGraphic { start_us: 0, duration_us: None, scene, values: None, cues: None, transform: None };
        let error = p.apply(cmd).unwrap_err().to_string();
        assert!(
            error.contains("GRAPHIC_BROKEN") && error.contains("root.children[0]") && error.contains(why),
            "{error}"
        );
    }
}

#[test]
fn a_ticker_plate_is_not_largely_empty_while_its_strip_runs_through_the_window() {
    let names = ["Figma", "Notion", "Linear", "Slack", "Stripe"];
    let strip = json!({"type": "row", "w": 840, "gap": 56, "place": "left",
        "x": [{"at": 0, "value": 250}, {"at": "end", "value": -580, "ease": "linear"}],
        "children": names.map(|name| json!({"type": "text", "role": "body", "text": name, "maxLines": 1}))});
    let ticker = json!({"artboard": {"anchor": "top", "w": 672}, "root": {"type": "plate", "w": "fill", "gap": 16,
        "enter": {"preset": "rise", "dur": 0.5}, "children": [
            {"type": "text", "role": "label", "text": "Works with"},
            {"type": "group", "w": "fill", "h": 48, "clip": true, "children": [strip]}]}});
    let mut p = project();
    let id = add(&mut p, ticker, 0, 5_400_000, None);
    assert!(!kinds(&p, &id).contains(&"largely_empty"), "{:?}", kinds(&p, &id));
}

fn vertical() -> Project {
    let mut p = project();
    (p.canvas.width, p.canvas.height) = (1080, 1920);
    p
}

fn laid_on(p: &Project, scene: &Value) -> layout::Laid {
    let values = BTreeMap::new();
    let parts = Parts { scene, values: &values, cues: &[], scene_us: 5_000_000, offset_us: 0 };
    let (spec, moves) = spec(parts, false).unwrap();
    layout::lay_out_scene(&mut state().fonts, &spec, &moves, &p.canvas, &BTreeMap::new(), 5.0, &Default::default())
        .unwrap()
}

fn find<'a>(n: &'a layout::LNode, id: &str) -> Option<&'a layout::LNode> {
    if n.id.as_deref() == Some(id) {
        return Some(n);
    }
    n.children.iter().find_map(|c| find(c, id))
}

fn node<'a>(n: &'a layout::LNode, id: &str) -> &'a layout::LNode {
    find(n, id).unwrap_or_else(|| panic!("no node {id}"))
}

/// Every node's box on the canvas in u, as laid out.
fn canvas_boxes(laid: &layout::Laid) -> Vec<(String, [f32; 4])> {
    fn walk(n: &layout::LNode, at: (f32, f32), laid: &layout::Laid, out: &mut Vec<(String, [f32; 4])>) {
        let (x, y) = (at.0 + n.x, at.1 + n.y);
        let [ax, ay, ..] = laid.artboard;
        let b = [x, y, x + n.w, y + n.h].map(|v| v * laid.fit);
        out.push((n.path.clone(), [ax + b[0], ay + b[1], ax + b[2], ay + b[3]]));
        for c in &n.children {
            walk(c, (x, y), laid, out);
        }
    }
    let mut out = Vec::new();
    walk(&laid.root, (0.0, 0.0), laid, &mut out);
    out
}

fn text_size(n: &layout::LNode) -> f32 {
    match &n.content {
        layout::Content::Text { tl, .. } => tl.size,
        layout::Content::Number(num) => num.style.size,
        _ => panic!("{} is no text", n.path),
    }
}

fn bar_chart() -> Value {
    let column = |price: &str, value: f64, name: &str, text: &str| {
        json!({"type": "stack", "align": "center", "gap": 16, "children": [
            {"type": "number", "id": price, "role": "title", "prefix": "$", "value": value},
            {"type": "box", "fill": "accent", "radius": 8, "w": 112, "h": {"value": price, "of": ["p1", "p2", "p3"], "max": 220}},
            {"type": "text", "id": name, "role": "body", "maxLines": 1, "text": text}]})
    };
    json!({"artboard": {"anchor": "bottomRight"}, "root": {"type": "plate", "gap": 24, "children": [
        {"type": "text", "id": "title", "role": "label", "color": "muted", "text": "Price per month, billed yearly in USD"},
        {"type": "row", "gap": 40, "align": "end", "children": [
            column("p1", 9.0, "n1", "Starter for freelancers"),
            column("p2", 19.0, "n2", "Pro for small teams"),
            column("p3", 49000.0, "n3", "Team for companies")]}]}})
}

#[test]
fn a_row_too_wide_for_the_safe_area_shares_its_width_and_cuts_its_names_instead_of_leaving_the_canvas() {
    let mut p = vertical();
    let laid = laid_on(&p, &bar_chart());
    let safe = layout::Canvas::of(&p.canvas).safe();
    for (path, b) in canvas_boxes(&laid) {
        assert!(
            b[0] >= safe[0] - 1.0 && b[2] <= safe[2] + 1.0 && b[1] >= safe[1] - 1.0 && b[3] <= safe[3] + 1.0,
            "{path} at {b:?} is outside the safe area {safe:?}"
        );
    }
    let layout::Content::Number(num) = &node(&laid.root, "p3").content else { panic!("p3 is a number") };
    let run = [text::Run { text: num.fmt.format(num.base), color: num.color, weight: num.weight }];
    let drawn = text::lay_out(&mut state().fonts, &run, &num.style, 1e6, None);
    assert!(!drawn.cut && drawn.w <= num.reserved + 0.5, "$49,000 draws {} u in a box of {} u", drawn.w, num.reserved);
    let prices = ["p1", "p2", "p3"].map(|id| text_size(node(&laid.root, id)));
    assert!(prices.iter().all(|s| *s == prices[2]), "the prices of one chart share a size: {prices:?}");

    let id = add(&mut p, bar_chart(), 0, 5_000_000, None);
    let found = check::findings(&p, clip(&p, &id));
    let named: Vec<(&str, &str)> = found.iter().map(|f| (f.kind, f.node.as_str())).collect();
    let cut = ["n1", "n2", "n3"].map(|n| ("text_cut", n));
    let small = ["n1", "n2", "n3", "title"].map(|n| ("text_small", n));
    let expected: Vec<(&str, &str)> = cut.into_iter().chain(small).collect();
    assert_eq!(named, expected, "{found:?}");
}

#[test]
fn content_wider_than_the_safe_area_is_drawn_smaller_and_says_which_texts_end_up_too_small() {
    let mut p = vertical();
    let wide = json!({"artboard": {"anchor": "center"}, "root": {"type": "stack", "children": [
        {"type": "text", "id": "note", "role": "body", "text": "Too wide"},
        {"type": "box", "w": 900, "h": 40}]}});
    let laid = laid_on(&p, &wide);
    let safe = layout::Canvas::of(&p.canvas).safe();
    assert!(laid.fit < 1.0, "{}", laid.fit);
    for (path, b) in canvas_boxes(&laid) {
        assert!(b[0] >= safe[0] - 1.0 && b[2] <= safe[2] + 1.0, "{path} at {b:?} is outside the safe area {safe:?}");
    }
    let id = add(&mut p, wide, 0, 5_000_000, None);
    assert_eq!(kinds(&p, &id), ["text_small"]);
}

#[test]
fn a_text_past_the_edge_of_a_plate_around_its_row_is_found() {
    let mut p = project();
    let over = json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "w": 300, "padding": 16, "children": [
        {"type": "row", "children": [{"type": "box", "w": 280, "h": 40}, {"type": "number", "id": "count", "value": 12345}]}]}});
    let id = add(&mut p, over, 0, 5_000_000, None);
    let found = check::findings(&p, clip(&p, &id));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].kind, found[0].node.as_str()), ("past_edge", "count"));
    assert!(found[0].message.contains("right edge of the plate \"root\""), "{}", found[0].message);
}

#[test]
fn the_items_of_a_list_share_the_size_the_longest_of_them_fits() {
    let p = vertical();
    let stop = |id: &str, text: &str| {
        json!({"type": "row", "align": "center", "gap": 20, "children": [
            {"type": "ellipse", "w": 16, "h": 16, "fill": "accent"},
            {"type": "text", "id": id, "role": "body", "maxLines": 1, "text": text}]})
    };
    let route = json!({"artboard": {"anchor": "topLeft"}, "root": {"type": "plate", "gap": 24, "children": [
        {"type": "text", "id": "title", "role": "label", "color": "muted", "text": "Pärnu coastal meadow and beach trail"},
        {"type": "stack", "gap": 8, "children": [
            stop("start", "The old wooden boardwalk by the reed pond"),
            {"type": "box", "w": 2, "h": 24, "fill": "#FFFFFF66"},
            stop("via", "Across the coastal meadow and the dunes"),
            {"type": "box", "w": 2, "h": 24, "fill": "#FFFFFF66"},
            stop("finish", "Beach promenade")]}]}});
    let laid = laid_on(&p, &route);
    let sizes = ["start", "via", "finish"].map(|id| text_size(node(&laid.root, id)));
    assert!(sizes.iter().all(|s| *s == sizes[0]) && sizes[0] < 36.0, "{sizes:?}");

    let lines = json!({"artboard": {"anchor": "center", "w": 400}, "root": {"type": "stack", "children": [
        {"type": "text", "id": "head", "role": "title", "text": "Heading"},
        {"type": "text", "id": "short", "role": "body", "maxLines": 1, "text": "Short"},
        {"type": "text", "id": "long", "role": "body", "maxLines": 1, "text": "A much longer line that has to shrink to fit"}]}});
    let laid = laid_on(&project(), &lines);
    let [head, short, long] = ["head", "short", "long"].map(|id| text_size(node(&laid.root, id)));
    assert!(short == long && long < 36.0, "{short} {long}");
    assert_eq!(head, 56.0, "a text of another role keeps its own size");
}

#[test]
fn a_strip_running_through_a_clipped_window_is_not_past_its_edge_but_one_standing_still_is() {
    let ticker = |moving: bool| {
        let names = ["Figma", "Notion", "Linear", "Slack", "Stripe"];
        let mut strip = json!({"type": "row", "w": 840, "gap": 56, "place": "left", "children":
            names.map(|name| json!({"type": "text", "role": "body", "text": name, "maxLines": 1}))});
        if moving {
            strip["x"] = json!([{"at": 0, "value": 250}, {"at": "end", "value": -580, "ease": "linear"}]);
        }
        json!({"artboard": {"anchor": "top", "w": 672}, "root": {"type": "plate", "w": "fill", "gap": 16, "children": [
            {"type": "text", "role": "label", "text": "Works with"},
            {"type": "group", "w": "fill", "h": 48, "clip": true, "children": [strip]}]}})
    };
    let mut p = project();
    let id = add(&mut p, ticker(true), 0, 5_400_000, None);
    assert!(!kinds(&p, &id).contains(&"past_edge"), "{:?}", kinds(&p, &id));
    let id = add(&mut p, ticker(false), 6_000_000, 5_400_000, None);
    assert!(kinds(&p, &id).contains(&"past_edge"), "{:?}", kinds(&p, &id));
}

#[test]
fn every_bundled_font_draws_its_own_spaces_and_digits_at_every_weight() {
    let mut fonts = text::Fonts::bundled();
    for family in fonts.families.clone() {
        let st = text::TextStyle {
            family: family.clone(),
            size: 100.0,
            min_size: 100.0,
            max_lines: 1,
            tracking: 0.0,
            line_height: 1.2,
            align: 0.0,
            tnum: false,
            balance: false,
            ellipsis: true,
        };
        let mut gap = |weight: u16| {
            let run = text::Run { text: "two words 123".into(), color: [1.0; 4], weight };
            let tl = text::lay_out(&mut fonts, &[run], &st, 1e6, None);
            for g in &tl.glyphs {
                let face = fonts.fs.db().face(g.glyph.font_id).unwrap();
                assert!(face.families.iter().any(|(name, _)| *name == family), "{family} at {weight}: {face:?}");
            }
            tl.words[1][0] - tl.words[0][2]
        };
        for weight in (100..=900).step_by(100) {
            let space = gap(weight);
            assert!(space < 50.0, "{family} at {weight}: a space {space} px wide at 100 px");
        }
        if family == "Poppins" {
            assert_eq!(gap(800), gap(700), "Poppins has no 800 and draws its 700, spaces included");
        }
    }
}

fn laid_with_pictures(p: &Project, scene: &Value) -> layout::Laid {
    let values = BTreeMap::new();
    let parts = Parts { scene, values: &values, cues: &[], scene_us: 4_000_000, offset_us: 0 };
    let (spec, moves) = spec(parts, false).unwrap();
    let images = image::sizes(p, scene);
    layout::lay_out_scene(&mut state().fonts, &spec, &moves, &p.canvas, &BTreeMap::new(), 4.0, &images).unwrap()
}

#[test]
fn an_image_is_sized_by_its_picture_and_a_mark_on_it_sits_beside_it_in_its_container() {
    let mut p = project();
    p.apply(EditCmd::AddAssets { assets: vec![picture_asset("shot", (1200, 1000))] }).unwrap();
    let scene = |image: Value| {
        json!({"artboard": {"anchor": "center"}, "root": {"type": "group", "children": [
            {"type": "group", "id": "zoom", "scale": 1.5, "children": [image,
                {"type": "path", "id": "mark", "on": "img", "d": "M10 50 L90 50", "stroke": "accent", "strokeWidth": 20,
                    "blend": "multiply"}]}]}})
    };
    let laid = laid_with_pictures(
        &p,
        &scene(json!({"type": "image", "id": "img", "assetId": "shot", "w": 600, "crop": [0, 0, 0, 0.5]})),
    );
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let img = find(&laid.root, "img").unwrap();
    assert!(
        near(img.w, 600.0) && near(img.h, 250.0),
        "half of a 1200 x 1000 picture at 600 u wide: {} x {}",
        img.w,
        img.h
    );
    let zoom = find(&laid.root, "zoom").unwrap();
    assert!(zoom.children.iter().any(|c| c.id.as_deref() == Some("mark")), "the mark moves and zooms with the image");
    let mark = find(&laid.root, "mark").unwrap();
    let layout::Content::Shape(shape) = &mark.content else { panic!("the mark is drawn") };
    assert_eq!(shape.blend, layout::Blend::Multiply);
    let b = kurbo::Shape::bounding_box(&shape.path);
    let (got, want) = ([b.x0, b.y0, b.x1].map(|v| v as f32), [img.x + 60.0, img.y + 125.0, img.x + 540.0]);
    assert!(got.iter().zip(want).all(|(a, b)| near(*a, b)), "{got:?} is not {want:?}");

    let laid = laid_with_pictures(&p, &scene(json!({"type": "image", "id": "img", "assetId": "shot", "h": 500})));
    let tall = find(&laid.root, "img").unwrap();
    assert!(near(tall.w, 600.0) && near(tall.h, 500.0), "{} x {}", tall.w, tall.h);
    let laid =
        laid_with_pictures(&p, &scene(json!({"type": "image", "id": "img", "assetId": "shot", "w": 600, "h": 200})));
    let layout::Content::Image(cover) = &find(&laid.root, "img").unwrap().content else { panic!("an image") };
    let want = [0.0, 0.3, 1.0, 0.7];
    assert!(
        cover.src.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4),
        "a wide box shows the middle: {:?}",
        cover.src
    );
}

#[test]
fn an_image_refuses_media_it_cannot_show_and_goes_with_its_picture() {
    let mut p = project();
    p.apply(EditCmd::AddAssets { assets: vec![picture_asset("shot", (800, 600))] }).unwrap();
    let with = |id: &str| {
        json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "children": [
            {"type": "image", "assetId": id, "w": 400}]}})
    };
    let refused = |p: &mut Project, scene: Value| {
        let cmd = EditCmd::AddGraphic {
            start_us: 0,
            duration_us: Some(3_000_000),
            scene,
            values: None,
            cues: None,
            transform: None,
        };
        p.apply(cmd).unwrap_err().to_string()
    };
    let video = refused(&mut p, with("talk"));
    assert!(video.starts_with("GRAPHIC_BROKEN: root.children[0]"), "{video}");
    assert!(video.contains("addPictureInPicture") && video.contains("addOverlay"), "{video}");
    assert!(refused(&mut p, with("nope")).contains("names no media"));
    let blended =
        json!({"artboard": {"anchor": "center"}, "root": {"type": "text", "text": "Hi", "blend": "multiply"}});
    assert!(refused(&mut p, blended).contains("blend works on a box, ellipse or path"));

    let id = add(&mut p, with("shot"), 0, 3_000_000, None);
    assert!(issues(&p).iter().any(|(clip, why)| *clip == id && why.contains("is missing")), "{:?}", issues(&p));
    let copied = crate::edit::CopiedClip {
        clip: clip(&p, &id).clone(),
        track_id: p.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == id)).unwrap().id.clone(),
        track_kind: crate::model::TrackKind::Video,
        keep_in_place: false,
    };
    p.apply(EditCmd::RemoveAsset { asset_id: "shot".into() }).unwrap();
    assert!(graphics(&p).is_empty(), "a graphic that shows the picture goes with it");
    let paste = EditCmd::PasteClips { clips: vec![copied], at_us: 0 };
    assert_eq!(p.apply(paste).unwrap_err().to_string(), "The copied media is no longer in the project");
}

/// The alpha of the graphic's picture at `t_us`, a row of `width` pixels after another.
fn alpha(p: &Project, id: &str, t_us: i64) -> (Vec<u8>, usize) {
    let image = picture(p, clip(p, id), t_us, 0.5).unwrap();
    (image.data.iter().skip(3).step_by(4).copied().collect(), image.width as usize)
}

/// The first and last columns of row `y` with an alpha of at least `min`.
fn span(alpha: &(Vec<u8>, usize), y: usize, min: u8) -> Option<(usize, usize)> {
    let row = &alpha.0[y * alpha.1..(y + 1) * alpha.1];
    Some((row.iter().position(|a| *a >= min)?, row.iter().rposition(|a| *a >= min)?))
}

fn rows(alpha: &(Vec<u8>, usize), min: u8) -> Vec<usize> {
    (0..alpha.0.len() / alpha.1).filter(|&y| span(alpha, y, min).is_some()).collect()
}

/// The steepest step of alpha between two pixels one above the other, as a share of the most alpha: near 1 at a
/// sharp edge, small when blurred.
fn sharpness(alpha: &(Vec<u8>, usize)) -> f32 {
    let (a, w) = (&alpha.0, alpha.1);
    let most = a.iter().copied().max().unwrap_or(0).max(1) as f32;
    let step = (w..a.len()).map(|i| a[i].abs_diff(a[i - w])).max().unwrap_or(0);
    step as f32 / most
}

#[test]
fn a_card_flips_up_in_perspective_and_lands_on_the_picture_it_has_without_the_flip() {
    let mut p = project();
    let card = |enter: &str| {
        json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "w": 800, "fill": "#F4F1EA", "enter": enter,
            "exit": "none", "children": [{"type": "text", "role": "title", "text": "Shoot towards the window", "color": "ink"}]}})
    };
    let flip = add(&mut p, card("flip"), 0, 3_000_000, None);
    let flat = add(&mut p, card("fade"), 4_000_000, 3_000_000, None);
    let tipped = alpha(&p, &flip, 40_000);
    let lit = rows(&tipped, 32);
    let (top, bottom) = (span(&tipped, lit[3], 32).unwrap(), span(&tipped, lit[lit.len() - 4], 32).unwrap());
    assert!(top.1 - top.0 + 8 < bottom.1 - bottom.0, "the far top edge is narrower: {top:?} {bottom:?}");
    let rest = rows(&alpha(&p, &flat, 5_500_000), 32);
    assert!(lit.len() * 3 < rest.len() * 2, "tipped away, it is shorter: {} of {}", lit.len(), rest.len());
    assert!(lit.last().unwrap().abs_diff(*rest.last().unwrap()) <= 1, "it swings about its bottom edge");
    assert_eq!(pixels(&p, &flip, 1_500_000), pixels(&p, &flat, 5_500_000), "no jump where the flip ends");

    let seen = check::inspect(&p, clip(&p, &flip), &[0, 1_000_000]).unwrap();
    let root = seen.motion.iter().find(|m| m.node == "root").unwrap();
    assert!(root.peak_tilt.is_some_and(|v| v > 300.0), "{root:?}");
    assert_eq!(kinds(&p, &flip), Vec::<&str>::new());
}

#[test]
fn a_shadow_follows_the_outline_and_a_blur_sharpens_into_the_still_picture() {
    let mut p = project();
    let dot = |shadow: Value| {
        json!({"artboard": {"anchor": "center"}, "root": {"type": "ellipse", "w": 200, "h": 200, "fill": "accent",
            "shadow": shadow, "enter": "none", "exit": "none"}})
    };
    let (plain, shadowed) = (
        add(&mut p, dot(json!(false)), 0, 2_000_000, None),
        add(&mut p, dot(json!({"blur": 8, "y": 30})), 0, 2_000_000, None),
    );
    let (plain, shadowed) = (alpha(&p, &plain, 1_000_000), alpha(&p, &shadowed, 1_000_000));
    assert_eq!(plain.1, shadowed.1, "the shadow fits the picture's margin");
    let solid = rows(&plain, 128);
    let cy = (solid[0] + solid[solid.len() - 1]) / 2;
    let (x0, x1) = span(&plain, cy, 128).unwrap();
    let (cx, r, dy, w) = ((x0 + x1) / 2, (x1 - x0) / 2, 15, plain.1);
    assert_eq!(plain.0[(cy + r + 8) * w + cx], 0);
    assert!(shadowed.0[(cy + r + 8) * w + cx] > 60, "the shadow shows under the dot");
    assert_eq!(shadowed.0[(cy + dy + r - 2) * w + cx - r + 2], 0, "round like the dot, not its box");

    let card = |enter: &str| {
        json!({"artboard": {"anchor": "center"}, "root": {"type": "plate", "fill": "#F4F1EA", "enter": enter,
            "exit": "none", "children": [{"type": "text", "role": "title", "text": "Sharp", "color": "ink"}]}})
    };
    let focus = add(&mut p, card("focus"), 3_000_000, 3_000_000, None);
    let still = add(&mut p, card("fade"), 7_000_000, 3_000_000, None);
    let (soft, sharp) = (sharpness(&alpha(&p, &focus, 3_050_000)), sharpness(&alpha(&p, &still, 8_000_000)));
    assert!(soft * 2.0 < sharp, "blurred while it comes in: {soft} {sharp}");
    assert_eq!(pixels(&p, &focus, 4_500_000), pixels(&p, &still, 8_500_000), "sharp once it has come in");
    assert_eq!(kinds(&p, &focus), Vec::<&str>::new());

    let mut blurred = card("fade");
    blurred["root"]["children"][0]["blur"] = 3.into();
    let id = add(&mut p, blurred, 11_000_000, 3_000_000, None);
    assert!(kinds(&p, &id).contains(&"text_blurred"), "{:?}", kinds(&p, &id));
}

#[test]
fn a_shadow_is_a_switch_on_text_and_needs_a_fill_to_take_its_own_look() {
    let p = project();
    let refused = |root: Value| {
        let scene = json!({"artboard": {"anchor": "center"}, "root": root});
        let parts = Parts { scene: &scene, values: &BTreeMap::new(), cues: &[], scene_us: 2_000_000, offset_us: 0 };
        check(&p, parts, 2_000_000).unwrap_err()
    };
    let text = refused(json!({"type": "text", "text": "Hi", "shadow": {"blur": 4}}));
    assert!(text.contains("true or false"), "{text}");
    let path = refused(json!({"type": "path", "d": "M0 0 L100 0", "shadow": {"y": 4}}));
    assert!(path.contains("with a fill"), "{path}");
    let far = refused(json!({"type": "box", "w": 10, "h": 10, "shadow": {"blur": 500}}));
    assert!(far.contains("blur is from 0 to 200"), "{far}");
}

#[test]
fn a_set_replaces_or_removes_a_whole_named_object() {
    let mut scene = json!({"three": {"objects": [{"type": "group", "children": [
        {"type": "sphere", "id": "sun", "radius": 1}, {"type": "box", "id": "crate"},
    ]}]}});
    super::scene::set(&mut scene, "#sun", json!({"type": "sphere", "radius": 3})).unwrap();
    super::scene::set(&mut scene, "#crate", Value::Null).unwrap();
    assert_eq!(scene["three"]["objects"][0]["children"], json!([{"type": "sphere", "id": "sun", "radius": 3}]));
    assert!(super::scene::set(&mut scene, "#crate", Value::Null).is_err());
    assert!(super::scene::set(&mut scene, "#sun", json!(4)).is_err());
}
