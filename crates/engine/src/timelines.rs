//! Several videos cut from the same footage in one project. The open timeline is the project's own `canvas`, `tracks`
//! and the other fields `TimelineContent` lists, so everything that reads or edits a project works on it, and a project
//! that never had a second timeline is what it always was. The other timelines wait in `Project::timelines`. The media,
//! the word corrections and the template belong to the project and serve them all.
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::ops::Deref;
use std::sync::Arc;

use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::edit::{CopiedClip, EditCmd, EditOutcome, new_id};
use crate::model::{
    Background, Canvas, CaptionLook, Chapter, Clip, ClipContent, Imported, Project, ReelCandidate, SpeechCut,
    Thumbnail, Track, duration_of,
};

/// The id and name of the only timeline of a project that keeps no list of them.
pub const FIRST_TIMELINE: &str = "timeline-1";
pub const FIRST_TIMELINE_NAME: &str = "Timeline 1";
pub const MAX_TIMELINES: usize = 50;
pub const MAX_TIMELINE_NAME_CHARS: usize = 100;

/// One of a project's timelines, in the order the user keeps them.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub id: String,
    pub name: String,
    /// What it holds while another timeline is open; the open one's is in the project's own fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Closed>,
}

/// The content of a timeline that is not open, shared by every copy of the project until it changes, so neither an
/// edit nor an undo step costs more for the timelines it leaves alone.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug)]
pub struct Closed(Arc<TimelineContent>);

impl Deref for Closed {
    type Target = TimelineContent;
    fn deref(&self) -> &TimelineContent {
        &self.0
    }
}

impl PartialEq for Closed {
    fn eq(&self, other: &Self) -> bool {
        self.is(other) || self.0 == other.0
    }
}

impl Closed {
    /// Whether both are the same copy, untouched since.
    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Serialize for Closed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Closed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        TimelineContent::deserialize(deserializer).map(|content| Self(Arc::new(content)))
    }
}

/// What a project keeps for each timeline, under the names of its own fields.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineContent {
    pub canvas: Canvas,
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thumbnails: Vec<Thumbnail>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reel_candidates: Vec<ReelCandidate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<Imported>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub script: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlinked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speech_cuts: Vec<SpeechCut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_look: Option<CaptionLook>,
}

impl TimelineContent {
    /// Nothing on it yet, on a canvas like `canvas`.
    fn empty(canvas: Canvas) -> Self {
        let mut project = Project::new("");
        project.canvas = canvas;
        project.take_content()
    }

    /// Every clip, also those its transcript cuts keep.
    pub(crate) fn clips(&self) -> impl Iterator<Item = &Clip> {
        every_clip(&self.tracks, &self.speech_cuts)
    }

    fn uses(&self, asset_id: &str) -> bool {
        let mut beside = self.speech_cuts.iter().flat_map(|cut| cut.before.iter().chain(&cut.after));
        media_on(&self.tracks, &self.speech_cuts, &self.thumbnails).contains(asset_id)
            || beside.any(|edge| edge.asset_id == asset_id)
    }
}

fn every_clip<'a>(tracks: &'a [Track], speech_cuts: &'a [SpeechCut]) -> impl Iterator<Item = &'a Clip> {
    let kept = speech_cuts.iter().flat_map(|c| &c.tracks).map(|t| &t.track);
    tracks.iter().chain(kept).flat_map(|t| &t.clips)
}

/// The media a timeline uses, by id: on its clips, in what its transcript cuts keep and on its covers.
fn media_on(tracks: &[Track], speech_cuts: &[SpeechCut], covers: &[Thumbnail]) -> BTreeSet<String> {
    let covers =
        covers.iter().flat_map(|t| t.image.iter().chain(t.overlays.iter().map(|overlay| &overlay.asset_id)).cloned());
    every_clip(tracks, speech_cuts).flat_map(media_of).chain(covers).collect()
}

/// The media a clip shows or plays, also as its background or in its graphic.
fn media_of(clip: &Clip) -> Vec<String> {
    match &clip.content {
        ClipContent::Media { asset_id, background: Background::Image { asset_id: behind }, .. } => {
            vec![asset_id.clone(), behind.clone()]
        }
        ClipContent::Media { asset_id, .. } => vec![asset_id.clone()],
        ClipContent::Graphic { scene, .. } => crate::graphics::scene::images(scene).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// A timeline as a list of them shows it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineInfo {
    pub id: String,
    pub name: String,
    /// The one the project's own tracks are, which edits change.
    pub open: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_us: i64,
    /// The clips on its tracks.
    pub clips: usize,
    /// The media it uses, by id.
    pub asset_ids: Vec<String>,
    /// Whether it has captions, and chapters, to save beside its export.
    pub captions: bool,
    pub chapters: bool,
}

/// What an undo, a redo or a restored version did to the timelines.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// The timeline it opened, since what it changed is there and not where the user was.
    pub opened: Option<String>,
    /// The timelines it changed that stay closed.
    pub also: Vec<String>,
    /// The timelines it took away, other than the one the user was on.
    pub gone: Vec<String>,
}

impl Project {
    fn take_content(&mut self) -> TimelineContent {
        TimelineContent {
            canvas: self.canvas.clone(),
            tracks: std::mem::take(&mut self.tracks),
            thumbnails: std::mem::take(&mut self.thumbnails),
            reel_candidates: std::mem::take(&mut self.reel_candidates),
            chapters: std::mem::take(&mut self.chapters),
            imported: self.imported.take(),
            script: std::mem::take(&mut self.script),
            unlinked: std::mem::take(&mut self.unlinked),
            speech_cuts: std::mem::take(&mut self.speech_cuts),
            caption_look: self.caption_look.take(),
        }
    }

    fn put_content(&mut self, content: TimelineContent) {
        let TimelineContent {
            canvas,
            tracks,
            thumbnails,
            reel_candidates,
            chapters,
            imported,
            script,
            unlinked,
            speech_cuts,
            caption_look,
        } = content;
        self.canvas = canvas;
        self.tracks = tracks;
        self.thumbnails = thumbnails;
        self.reel_candidates = reel_candidates;
        self.chapters = chapters;
        self.imported = imported;
        self.script = script;
        self.unlinked = unlinked;
        self.speech_cuts = speech_cuts;
        self.caption_look = caption_look;
    }

    /// The id and name of the open timeline.
    pub fn open_timeline(&self) -> (&str, &str) {
        self.timelines
            .iter()
            .find(|t| t.content.is_none())
            .map_or((FIRST_TIMELINE, FIRST_TIMELINE_NAME), |t| (&t.id, &t.name))
    }

    /// Whether there is more than one timeline, so which one is meant has to be said.
    pub fn has_timelines(&self) -> bool {
        self.timelines.len() > 1
    }

    /// The timelines that are not open.
    pub fn closed(&self) -> impl Iterator<Item = (&Timeline, &Closed)> {
        self.timelines.iter().filter_map(|t| Some((t, t.content.as_ref()?)))
    }

    /// The tracks of every timeline, the open one's first.
    pub fn all_tracks(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().chain(self.closed().flat_map(|(_, content)| &content.tracks))
    }

    /// The tracks of the open timeline and of the closed ones that `other` does not have just so: all that can differ
    /// between the two, however many timelines stayed as they were.
    pub fn tracks_beside(&self, other: &Project) -> impl Iterator<Item = &Track> {
        let left_alone: Vec<&Closed> =
            self.closed().map(|(_, c)| c).filter(|c| other.closed().any(|(_, theirs)| theirs.is(c))).collect();
        let touched = self.closed().map(|(_, c)| c).filter(move |c| !left_alone.iter().any(|same| same.is(c)));
        self.tracks.iter().chain(touched.flat_map(|content| &content.tracks))
    }

    /// Every timeline, the only one of a project that has one included.
    pub fn list_timelines(&self) -> Vec<TimelineInfo> {
        let info = |id: &str, name: &str, content: Option<&Closed>| {
            let (canvas, tracks, media, chapters) = match content {
                None => (
                    &self.canvas,
                    &self.tracks,
                    media_on(&self.tracks, &self.speech_cuts, &self.thumbnails),
                    &self.chapters,
                ),
                Some(c) => (&c.canvas, &c.tracks, media_on(&c.tracks, &c.speech_cuts, &c.thumbnails), &c.chapters),
            };
            TimelineInfo {
                id: id.to_owned(),
                name: name.to_owned(),
                open: content.is_none(),
                width: canvas.width,
                height: canvas.height,
                fps: canvas.fps,
                duration_us: duration_of(tracks),
                clips: tracks.iter().map(|t| t.clips.len()).sum(),
                asset_ids: media.into_iter().collect(),
                captions: tracks.iter().any(|t| t.is_captions() && !t.clips.is_empty()),
                chapters: !chapters.is_empty(),
            }
        };
        if self.timelines.is_empty() {
            return vec![info(FIRST_TIMELINE, FIRST_TIMELINE_NAME, None)];
        }
        self.timelines.iter().map(|t| info(&t.id, &t.name, t.content.as_ref())).collect()
    }

    /// The timeline a person or an agent names, by its id or else by its name.
    pub fn find_timeline(&self, named: &str) -> Result<String> {
        let known: Vec<(&str, &str)> = match self.timelines.is_empty() {
            true => vec![(FIRST_TIMELINE, FIRST_TIMELINE_NAME)],
            false => self.timelines.iter().map(|t| (t.id.as_str(), t.name.as_str())).collect(),
        };
        if let Some((id, _)) = known.iter().find(|(id, _)| *id == named) {
            return Ok((*id).to_owned());
        }
        let wanted = named.trim().to_lowercase();
        let mut same = known.iter().filter(|(_, name)| name.to_lowercase() == wanted);
        let first = same.next().ok_or_else(|| {
            let list: Vec<String> = known.iter().map(|(id, name)| format!("“{name}” ({id})")).collect();
            anyhow!("UNKNOWN_TIMELINE: the project has no timeline “{named}”, only {}", list.join(", "))
        })?;
        ensure!(same.next().is_none(), "UNKNOWN_TIMELINE: several timelines are called “{named}”; give the id instead");
        Ok(first.0.to_owned())
    }

    /// Opens the timeline `id`. Its content and that of the one open until now change places and nothing else changes.
    pub fn open(&mut self, id: &str) -> Result<()> {
        if self.open_timeline().0 == id {
            return Ok(());
        }
        let to = self
            .timelines
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| anyhow!("UNKNOWN_TIMELINE: the project has no timeline {id}"))?;
        let content = self.take_content();
        if let Some(from) = self.timelines.iter_mut().find(|t| t.content.is_none()) {
            from.content = Some(Closed(Arc::new(content)));
        }
        if let Some(Closed(content)) = self.timelines[to].content.take() {
            self.put_content(Arc::unwrap_or_clone(content));
        }
        Ok(())
    }

    /// The project with the timeline `id` open.
    pub fn viewing(&self, id: &str) -> Result<Project> {
        let mut project = self.clone();
        project.open(id)?;
        Ok(project)
    }

    /// The timeline `id` as a project of its own, without the others.
    pub fn only(&self, id: &str) -> Result<Project> {
        let mut project = self.viewing(id)?;
        project.timelines.clear();
        project.version = project.format();
        Ok(project)
    }

    /// This project with `made`, a copy of its open timeline worked on apart (`only`), in place of that timeline. Media
    /// `made` lost stays while another timeline uses it.
    pub fn with_open(&self, made: Project) -> Project {
        let mut project = Project { timelines: self.timelines.clone(), ..made };
        for asset in &self.assets {
            if project.asset(&asset.id).is_none() && self.used_on_closed(&asset.id) {
                project.assets.push(asset.clone());
            }
        }
        project.version = project.format();
        project
    }

    /// This project with its timeline `id` as `made` has it, open, and the media `made` brings. The other timelines and
    /// everything the timelines share stay as they are here.
    pub fn with_timeline(&self, id: &str, made: &Project) -> Result<Project> {
        let mut project = self.viewing(id)?;
        project.put_content(made.viewing(id)?.take_content());
        for asset in &made.assets {
            if project.asset(&asset.id).is_none() {
                project.assets.push(asset.clone());
            }
        }
        project.version = project.format();
        Ok(project)
    }

    /// The project as it is kept to compare: with its first timeline open, whichever the user has open.
    pub fn settled(&self) -> Cow<'_, Project> {
        match self.timelines.first() {
            Some(first) if first.content.is_some() => {
                Cow::Owned(self.viewing(&first.id).expect("the first timeline is in the list"))
            }
            _ => Cow::Borrowed(self),
        }
    }

    /// Whether the two hold the same, whichever of their timelines is open.
    pub fn same_as(&self, other: &Project) -> bool {
        if self.open_timeline().0 == other.open_timeline().0 {
            return self == other;
        }
        *self.settled() == *other.settled()
    }

    /// Opens the timeline to show after this project took the place of `from`: where the user was, unless something
    /// changed and all of it on others. A project with one timeline has nothing to choose.
    pub fn show_change(&mut self, from: &Project) -> Shown {
        if !self.has_timelines() && !from.has_timelines() {
            return Shown::default();
        }
        let was_open = from.open_timeline().0.to_owned();
        let named = |project: &Project| -> Vec<(String, String)> {
            match project.timelines.is_empty() {
                true => vec![(FIRST_TIMELINE.into(), FIRST_TIMELINE_NAME.into())],
                false => project.timelines.iter().map(|t| (t.id.clone(), t.name.clone())).collect(),
            }
        };
        let (now, before) = (named(self), named(from));
        let changed: Vec<(String, String)> = now
            .iter()
            .filter(|(id, _)| before.iter().any(|(old, _)| old == id) && !self.same_timeline(from, id))
            .chain(now.iter().filter(|(id, _)| before.iter().all(|(old, _)| old != id)))
            .cloned()
            .collect();
        let here = now.iter().any(|(id, _)| *id == was_open);
        let to = match changed.first() {
            _ if here && (changed.is_empty() || changed.iter().any(|(id, _)| *id == was_open)) => was_open.clone(),
            Some((id, _)) => id.clone(),
            None => self.open_timeline().0.to_owned(),
        };
        let gone = before.iter().filter(|(id, _)| *id != was_open && now.iter().all(|(new, _)| new != id));
        let gone = gone.map(|(_, name)| name.clone()).collect();
        if self.open(&to).is_err() {
            return Shown::default();
        }
        let name = |id: &str| now.iter().find(|(i, _)| i == id).map(|(_, name)| name.clone());
        Shown {
            opened: (to != was_open).then(|| name(&to)).flatten(),
            also: changed.into_iter().filter(|(id, _)| *id != to).map(|(_, name)| name).collect(),
            gone,
        }
    }

    /// Whether the timeline `id`, which both have, holds the same in both.
    pub fn same_timeline(&self, other: &Project, id: &str) -> bool {
        let closed = |p: &Project| p.closed().find(|(t, _)| t.id == id).map(|(_, content)| content.clone());
        let content = |p: &Project| closed(p).unwrap_or_else(|| Closed(Arc::new(p.clone().take_content())));
        content(self) == content(other)
    }

    /// Runs `edit` with each closed timeline that `needs` it open in turn, and leaves the one that was open open.
    pub(crate) fn on_closed(
        &mut self,
        needs: impl Fn(&TimelineContent) -> bool,
        mut edit: impl FnMut(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let open = self.open_timeline().0.to_owned();
        let ids: Vec<String> = self.closed().filter(|(_, c)| needs(c)).map(|(t, _)| t.id.clone()).collect();
        for id in &ids {
            self.open(id)?;
            edit(self)?;
        }
        self.open(&open)
    }

    pub(crate) fn used_on_closed(&self, asset_id: &str) -> bool {
        self.closed().any(|(_, content)| content.uses(asset_id))
    }

    pub(crate) fn remove_from_closed(&mut self, asset_id: &str) -> Result<()> {
        self.on_closed(|content| content.uses(asset_id), |project| project.remove_media(asset_id))
    }

    /// The list of timelines a project with one keeps only once it needs it.
    fn keep_list(&mut self) {
        if self.timelines.is_empty() {
            self.timelines.push(Timeline {
                id: FIRST_TIMELINE.into(),
                name: FIRST_TIMELINE_NAME.into(),
                content: None,
            });
        }
    }

    /// A project left with one timeline under the name it had at first is as it was before the second.
    fn drop_list(&mut self) {
        if let [only] = &self.timelines[..]
            && only.id == FIRST_TIMELINE
            && only.name == FIRST_TIMELINE_NAME
        {
            self.timelines.clear();
        }
    }

    fn timeline_at(&self, id: &str) -> Result<usize> {
        let known = |t: &Timeline| t.id == id;
        self.timelines
            .iter()
            .position(known)
            .ok_or_else(|| anyhow!("UNKNOWN_TIMELINE: the project has no timeline {id}"))
    }

    fn free_name(&self) -> String {
        let taken = |name: &str| self.timelines.iter().any(|t| t.name == name);
        (self.timelines.len() + 1..)
            .map(|n| format!("Timeline {n}"))
            .find(|name| !taken(name))
            .expect("some number is free")
    }

    fn copy_name(&self, name: &str) -> String {
        let taken = |name: &str| self.timelines.iter().any(|t| t.name == name);
        let short: String = name.chars().take(MAX_TIMELINE_NAME_CHARS - 10).collect();
        std::iter::once(format!("{short} copy"))
            .chain((2..).map(|n| format!("{short} copy {n}")))
            .find(|name| !taken(name))
            .expect("some number is free")
    }

    fn insert_timeline(&mut self, at: usize, name: String, content: TimelineContent) -> Result<()> {
        ensure!(self.timelines.len() < MAX_TIMELINES, "A project holds at most {MAX_TIMELINES} timelines");
        let id = new_id();
        self.timelines.insert(at, Timeline { id: id.clone(), name, content: Some(Closed(Arc::new(content))) });
        self.open(&id)
    }

    /// Gives the clips of the open timeline ids of their own when a closed one has any of them, as two timelines made
    /// from one template would.
    pub(crate) fn tell_clips_apart(&mut self) {
        let taken = self.closed().flat_map(|(_, content)| content.clips()).any(|c| self.find_clip(&c.id).is_some());
        if taken {
            let mut content = self.take_content();
            renew_clip_ids(&mut content);
            self.put_content(content);
        }
    }

    pub(crate) fn add_timeline(&mut self, name: Option<String>, size: Option<(u32, u32)>) -> Result<()> {
        self.keep_list();
        let name = name.map(|n| timeline_name(&n)).transpose()?.unwrap_or_else(|| self.free_name());
        let mut content = TimelineContent::empty(self.canvas.clone());
        content.caption_look = self.caption_look.clone();
        let own = self.canvas.clone();
        self.insert_timeline(self.timelines.len(), name, content)?;
        match size {
            Some((width, height)) => self.resize(width, height, &own),
            None => Ok(()),
        }
    }

    pub(crate) fn duplicate_timeline(
        &mut self,
        id: &str,
        name: Option<String>,
        size: Option<(u32, u32)>,
    ) -> Result<()> {
        self.keep_list();
        let at = self.timeline_at(id)?;
        let name = match name {
            Some(name) => timeline_name(&name)?,
            None => self.copy_name(&self.timelines[at].name),
        };
        let mut content = self.viewing(id)?.take_content();
        renew_clip_ids(&mut content);
        let own = content.canvas.clone();
        self.insert_timeline(at + 1, name, content)?;
        match size {
            Some((width, height)) => self.resize(width, height, &own),
            None => Ok(()),
        }
    }

    fn resize(&mut self, width: u32, height: u32, from: &Canvas) -> Result<()> {
        self.apply(EditCmd::SetCanvas {
            width,
            height,
            background: Some(from.background.clone()),
            background_blur: None,
            fps: None,
        })
        .map(|_| ())
    }

    pub(crate) fn rename_timeline(&mut self, id: &str, name: &str) -> Result<()> {
        self.keep_list();
        let at = self.timeline_at(id)?;
        self.timelines[at].name = timeline_name(name)?;
        self.drop_list();
        Ok(())
    }

    pub(crate) fn move_timeline(&mut self, id: &str, to: usize) -> Result<()> {
        self.keep_list();
        let at = self.timeline_at(id)?;
        let timeline = self.timelines.remove(at);
        self.timelines.insert(to.min(self.timelines.len()), timeline);
        self.drop_list();
        Ok(())
    }

    /// Deletes a timeline. When it is the open one, the one after it opens, or the one before the last.
    pub(crate) fn delete_timeline(&mut self, id: &str) -> Result<()> {
        ensure!(self.has_timelines(), "The only timeline of a project cannot be deleted");
        let at = self.timeline_at(id)?;
        if self.timelines[at].content.is_none() {
            let next = self.timelines.get(at + 1).unwrap_or_else(|| &self.timelines[at - 1]);
            self.open(&next.id.clone())?;
        }
        self.timelines.remove(at);
        self.drop_list();
        Ok(())
    }

    /// Copies clips of the open timeline to another one, at `at_us` or after everything on it, and leaves the open one
    /// open.
    pub(crate) fn copy_clips_to(
        &mut self,
        clip_ids: &[String],
        timeline_id: &str,
        at_us: Option<i64>,
        out: &mut EditOutcome,
    ) -> Result<()> {
        let from = self.open_timeline().0.to_owned();
        ensure!(from != timeline_id, "The clips are on this timeline; paste or duplicate them instead");
        let mut clips = Vec::new();
        for id in clip_ids {
            let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
            let track = &self.tracks[ti];
            clips.push(CopiedClip {
                clip: track.clips[ci].clone(),
                track_id: track.id.clone(),
                track_kind: track.kind,
                keep_in_place: track.keep_in_place,
            });
        }
        let unit = self.canvas.unit();
        self.open(timeline_id)?;
        let end = self.tracks.iter().flat_map(|t| &t.clips).map(Clip::end_us).max().unwrap_or(0);
        self.apply(EditCmd::PasteClips { clips, at_us: at_us.unwrap_or(end), unit: Some(unit) })?;
        out.skipped.clear();
        self.open(&from)
    }
}

fn timeline_name(name: &str) -> Result<String> {
    let name = name.trim();
    ensure!(!name.is_empty(), "A timeline needs a name");
    ensure!(
        name.chars().count() <= MAX_TIMELINE_NAME_CHARS,
        "The name of a timeline has at most {MAX_TIMELINE_NAME_CHARS} characters"
    );
    Ok(name.to_owned())
}

/// Gives every clip an id of its own, so an edit meant for the timeline it was copied from never lands on this one.
fn renew_clip_ids(content: &mut TimelineContent) {
    let ids: HashMap<String, String> = content.clips().map(|c| (c.id.clone(), new_id())).collect();
    let renew = |id: &mut String| {
        if let Some(new) = ids.get(id) {
            *id = new.clone();
        }
    };
    for cut in &mut content.speech_cuts {
        for edge in cut.before.iter_mut().chain(&mut cut.after) {
            edge.clip_id.iter_mut().for_each(renew);
        }
        for join in cut.tracks.iter_mut().flat_map(|t| &mut t.joins) {
            join.iter_mut().for_each(renew);
        }
        cut.tracks.iter_mut().flat_map(|t| &mut t.track.clips).for_each(|c| renew(&mut c.id));
    }
    content.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| renew(&mut c.id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Editor;

    /// A landscape video of two takes with a title, and the media of a song nobody uses.
    fn talk() -> Editor {
        let asset = |id: &str, kind: &str| {
            serde_json::from_value(serde_json::json!({"id": id, "name": id, "path": format!("/tmp/{id}"), "kind": kind,
                "durationUs": 10_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": true}))
            .unwrap()
        };
        let mut editor = Editor::new(Project::new("Talk"));
        let assets = vec![asset("a", "video"), asset("b", "video"), asset("song", "audio")];
        let clip = |id: &str| EditCmd::AddClip { asset_id: id.into(), start_us: None, track_id: None };
        let canvas = serde_json::json!({"type": "setCanvas", "width": 1920, "height": 1080});
        let text = serde_json::json!({"type": "addText", "startUs": 0, "text": "Hi",
            "style": {"fontSize": 60.0, "color": "#ffffff"}});
        let more = [canvas, text].map(|cmd| serde_json::from_value(cmd).unwrap());
        let cmds = [EditCmd::AddAssets { assets }, clip("a"), clip("b")].into_iter().chain(more).collect();
        editor.apply_batch(cmds, None).unwrap();
        editor
    }

    fn clips(project: &Project) -> usize {
        project.tracks.iter().map(|t| t.clips.len()).sum()
    }

    fn vertical(id: &str) -> EditCmd {
        EditCmd::DuplicateTimeline {
            timeline_id: id.into(),
            name: Some("Short".into()),
            width: Some(1080),
            height: Some(1920),
        }
    }

    #[test]
    fn an_edit_stays_on_its_timeline_and_undo_goes_to_where_it_was_made() {
        let mut editor = talk();
        let long = editor.project.clone();
        editor.apply(vertical(FIRST_TIMELINE), None).unwrap();
        let short = editor.project.open_timeline().0.to_owned();
        assert_eq!((editor.project.canvas.width, editor.project.duration_us()), (1080, 20_000_000));
        let ids = |p: &Project| -> Vec<String> { p.tracks[0].clips.iter().map(|c| c.id.clone()).collect() };
        assert!(ids(&editor.project).iter().all(|id| !ids(&long).contains(id)), "a copy's clips are its own");

        let first = ids(&editor.project)[0].clone();
        editor.apply(EditCmd::DeleteClips { clip_ids: vec![first] }, None).unwrap();
        assert!(editor.open(FIRST_TIMELINE).unwrap());
        assert_eq!((&editor.project.tracks, &editor.project.canvas), (&long.tracks, &long.canvas));

        // The user looks at the long video, so undoing the cut in the short one goes there and says so.
        let shown = editor.undo().unwrap();
        assert_eq!((shown.opened.as_deref(), editor.project.open_timeline().0), (Some("Short"), short.as_str()));
        assert_eq!(editor.project.tracks[0].clips.len(), 2);
        editor.open(FIRST_TIMELINE).unwrap();
        assert!(editor.can_redo(), "looking at another timeline keeps what redo offers");
        assert_eq!(editor.redo().unwrap().opened.as_deref(), Some("Short"));
        assert_eq!(editor.project.tracks[0].clips.len(), 1);
        // A step made here stays here.
        assert_eq!(editor.undo().unwrap(), Shown::default());

        // Back to one timeline, the project is the one it was, for older Nuzky too.
        let shown = editor.undo().unwrap();
        assert_eq!(shown.opened.as_deref(), Some(FIRST_TIMELINE_NAME));
        assert_eq!(editor.project, long);
        editor.redo().unwrap();
        editor.apply(EditCmd::DeleteTimeline { timeline_id: short }, None).unwrap();
        assert_eq!((editor.project.version, &editor.project), (long.version, &long));
        assert!(editor.apply(EditCmd::DeleteTimeline { timeline_id: FIRST_TIMELINE.into() }, None).is_err());
    }

    #[test]
    fn media_belongs_to_every_timeline() {
        let mut editor = talk();
        editor.apply(vertical(FIRST_TIMELINE), None).unwrap();
        let before = editor.project.clone();
        editor.apply(EditCmd::RemoveAsset { asset_id: "a".into() }, None).unwrap();
        for info in editor.project.list_timelines() {
            assert_eq!((info.asset_ids, info.duration_us), (vec!["b".to_owned()], 10_000_000), "{}", info.name);
        }
        let shown = editor.undo().unwrap();
        assert_eq!((shown.opened, shown.also), (None, vec![FIRST_TIMELINE_NAME.to_owned()]));
        assert_eq!(editor.project, before);

        // A shorter file must fit the clips of the timelines nobody looks at too.
        editor.apply(EditCmd::AddTimeline { name: None, width: None, height: None }, None).unwrap();
        let short = crate::model::Asset { duration_us: 5_000_000, ..before.asset("a").unwrap().clone() };
        assert!(editor.apply(EditCmd::RelinkAssets { assets: vec![short] }, None).is_err());
    }

    #[test]
    fn clips_copied_to_another_timeline_land_after_its_end_at_the_same_size() {
        let mut editor = talk();
        let title = editor.project.tracks[1].clips[0].clone();
        let copied = vec![editor.project.tracks[0].clips[1].id.clone(), title.id.clone()];
        editor.apply(EditCmd::AddTimeline { name: None, width: Some(2160), height: Some(3840) }, None).unwrap();
        let other = editor.project.open_timeline().0.to_owned();
        assert_eq!((editor.project.open_timeline().1, clips(&editor.project)), ("Timeline 2", 0));
        editor.apply(EditCmd::OpenTimeline { timeline_id: FIRST_TIMELINE.into() }, None).unwrap();
        let here = editor.project.clone();
        let copy =
            |ids: Vec<String>| EditCmd::CopyClipsToTimeline { clip_ids: ids, timeline_id: other.clone(), at_us: None };
        editor.apply(copy(copied.clone()), None).unwrap();
        editor.apply(copy(copied), None).unwrap();
        assert_eq!((&editor.project.tracks, editor.project.open_timeline()), (&here.tracks, here.open_timeline()));
        let there = editor.project.viewing(&other).unwrap();
        assert_eq!((clips(&there), there.duration_us()), (4, 20_000_000));
        let size = |clip: &Clip| match &clip.content {
            ClipContent::Text { style, .. } => style.font_size,
            _ => 0.0,
        };
        assert_eq!(size(&there.tracks[1].clips[0]), 2.0 * size(&title));
    }

    #[test]
    fn a_project_with_timelines_says_format_16_and_reads_back_whole() {
        let mut editor = talk();
        assert!(!serde_json::to_string(&editor.project).unwrap().contains("timelines"));
        editor.apply(vertical(FIRST_TIMELINE), None).unwrap();
        let saved = serde_json::to_vec(&crate::format::Saved::new(&editor.project)).unwrap();
        let opened = crate::format::read(&saved).unwrap();
        assert_eq!((opened.version, opened.unknown.len()), (16, 0));
        assert_eq!(opened.project, editor.project);
        // Something only a newer Nuzky knows is found on the timelines that are not open too.
        let mut newer: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        newer["timelines"][0]["content"]["tracks"][0]["glow"] = 1.into();
        let opened = crate::format::read(&serde_json::to_vec(&newer).unwrap()).unwrap();
        assert_eq!(opened.unknown, ["timelines[0].content.tracks[0].glow"]);
    }
}
