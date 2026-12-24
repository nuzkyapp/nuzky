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
        empty_shot: false,
        speech: None,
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

/// The scenes of the guide's examples, in order.
fn guide_examples() -> Vec<Value> {
    concat!(
        include_str!("../../../../skills/nuzky-edit/motion-graphics.md"),
        include_str!("../../../../skills/nuzky-edit/how-to-3d.md")
    )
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
        (examples[2].clone(), Some(vec![said])),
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
    let id = add(&mut vertical, examples[3].clone(), 6_500_000, 6_000_000, Some(steps.into()));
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
        segments: vec![CaptionSegment {
            start_us: 0,
            end_us: 9_000_000,
            text: "said here".into(),
            words: Vec::new(),
            reading: None,
        }],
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
    let paste = EditCmd::PasteClips { clips: vec![copied], at_us: 0, unit: None };
    assert_eq!(p.apply(paste).unwrap_err().to_string(), "The copied media is no longer in the project");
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
