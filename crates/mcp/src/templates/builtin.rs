//! The templates made by Nuzky, to have something to try at the start. Their music and sounds are the CC0 ones built
//! into Nuzky, and everything else in them is Nuzky's own.

use std::path::Path;

use anyhow::{Context, Result};
use nuzky_engine::Project;
use nuzky_engine::edit::{caption_preset, media, new_id, text_preset};
use nuzky_engine::export::frame_time_us;
use nuzky_engine::model::{
    Animation, AnimationKind, Asset, CaptionLook, Clip, ClipContent, Ease, Keyframe, TextStyle, Track, TrackKind,
    Transform, Transition, TransitionKind,
};

pub const IDS: [&str; 3] = ["nuzky-quick-cuts", "nuzky-before-and-after", "nuzky-three-tips"];

const WHOLE: (u32, u32) = (1080, 1920);
const HALF: (u32, u32) = (1080, 960);

pub fn poster(id: &str) -> Option<&'static [u8]> {
    match id {
        "nuzky-quick-cuts" => Some(include_bytes!("../../../../assets/templates/quick-cuts.jpg")),
        "nuzky-before-and-after" => Some(include_bytes!("../../../../assets/templates/before-and-after.jpg")),
        "nuzky-three-tips" => Some(include_bytes!("../../../../assets/templates/three-tips.jpg")),
        _ => None,
    }
}

pub fn template(id: &str) -> Result<(String, Project)> {
    let (name, project) = match id {
        "nuzky-quick-cuts" => ("Quick cuts", quick_cuts()?),
        "nuzky-before-and-after" => ("Before and after", before_and_after()?),
        "nuzky-three-tips" => ("Three tips", three_tips()?),
        _ => anyhow::bail!("UNKNOWN_TEMPLATE: Nuzky has no template {id}"),
    };
    Ok((name.to_owned(), project))
}

/// A template being put together. Times are seconds, set on the nearest frame.
struct Builder {
    project: Project,
}

impl Builder {
    fn new() -> Self {
        Self { project: Project::new("Template") }
    }

    fn at(&self, seconds: f64) -> i64 {
        let fps = self.project.canvas.fps;
        frame_time_us((seconds * f64::from(fps)).round() as u64, fps)
    }

    fn clip(&self, from: f64, to: f64, content: ClipContent) -> Clip {
        let start = self.at(from);
        Clip::new(new_id(), start, self.at(to) - start, content)
    }

    /// An empty shot on the main track, after the ones there.
    fn shot(&mut self, name: &str, size: (u32, u32), to: f64, volume: f32) -> Result<&mut Clip> {
        let from = self.project.tracks[0].clips.last().map_or(0, Clip::end_us) as f64 / 1e6;
        let clip = self.empty(name, size, from, to, volume)?;
        self.project.tracks[0].clips.push(clip);
        Ok(self.project.tracks[0].clips.last_mut().expect("just added"))
    }

    fn empty(&mut self, name: &str, size: (u32, u32), from: f64, to: f64, volume: f32) -> Result<Clip> {
        let place = super::empty_shot(name.to_owned(), size)?;
        let mut content = media(&place, Transform::default(), None);
        if let ClipContent::Media { volume: v, .. } = &mut content {
            *v = volume;
        }
        self.project.assets.push(place);
        Ok(self.clip(from, to, content))
    }

    fn track(&mut self, kind: TrackKind, name: &str, keep_in_place: bool, clips: Vec<Clip>) {
        self.project.tracks.push(Track {
            id: new_id(),
            kind,
            name: name.to_owned(),
            muted: false,
            hidden: false,
            keep_in_place,
            locked: false,
            clips,
            translation: None,
        });
    }

    fn sound(&mut self, id: &str) -> Result<Asset> {
        let id = format!("nuzky:{id}");
        if let Some(there) = crate::sounds::existing(&self.project.assets, &id) {
            return Ok(there.clone());
        }
        let asset = crate::sounds::asset(&id, Path::new(""), || false, |_| {})?;
        self.project.assets.push(asset.clone());
        Ok(asset)
    }

    /// The song from `from` of its file, to the end of the video, faded out over its last second.
    fn music(&mut self, id: &str, from: f64, volume: f32, duck: f32) -> Result<()> {
        let song = self.sound(id)?;
        let mut content = media(&song, Transform::default(), None);
        if let ClipContent::Media { source_in_us, volume: v, fade_out_us, duck_db, .. } = &mut content {
            (*source_in_us, *v, *fade_out_us, *duck_db) = ((from * 1e6) as i64, volume, 1_000_000, duck);
        }
        let clip = Clip::new(new_id(), 0, self.project.duration_us(), content);
        self.track(TrackKind::Audio, "Music", true, vec![clip]);
        Ok(())
    }

    /// A built-in sound at each of `times`.
    fn effect(&mut self, id: &str, volume: f32, times: &[f64]) -> Result<Vec<Clip>> {
        let sound = self.sound(id)?;
        let clips = times.iter().map(|&time| {
            let mut content = media(&sound, Transform::default(), None);
            if let ClipContent::Media { volume: v, .. } = &mut content {
                *v = volume;
            }
            Clip::new(new_id(), self.at(time), sound.duration_us, content)
        });
        Ok(clips.collect())
    }

    /// A text in the look `preset` of the Text tab, its middle `y` of the frame's height under the frame's middle.
    fn text(&self, preset: &str, size: f32, (from, to): (f64, f64), y: f32, text: &str) -> Result<Clip> {
        let look = text_preset(preset).with_context(|| format!("no text style {preset}"))?;
        let style = TextStyle { font_size: size, max_width: Some(900.0), ..look.style.clone() };
        let transform = Transform { y, ..Transform::default() };
        let content = ClipContent::Text { text: text.to_owned(), style, transform, words: Vec::new() };
        let mut clip = self.clip(from, to, content);
        clip.anim_in = Some(Animation { kind: AnimationKind::Pop, duration_us: 300_000 });
        Ok(clip)
    }

    fn done(mut self) -> Result<Project> {
        self.project.version = self.project.format();
        nuzky_session::validate(&self.project)?;
        Ok(self.project)
    }
}

/// Slowly closer over the whole clip.
fn push_in(clip: &mut Clip, to: f32) {
    let key =
        |t_us, scale| Keyframe { t_us, transform: Transform { scale, ..Transform::default() }, ease: Ease::Linear };
    clip.keyframes = vec![key(0, 1.0), key(clip.duration_us, to)];
}

fn cut_with(clip: &mut Clip, kind: TransitionKind, duration_us: i64) {
    clip.transition_in = Some(Transition::new(kind, duration_us));
}

/// Ten shots on a steady 120 beats a minute: a title, a run of fast cuts and a calm end.
fn quick_cuts() -> Result<Project> {
    let mut b = Builder::new();
    push_in(b.shot("The opening", WHOLE, 2.0, 0.0)?, 1.12);
    cut_with(b.shot("Getting there", WHOLE, 3.0, 0.0)?, TransitionKind::WhipLeft, 300_000);
    b.shot("The place", WHOLE, 4.0, 0.0)?;
    b.shot("A detail", WHOLE, 4.5, 0.0)?;
    b.shot("Another detail", WHOLE, 5.0, 0.0)?;
    b.shot("Hands or food", WHOLE, 5.5, 0.0)?;
    b.shot("A face", WHOLE, 6.0, 0.0)?;
    let best = b.shot("The best moment", WHOLE, 8.0, 0.0)?;
    cut_with(best, TransitionKind::CrossZoom, 400_000);
    push_in(best, 1.15);
    b.shot("People", WHOLE, 9.0, 0.0)?;
    push_in(b.shot("The end of the day", WHOLE, 12.0, 0.0)?, 1.1);
    let mut title = b.text("Big caps", 200.0, (0.0, 2.0), -0.06, "MY\nWEEKEND")?;
    title.anim_out = Some(Animation { kind: AnimationKind::Fade, duration_us: 150_000 });
    let mut end = b.text("Classic", 84.0, (9.5, 12.0), 0.1, "Where to next?")?;
    end.anim_in = Some(Animation { kind: AnimationKind::Rise, duration_us: 400_000 });
    b.track(TrackKind::Text, "Text", false, vec![title, end]);
    b.music("bouncing", 9.015, 0.8, 0.0)?;
    let whooshes = b.effect("whoosh", 0.5, &[1.7, 5.7])?;
    b.track(TrackKind::Audio, "Sounds", false, whooshes);
    b.done()
}

/// Two shots before, the change on the first beat of a bar, two after, and both side by side at the end.
fn before_and_after() -> Result<Project> {
    let mut b = Builder::new();
    b.shot("Before", WHOLE, 1.577, 0.0)?;
    b.shot("Before, close up", WHOLE, 3.2, 0.0)?;
    let after = b.shot("After", WHOLE, 6.399, 0.0)?;
    cut_with(after, TransitionKind::WipeRight, 400_000);
    push_in(after, 1.12);
    b.shot("After, close up", WHOLE, 8.004, 0.0)?;
    let below = b.shot("After, beside before", HALF, 11.2, 0.0)?;
    if let ClipContent::Media { transform, .. } = &mut below.content {
        transform.y = 0.25;
    }
    let mut above = b.empty("Before, beside after", HALF, 8.004, 11.2, 0.0)?;
    if let ClipContent::Media { transform, .. } = &mut above.content {
        transform.y = -0.25;
    }
    b.track(TrackKind::Video, "Overlay", false, vec![above]);
    let label = |b: &Builder, box_color: &str, color: &str, time, y, text| -> Result<Clip> {
        let mut clip = b.text("Title", 92.0, time, y, text)?;
        if let ClipContent::Text { style, .. } = &mut clip.content {
            (style.color, style.background) = (color.to_owned(), Some(box_color.to_owned()));
            style.font_family = Some("Montserrat".to_owned());
            style.font_weight = Some(800);
        }
        Ok(clip)
    };
    let (dark, light) = (("#111113", "#ffffff"), ("#ffd60a", "#111113"));
    let texts = vec![
        label(&b, dark.0, dark.1, (0.0, 3.2), -0.3, "BEFORE")?,
        label(&b, light.0, light.1, (3.2, 8.004), -0.3, "AFTER")?,
        label(&b, dark.0, dark.1, (8.004, 11.2), -0.06, "BEFORE")?,
    ];
    b.track(TrackKind::Text, "Text", false, texts);
    let last = label(&b, light.0, light.1, (8.004, 11.2), 0.06, "AFTER")?;
    b.track(TrackKind::Text, "Text", false, vec![last]);
    b.music("dangerous-voyage", 1.211, 0.8, 0.0)?;
    let mut sounds = b.effect("whoosh", 0.6, &[2.85])?;
    sounds.extend(b.effect("soft-hit", 0.7, &[8.004])?);
    b.track(TrackKind::Audio, "Sounds", false, sounds);
    b.done()
}

/// A talking video: what it is about, three tips with their own title and footage, and a goodbye, over quiet music
/// that goes down while someone speaks.
fn three_tips() -> Result<Project> {
    const BAR: f64 = 2.945;
    let mut b = Builder::new();
    b.shot("You: what it is about", WHOLE, BAR, 1.0)?;
    let mut over = Vec::new();
    let mut titles = vec![b.text("Big caps", 150.0, (0.0, BAR), -0.24, "3 THINGS\nI WISH I KNEW")?];
    let mut starts = Vec::new();
    for (n, tip) in ["1. Start small", "2. Do it every day", "3. Finish it"].into_iter().enumerate() {
        let from = BAR * (1.0 + 2.0 * n as f64);
        push_in(b.shot(&format!("You: tip {}", n + 1), WHOLE, from + 2.0 * BAR, 1.0)?, 1.08);
        over.push(b.empty(&format!("Shows tip {}", n + 1), WHOLE, from + BAR, from + 2.0 * BAR, 0.0)?);
        titles.push(b.text("Classic", 88.0, (from, from + BAR), -0.28, tip)?);
        starts.push(from);
    }
    b.shot("You: goodbye", WHOLE, BAR * 8.0, 1.0)?;
    titles.push(b.text("Classic", 80.0, (BAR * 7.0, BAR * 8.0), -0.28, "Follow for more")?);
    b.track(TrackKind::Video, "Overlay", false, over);
    b.track(TrackKind::Text, "Text", false, titles);
    b.music("walking-away", 0.021, 0.35, 10.0)?;
    let pops = b.effect("bubble-pop", 0.5, &starts)?;
    b.track(TrackKind::Audio, "Sounds", false, pops);
    let captions = caption_preset("Hormozi").context("no caption style Hormozi")?;
    b.project.caption_look = Some(CaptionLook {
        style: captions.style.clone(),
        anim_in: captions.anim_in,
        anim_out: captions.anim_out,
        transform: Transform { y: 0.15, ..Default::default() },
        max_words: None,
    });
    b.done()
}
