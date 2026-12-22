//! The creator's style on this computer. EDIT.md is the style agents follow; beside it, `style/`
//! holds what Nuzky learned from each video (`evidence/`) and every version of the style
//! (`versions.jsonl`, whose last line is the style as it is now). Learning only adds evidence. The
//! style changes when the creator accepts, rejects, removes, reverts, edits or restores, and every
//! change is a version. Writers hold `style/lock`; the MCP server only reads EDIT.md, which is
//! always replaced whole.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::Word;
use nuzky_analysis::style::doc::{self, Doc, OVERVIEW, RARE};
use nuzky_analysis::style::{
    self as learning, Alignment, Caption, CaptionLook, Choice, Correction, Framing, Learned, Picture, Piece, Place,
    Rule, Source, Template, ZoomChange,
};
use nuzky_engine::effects::transform_at;
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project, TextStyle, unit_of};
use nuzky_engine::speech::is_heard;
use nuzky_session::ProjectSession;
use nuzky_session::transcripts::{Record, TranscriptStore};
use serde::{Deserialize, Serialize};

use crate::transcript::{Stage, Timing, best_model, models, recognise};

/// Versions kept.
const MAX_VERSIONS: usize = 100;
/// Videos learned from; older ones are forgotten as new ones come.
const MAX_EVIDENCE: usize = 12;
/// A longer versions file is not ours to read.
const READ_LIMIT: u64 = 64 << 20;
/// Less of the cut's speech found in the recording means the cut was not made from it.
const MIN_MATCH: f32 = 0.6;
const MAX_OWN_RULE: usize = 500;

/// Why learning leaves a rule alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleFrozen"))]
#[serde(rename_all = "lowercase")]
pub enum Frozen {
    Rejected,
    Removed,
    Reverted,
    /// The creator changed it by hand.
    Edited,
}

/// A learned rule in the style: what it said when the creator accepted it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Accepted {
    summary: String,
    #[serde(deserialize_with = "choices")]
    choices: Vec<Choice>,
    /// The finished video it was measured from, for a rule taken from a template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<String>,
}

/// Spelling once held every word in one "Corrections" choice; read as a choice per word, a
/// Spelling accepted then still matches what learning finds now.
fn choices<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Choice>, D::Error> {
    let mut choices = Vec::<Choice>::deserialize(d)?;
    if let [one] = choices.as_slice()
        && one.name == "Corrections"
        && let Some(pairs) = one.value.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
    {
        choices = pairs
            .split("\", \"")
            .filter_map(|pair| pair.split_once("\" as \""))
            .map(|(heard, text)| Choice { name: format!("\"{heard}\""), value: format!("\"{text}\""), number: None })
            .collect();
        choices.sort_by(|a, b| a.name.cmp(&b.name).then(a.value.cmp(&b.value)));
    }
    Ok(choices)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Version {
    index: u64,
    at_ms: u64,
    label: String,
    /// EDIT.md; none is the default style, without the file.
    text: Option<String>,
    #[serde(default)]
    accepted: BTreeMap<String, Accepted>,
    /// By rule title, or "header", "overview" and "rare" for the text around the rules.
    #[serde(default)]
    frozen: BTreeMap<String, Frozen>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleSourceKind"))]
#[serde(rename_all = "lowercase")]
pub enum EvidenceKind {
    /// A recording and the finished video the creator cut from it.
    Pair,
    /// A project the creator exported or cut after the AI.
    Project,
    /// A recording in a timeline the creator cut in another editor.
    Timeline,
}

/// Everything learning needs from one video, so the style can be learned again at any time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Evidence {
    #[serde(default)]
    pub seq: u64,
    /// Learning the same video again replaces its evidence: the pair's files, or the project.
    pub key: String,
    pub kind: EvidenceKind,
    /// What the creator calls it.
    pub title: String,
    pub at_ms: u64,
    /// The share of the cut's speech found in the recording, for pairs.
    pub matched: Option<f32>,
    pub recording: String,
    pub cut: String,
    pub language: String,
    pub recording_us: i64,
    pub words: Vec<Word>,
    pub cut_words: Vec<Word>,
    pub alignment: Alignment,
    pub picture: Picture,
    /// Where each recording word plays in a project's timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Vec<Place>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corrections: Vec<Correction>,
}

impl Evidence {
    pub fn source(&self) -> Source<'_> {
        Source {
            recording: self.recording.clone(),
            cut: self.cut.clone(),
            language: self.language.clone(),
            recording_us: self.recording_us,
            words: &self.words,
            cut_words: &self.cut_words,
            alignment: &self.alignment,
            picture: &self.picture,
            places: self.places.as_deref(),
            corrections: &self.corrections,
        }
    }

    /// The same lesson as `other`: it would teach the same, whatever its name and time.
    fn same_lesson(&self, other: &Evidence) -> bool {
        let lesson = |e: &Evidence| {
            serde_json::to_string(&(&e.words, &e.cut_words, &e.alignment, &e.picture, &e.places, &e.corrections))
                .unwrap_or_default()
        };
        lesson(self) == lesson(other)
    }
}

/// The style as the app shows it.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StyleView {
    /// The version shown; saving the text checks it is still the newest.
    pub version: u64,
    /// EDIT.md, none without a style.
    pub text: Option<String>,
    /// The creator's own rules.
    pub own: Vec<String>,
    /// Learned rules in the style, in file order.
    pub rules: Vec<ActiveRule>,
    pub suggestions: Vec<Suggestion>,
    pub not_learned: Vec<NotLearned>,
    /// Newest first.
    pub sources: Vec<LearnedFrom>,
    /// Newest first.
    pub versions: Vec<StyleVersion>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleRule"))]
#[serde(rename_all = "camelCase")]
pub struct ActiveRule {
    pub title: String,
    pub summary: String,
    /// The creator changed it by hand, so learning leaves it alone.
    pub by_you: bool,
    /// How well the videos learned from now back it; none when they no longer make its choices.
    pub confidence: Option<Confidence>,
    pub state: RuleState,
    /// The finished video it was taken from, for a rule added from a template.
    pub template: Option<String>,
}

/// What learning finds now for a rule of the style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleRuleState"))]
#[serde(rename_all = "camelCase")]
pub enum RuleState {
    /// The same choices, as sure as the confidence says.
    Backed,
    /// Other choices, which a suggestion would change the rule to.
    ChangeSuggested,
    /// Other choices, but the creator kept the rule: they rejected the change, reverted the rule
    /// or changed it by hand.
    Kept,
    /// Nothing of it.
    NotSeen,
    /// Taken from a template, which the creator's own videos have not shown yet.
    FromTemplate,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub title: String,
    pub summary: String,
    /// The style already has this rule and learning would change it.
    pub update: bool,
    pub changes: Vec<Change>,
    pub confidence: Confidence,
    pub moments: Vec<StyleMoment>,
    /// The rule as EDIT.md would hold it.
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleChange"))]
pub struct Change {
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleConfidence"))]
#[serde(rename_all = "camelCase")]
pub struct Confidence {
    /// High in 3 or more videos or at 10 or more moments, medium in 2 videos or at 3 or more
    /// moments, low otherwise.
    pub level: Level,
    pub videos: usize,
    /// Videos learned from in all.
    pub of: usize,
    pub moments: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleLevel"))]
#[serde(rename_all = "lowercase")]
pub enum Level {
    High,
    Medium,
    Low,
}

impl Level {
    /// Learning from one project makes one video however long the creator works in it, so the
    /// moments count too.
    fn of(videos: usize, moments: usize) -> Level {
        match (videos, moments) {
            (3.., _) | (_, 10..) => Level::High,
            (2, _) | (_, 3..) => Level::Medium,
            _ => Level::Low,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StyleMoment {
    pub video: String,
    /// In the recording, or in the finished cut where the rule says so.
    pub time_us: i64,
    pub line: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleNotLearned"))]
pub struct NotLearned {
    pub title: String,
    pub reason: Frozen,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "StyleSource"))]
#[serde(rename_all = "camelCase")]
pub struct LearnedFrom {
    pub title: String,
    pub kind: EvidenceKind,
    pub at_ms: u64,
    pub matched: Option<f32>,
}

/// What adding a template would make the style.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TemplatePreview {
    /// EDIT.md as it would be.
    pub text: String,
    /// The version it would go over; adding checks it is still the newest.
    pub version: u64,
    /// The template's rules that replace one the style has, by title.
    pub replaces: Vec<String>,
}

/// A template as the app shows it: what it teaches, each in a line, and what it could not measure.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TemplateView {
    pub name: String,
    pub duration_us: i64,
    pub measured_us: i64,
    pub width: u32,
    pub height: u32,
    pub rules: Vec<TemplateLesson>,
    pub unmeasured: Vec<TemplateGap>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TemplateLesson {
    pub title: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TemplateGap {
    pub title: String,
    pub why: String,
}

impl TemplateView {
    pub fn of(template: &Template) -> Self {
        Self {
            name: template.name.clone(),
            duration_us: template.duration_us,
            measured_us: template.measured_us,
            width: template.width,
            height: template.height,
            rules: template
                .rules
                .iter()
                .map(|r| TemplateLesson { title: r.title.clone(), summary: r.summary.clone() })
                .collect(),
            unmeasured: template
                .unmeasured
                .iter()
                .map(|u| TemplateGap { title: u.title.clone(), why: u.why.clone() })
                .collect(),
        }
    }
}

/// The template's kept rules as a project keeps them.
pub fn project_template(template: &Template, leave_out: &[String]) -> Result<nuzky_engine::model::ProjectTemplate> {
    let summaries: Vec<String> = template.kept(leave_out).map(|r| r.summary.clone()).collect();
    ensure!(!summaries.is_empty(), "NOTHING_KEPT: keep at least one thing the template teaches");
    Ok(nuzky_engine::model::ProjectTemplate {
        name: template.name.clone(),
        summaries,
        text: template.project_text(leave_out),
    })
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StyleVersion {
    pub index: u64,
    pub label: String,
    pub at_ms: u64,
}

/// What the creator, or an agent they agreed with, does to the style.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum StyleAction {
    /// Puts suggested rules into the style. `seen` is each one's text as the caller showed it, in
    /// the same order, so a suggestion learned anew meanwhile is not accepted unseen.
    Accept {
        titles: Vec<String>,
        #[serde(default)]
        seen: Vec<String>,
    },
    /// Keeps a suggestion out of the style until the creator asks to learn it again.
    Reject {
        title: String,
    },
    Remove {
        title: String,
    },
    /// Puts back how the style had the rule before its last change.
    Revert {
        title: String,
    },
    LearnAgain {
        title: String,
    },
    /// Adds the creator's own rule, or with `index` changes it; empty text removes it. `was` is
    /// the rule at `index` as the caller saw it, so a rule moved meanwhile is never changed instead.
    #[serde(rename_all = "camelCase")]
    SetOwn {
        index: Option<usize>,
        text: String,
        #[serde(default)]
        was: Option<String>,
    },
    /// The whole EDIT.md as the creator wrote it, over the version they started from.
    #[serde(rename_all = "camelCase")]
    SetText {
        text: String,
        base_version: u64,
    },
    Restore {
        index: u64,
    },
    /// No style: the guide's defaults, and everything learned is forgotten.
    Reset,
}

/// The style as the user's other computers get it through their Nuzky account: EDIT.md and what
/// learning needs to know of its rules, without what this computer learned from its own videos.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shared {
    text: Option<String>,
    #[serde(default)]
    accepted: BTreeMap<String, Accepted>,
    #[serde(default)]
    frozen: BTreeMap<String, Frozen>,
    /// When it changed, in milliseconds since 1970; none for no style yet.
    #[serde(default)]
    pub at_ms: u64,
    /// What changed, as Versions names it.
    #[serde(default)]
    pub label: String,
}

impl Shared {
    /// The same style, whenever it changed.
    pub fn same(&self, other: &Shared) -> bool {
        (&self.text, &self.accepted, &self.frozen) == (&other.text, &other.accepted, &other.frozen)
    }

    /// EDIT.md as it is in this style; none without one.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// No style: the guide's defaults.
    pub fn is_default(&self) -> bool {
        self.same(&Shared::default())
    }
}

pub struct Store {
    dir: PathBuf,
}

/// Kept in `style/settings.json`, where the app, the CLI and agents' MCP servers all read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct StyleSettings {
    /// Learn from every export and from edits of a kept AI cut. Off, the style learns only when asked to.
    pub learn_from_edits: bool,
}

impl Default for StyleSettings {
    fn default() -> Self {
        Self { learn_from_edits: true }
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::at(learning::style_path().parent().expect("EDIT.md lives in a folder"))
    }
}

impl Store {
    /// The style in `dir`, which holds EDIT.md.
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// What changes whenever the style or what was learned changes.
    pub fn files(&self) -> [PathBuf; 3] {
        [self.edit_md(), self.versions_path(), self.evidence_dir()]
    }

    fn edit_md(&self) -> PathBuf {
        self.dir.join("EDIT.md")
    }

    fn own_dir(&self) -> PathBuf {
        self.dir.join("style")
    }

    fn evidence_dir(&self) -> PathBuf {
        self.own_dir().join("evidence")
    }

    fn versions_path(&self) -> PathBuf {
        self.own_dir().join("versions.jsonl")
    }

    fn settings_path(&self) -> PathBuf {
        self.own_dir().join("settings.json")
    }

    /// How the style learns. A missing or unreadable file is the default, as an install from before the setting has.
    pub fn settings(&self) -> StyleSettings {
        fs::read(self.settings_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &StyleSettings) -> Result<()> {
        fs::create_dir_all(self.own_dir()).with_context(|| format!("Cannot create {}", self.own_dir().display()))?;
        nuzky_session::write_json_atomic(&self.settings_path(), settings)
            .context("SETTINGS_UNWRITABLE: Nuzky couldn't save the setting. Check that the disk has free space.")
    }

    /// Names the version whose EDIT.md is being written, until it is.
    fn writing_path(&self) -> PathBuf {
        self.own_dir().join("writing")
    }

    /// Holds the style's lock, so one writer changes it at a time, across windows and processes.
    fn lock(&self) -> Result<File> {
        fs::create_dir_all(self.own_dir()).with_context(|| format!("Cannot create {}", self.own_dir().display()))?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.own_dir().join("lock"))
            .context("Opening the style's lock")?;
        lock.lock().context("Locking the style")?;
        Ok(lock)
    }

    pub fn view(&self) -> Result<StyleView> {
        let _lock = self.lock()?;
        let versions = self.synced()?;
        self.show(&versions)
    }

    /// EDIT.md as version `index` has it, none for a version without a style.
    pub fn version_text(&self, index: u64) -> Result<Option<String>> {
        let _lock = self.lock()?;
        let versions = self.synced()?;
        let version = versions.into_iter().find(|v| v.index == index);
        Ok(version.with_context(|| format!("UNKNOWN_VERSION: version {index} is not kept"))?.text)
    }

    /// Keeps what was learned from one video. Suggestions are worked out only when the style is
    /// shown, so learning in the background stays cheap.
    pub fn keep_evidence(&self, mut evidence: Evidence) -> Result<()> {
        let _lock = self.lock()?;
        let all = self.evidence()?;
        // Learned again, a video is the newest one, so the newest 12 are those learned last.
        evidence.seq = all.iter().map(|e| e.seq).max().unwrap_or(0) + 1;
        let dir = self.evidence_dir();
        fs::create_dir_all(&dir).with_context(|| format!("Cannot create {}", dir.display()))?;
        write_whole(&dir.join(format!("{:06}.json", evidence.seq)), &serde_json::to_vec(&evidence)?)?;
        let replaced = all.iter().filter(|e| e.key == evidence.key).map(|e| e.seq);
        let mut others: Vec<u64> = all.iter().filter(|e| e.key != evidence.key).map(|e| e.seq).collect();
        others.sort_unstable();
        let oldest = others.iter().rev().skip(MAX_EVIDENCE - 1).copied();
        for old in replaced.chain(oldest) {
            fs::remove_file(dir.join(format!("{old:06}.json"))).context("Forgetting what was learned before")?;
        }
        Ok(())
    }

    /// Writes a style learned from given videos or timelines over the current one as a version,
    /// keeping the creator's own rules. With `seen`, only over that version: the one the creator saw
    /// when they agreed to replace it.
    pub fn replace(&self, learned: &Learned, label: &str, seen: Option<u64>) -> Result<StyleView> {
        let _lock = self.lock()?;
        let versions = self.synced()?;
        let current = versions.last().cloned().unwrap_or_default();
        ensure!(
            seen.is_none_or(|v| v == current.index),
            "STYLE_CHANGED: your style changed meanwhile; look at it again before replacing it"
        );
        let accepted = learned.rules.iter().map(|r| (r.title.to_owned(), accept(r))).collect();
        self.commit(&versions, label, Some(replacing(&current, learned)), accepted, BTreeMap::new())?;
        self.show(&self.read_versions()?)
    }

    /// EDIT.md as `replace` would write it now, and the version it would replace.
    pub fn replacing(&self, learned: &Learned) -> Result<(String, u64)> {
        let _lock = self.lock()?;
        let current = self.synced()?.last().cloned().unwrap_or_default();
        Ok((replacing(&current, learned), current.index))
    }

    /// Puts the rules of `template`, but those in `leave_out`, into the style as a version, in place of the same
    /// rules there and keeping everything else. With `seen`, only over that version: the one the creator saw.
    /// `by` starts the version's label, "AI: " for an agent.
    pub fn add_template(
        &self,
        template: &Template,
        leave_out: &[String],
        by: &str,
        seen: Option<u64>,
    ) -> Result<StyleView> {
        let _lock = self.lock()?;
        let versions = self.synced()?;
        let current = versions.last().cloned().unwrap_or_default();
        ensure!(
            seen.is_none_or(|v| v == current.index),
            "STYLE_CHANGED: your style changed meanwhile; look at what the template adds again"
        );
        let (text, accepted, frozen, _) = adding(&current, template, leave_out)?;
        self.commit(&versions, &format!("{by}Learned from {}", template.name), Some(text), accepted, frozen)?;
        self.show(&self.read_versions()?)
    }

    /// What `add_template` would make the style now: EDIT.md, the version it would go over, and which of the
    /// template's rules replace one the style has.
    pub fn adding_template(&self, template: &Template, leave_out: &[String]) -> Result<TemplatePreview> {
        let _lock = self.lock()?;
        let current = self.synced()?.last().cloned().unwrap_or_default();
        let (text, _, _, replaces) = adding(&current, template, leave_out)?;
        Ok(TemplatePreview { text, version: current.index, replaces })
    }

    pub fn act(&self, action: StyleAction) -> Result<StyleView> {
        self.act_as(action, "")
    }

    /// A change an agent makes for the creator; its version says so.
    pub fn act_for_agent(&self, action: StyleAction) -> Result<StyleView> {
        ensure!(
            !matches!(action, StyleAction::Reset),
            "INVALID_ARGUMENTS: only the creator goes back to the default style, in the app (Your style, Versions)"
        );
        self.act_as(action, "AI: ")
    }

    fn act_as(&self, action: StyleAction, by: &str) -> Result<StyleView> {
        let _lock = self.lock()?;
        let mut versions = self.synced()?;
        let current = versions.last().cloned().unwrap_or_default();
        let mut doc = Doc::parse(current.text.as_deref().unwrap_or(""));
        let (mut accepted, mut frozen) = (current.accepted.clone(), current.frozen.clone());
        let evidence = self.evidence()?;
        let learned = learned_from(&evidence);
        let suggested = |title: &str| {
            learned.as_ref().and_then(|l| l.rules.iter().find(|r| r.title == title)).filter(|r| {
                !current.frozen.contains_key(r.title)
                    && current.accepted.get(r.title).is_none_or(|a| !Rule::same(&a.choices, &r.choices))
            })
        };
        let label = match action {
            StyleAction::Accept { titles, seen } => {
                ensure!(!titles.is_empty(), "INVALID_ARGUMENTS: name the rules to accept");
                ensure!(
                    seen.is_empty() || seen.len() == titles.len(),
                    "INVALID_ARGUMENTS: give the text of every rule or none"
                );
                let learned = learned.as_ref().context("NOT_SUGGESTED: nothing was learned yet")?;
                for (i, title) in titles.iter().enumerate() {
                    let rule =
                        suggested(title).with_context(|| format!("NOT_SUGGESTED: {title} is not a suggestion now"))?;
                    ensure!(
                        seen.get(i).is_none_or(|text| *text == rule.text),
                        "STYLE_CHANGED: the suggestion {title} changed meanwhile; look at it again"
                    );
                    doc.set(doc::rule_heading(rule.title).expect("learned rules have headings"), rule.text.clone());
                    doc.rebuild_settings(Some((rule.title, &rule.settings)));
                    accepted.insert(rule.title.to_owned(), accept(rule));
                }
                if !frozen.contains_key("header") && doc.preamble_is_ours() {
                    doc.set_preamble(format!("{}\n", learned.header));
                }
                if !frozen.contains_key("overview") {
                    doc.set(OVERVIEW, learned.overview.clone());
                }
                if !frozen.contains_key("rare") {
                    match &learned.rare {
                        Some(rare) => doc.set(RARE, rare.clone()),
                        None => doc.remove(RARE),
                    }
                }
                match &titles[..] {
                    [one] => format!("Accepted {one}"),
                    many => format!("Accepted {} rules", many.len()),
                }
            }
            StyleAction::Reject { title } => {
                let rule =
                    suggested(&title).with_context(|| format!("NOT_SUGGESTED: {title} is not a suggestion now"))?;
                frozen.insert(rule.title.to_owned(), Frozen::Rejected);
                format!("Rejected {title}")
            }
            StyleAction::Remove { title } => {
                let heading = rule_in(&doc, &title)?;
                doc.remove(heading);
                doc.rebuild_settings(None);
                accepted.remove(&title);
                frozen.insert(title.clone(), Frozen::Removed);
                format!("Removed {title}")
            }
            StyleAction::Revert { title } => {
                let heading = doc::rule_heading(&title).with_context(|| format!("UNKNOWN_RULE: {title}"))?;
                let now = doc.get(heading).map(str::to_owned);
                // Before the first version there was no style.
                let default = Version::default();
                let older = versions
                    .iter()
                    .rev()
                    .skip(1)
                    .chain([&default])
                    .find(|v| Doc::parse(v.text.as_deref().unwrap_or("")).get(heading).map(str::to_owned) != now)
                    .with_context(|| format!("NOTHING_TO_REVERT: {title} has not changed"))?;
                let then = Doc::parse(older.text.as_deref().unwrap_or(""));
                match then.get(heading) {
                    Some(text) => doc.set(heading, text.to_owned()),
                    None => doc.remove(heading),
                }
                let rows: Vec<(String, String)> = then
                    .settings()
                    .into_iter()
                    .filter(|(name, _)| learning::SETTINGS.contains(&(name.as_str(), title.as_str())))
                    .collect();
                doc.rebuild_settings(Some((&title, &rows)));
                match older.accepted.get(&title) {
                    Some(a) => accepted.insert(title.clone(), a.clone()),
                    None => accepted.remove(&title),
                };
                // A rule that is new in the style had nothing before it, so it goes.
                let (reason, done) = match then.get(heading) {
                    Some(_) => (Frozen::Reverted, "Reverted"),
                    None => (Frozen::Removed, "Removed"),
                };
                frozen.insert(title.clone(), reason);
                format!("{done} {title}")
            }
            StyleAction::LearnAgain { title } => {
                ensure!(frozen.remove(&title).is_some(), "UNKNOWN_RULE: learning does not leave {title} alone");
                format!("Learn {title} again")
            }
            StyleAction::SetOwn { index, text, was } => {
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                ensure!(text.chars().count() <= MAX_OWN_RULE, "TOO_LONG: keep a rule under {MAX_OWN_RULE} characters");
                let own = doc.own();
                ensure!(index.is_none_or(|i| i < own.len()), "UNKNOWN_RULE: that rule of yours is gone");
                ensure!(
                    index.zip(was.as_ref()).is_none_or(|(i, was)| &own[i] == was),
                    "STYLE_CHANGED: that rule of yours changed meanwhile; read the style again"
                );
                ensure!(index.is_some() || !text.is_empty(), "INVALID_ARGUMENTS: write the rule first");
                doc.set_own(index, (!text.is_empty()).then_some(text.as_str()));
                match (index, text.is_empty()) {
                    (None, _) => "Added your rule",
                    (Some(_), false) => "Changed your rule",
                    (Some(_), true) => "Removed your rule",
                }
                .to_owned()
            }
            StyleAction::SetText { text, base_version } => {
                ensure!(
                    base_version == current.index,
                    "STYLE_CHANGED: your style changed meanwhile. Copy your text, open the style again and redo your change."
                );
                let new = Doc::parse(&text);
                hand_edits(&doc, &new, &mut accepted, &mut frozen);
                doc = new;
                "Edited by hand".to_owned()
            }
            StyleAction::Restore { index } => {
                // Version 0 is the style before any change: none, while what was learned stays.
                let none = Version { label: "No style yet".into(), ..Version::default() };
                let version = match index {
                    0 => &none,
                    _ => versions
                        .iter()
                        .find(|v| v.index == index)
                        .with_context(|| format!("UNKNOWN_VERSION: version {index} is not kept"))?,
                };
                doc = Doc::parse(version.text.as_deref().unwrap_or(""));
                (accepted, frozen) = (version.accepted.clone(), version.frozen.clone());
                format!("Restored: {}", version.label.strip_prefix("Restored: ").unwrap_or(&version.label))
            }
            StyleAction::Reset => {
                doc = Doc::parse("");
                (accepted, frozen) = (BTreeMap::new(), BTreeMap::new());
                match fs::remove_dir_all(self.evidence_dir()) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(e).context("Forgetting what was learned");
                    }
                    _ => {}
                }
                "Back to default".to_owned()
            }
        };
        tidy(&mut doc, &frozen);
        let text = (!doc.is_empty()).then(|| doc.text());
        self.commit(&versions, &format!("{by}{label}"), text, accepted, frozen)?;
        versions = self.read_versions()?;
        self.show(&versions)
    }

    /// The style as it is now, for the user's other computers.
    pub fn shared(&self) -> Result<Shared> {
        let _lock = self.lock()?;
        let current = self.synced()?.pop().unwrap_or_default();
        Ok(Shared {
            text: current.text,
            accepted: current.accepted,
            frozen: current.frozen,
            at_ms: current.at_ms,
            label: current.label,
        })
    }

    /// Makes `shared`, a style from the account, the style, as a version called `label`, but only
    /// while the style is still `over`; false when it changed meanwhile.
    pub fn take_shared(&self, shared: &Shared, over: &Shared, label: &str) -> Result<bool> {
        let _lock = self.lock()?;
        let versions = self.synced()?;
        let current = versions.last().cloned().unwrap_or_default();
        let now =
            Shared { text: current.text, accepted: current.accepted, frozen: current.frozen, ..Shared::default() };
        if !over.same(&now) {
            return Ok(false);
        }
        self.commit(&versions, label, shared.text.clone(), shared.accepted.clone(), shared.frozen.clone())?;
        Ok(true)
    }

    /// The versions, after recording a change made to EDIT.md outside Nuzky.
    fn synced(&self) -> Result<Vec<Version>> {
        let versions = self.read_versions()?;
        let file = match fs::read_to_string(self.edit_md()) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e).context("Reading EDIT.md"),
        };
        let current = versions.last().cloned().unwrap_or_default();
        // A write that stopped after its version was saved: finish it.
        if let Ok(index) = fs::read_to_string(self.writing_path()) {
            if index.trim() == current.index.to_string() {
                write_style(&self.edit_md(), current.text.as_deref())?;
                fs::remove_file(self.writing_path()).context("Finishing a change of the style")?;
                return Ok(versions);
            }
            fs::remove_file(self.writing_path()).context("Finishing a change of the style")?;
        }
        if file == current.text {
            return Ok(versions);
        }
        let (mut accepted, mut frozen) = (current.accepted, current.frozen);
        // When the file changed, which may be long before Nuzky noticed: the user's other computers
        // compare it with their own changes.
        let changed_ms = fs::metadata(self.edit_md())
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map_or_else(now_ms, |since| since.as_millis() as u64);
        let label = if versions.is_empty() {
            // Whoever wrote it, learning leaves the text around the rules as it is.
            for name in ["header", "overview", "rare"] {
                frozen.insert(name.to_owned(), Frozen::Edited);
            }
            "Found EDIT.md"
        } else {
            let old = Doc::parse(current.text.as_deref().unwrap_or(""));
            hand_edits(&old, &Doc::parse(file.as_deref().unwrap_or("")), &mut accepted, &mut frozen);
            "Changed outside Nuzky"
        };
        self.append(&versions, label, file, accepted, frozen, changed_ms)?;
        self.read_versions()
    }

    fn commit(
        &self,
        versions: &[Version],
        label: &str,
        text: Option<String>,
        accepted: BTreeMap<String, Accepted>,
        frozen: BTreeMap<String, Frozen>,
    ) -> Result<()> {
        // The version is the commit point; a file not written yet is finished on the next change.
        let index = versions.last().map_or(1, |v| v.index + 1);
        write_whole(&self.writing_path(), index.to_string().as_bytes())?;
        self.append(versions, label, text.clone(), accepted, frozen, now_ms())?;
        write_style(&self.edit_md(), text.as_deref())?;
        fs::remove_file(self.writing_path()).context("Finishing a change of the style")
    }

    fn append(
        &self,
        versions: &[Version],
        label: &str,
        text: Option<String>,
        accepted: BTreeMap<String, Accepted>,
        frozen: BTreeMap<String, Frozen>,
        at_ms: u64,
    ) -> Result<()> {
        let version = Version {
            index: versions.last().map_or(1, |v| v.index + 1),
            at_ms,
            label: label.to_owned(),
            text,
            accepted,
            frozen,
        };
        let mut line = serde_json::to_string(&version)?;
        line.push('\n');
        let path = self.versions_path();
        // A line cut short, by a full disk or a crash, would swallow the next one.
        let torn = !ends_with_newline(&path);
        if torn || versions.len() >= 2 * MAX_VERSIONS {
            let mut all = String::new();
            for v in &versions[versions.len().saturating_sub(MAX_VERSIONS - 1)..] {
                all.push_str(&serde_json::to_string(v)?);
                all.push('\n');
            }
            all.push_str(&line);
            return write_whole(&path, all.as_bytes());
        }
        let mut file =
            OpenOptions::new().create(true).append(true).open(&path).context("Opening the style's versions")?;
        file.write_all(line.as_bytes()).and_then(|()| file.sync_data()).context("Saving a version of the style")
    }

    fn read_versions(&self) -> Result<Vec<Version>> {
        let path = self.versions_path();
        let text = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Ok(meta) if !meta.is_file() || meta.len() > READ_LIMIT => {
                log::error!("Not reading the style's versions in {}", path.display());
                return Ok(Vec::new());
            }
            _ => fs::read_to_string(&path).context("Reading the style's versions")?,
        };
        Ok(text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect())
    }

    /// Evidence in the order it was learned.
    /// The names of the videos the style was learned from, which its lessons keep.
    pub fn taught_by(&self) -> Vec<String> {
        let evidence = self.evidence().unwrap_or_default();
        evidence.into_iter().flat_map(|e| [e.title, e.recording, e.cut]).collect()
    }

    fn evidence(&self) -> Result<Vec<Evidence>> {
        let dir = self.evidence_dir();
        let entries = match fs::read_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.with_context(|| format!("Reading {}", dir.display()))?,
        };
        let mut all: Vec<Evidence> = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            // A file that cannot be read is left out; the video can be learned again.
            match fs::read(&path).map_err(anyhow::Error::from).and_then(|b| Ok(serde_json::from_slice(&b)?)) {
                Ok(evidence) => all.push(evidence),
                Err(error) => log::error!("Leaving out {}: {error:#}", path.display()),
            }
        }
        all.sort_by_key(|e| e.seq);
        Ok(all)
    }

    fn show(&self, versions: &[Version]) -> Result<StyleView> {
        let current = versions.last().cloned().unwrap_or_default();
        let doc = Doc::parse(current.text.as_deref().unwrap_or(""));
        let evidence = self.evidence()?;
        let learned = learned_from(&evidence);
        let rules_now = |title: &str| learned.as_ref().and_then(|l| l.rules.iter().find(|r| r.title == title));
        let confidence = |rule: &Rule| {
            let mut videos: Vec<usize> = rule.moments.iter().map(|m| m.source).collect();
            videos.sort_unstable();
            videos.dedup();
            Confidence {
                level: Level::of(videos.len(), rule.moments.len()),
                videos: videos.len(),
                of: evidence.len(),
                moments: rule.moments.len(),
            }
        };
        let rules = doc
            .rules()
            .into_iter()
            .map(|title| {
                // A rule changed by hand says what the creator wrote, which neither the summary
                // nor what learning finds now describes.
                let by_you = current.frozen.get(title) == Some(&Frozen::Edited);
                let accepted = current.accepted.get(title).filter(|_| !by_you);
                let now = rules_now(title);
                // Learning that now makes other choices backs a different rule, not this one.
                let backed = now.filter(|r| accepted.is_some_and(|a| Rule::same(&a.choices, &r.choices)));
                let template = accepted.and_then(|a| a.template.clone());
                ActiveRule {
                    title: title.to_owned(),
                    summary: accepted.map(|a| a.summary.clone()).unwrap_or_default(),
                    by_you,
                    confidence: backed.map(confidence),
                    state: match (now, backed) {
                        (None, _) if template.is_some() => RuleState::FromTemplate,
                        (None, _) => RuleState::NotSeen,
                        (_, Some(_)) => RuleState::Backed,
                        // Learning leaves a frozen rule alone, so it suggests no change to it.
                        _ if current.frozen.contains_key(title) => RuleState::Kept,
                        _ => RuleState::ChangeSuggested,
                    },
                    template,
                }
            })
            .collect();
        let suggestions = learned
            .iter()
            .flat_map(|l| &l.rules)
            .filter(|r| !current.frozen.contains_key(r.title))
            .filter_map(|rule| {
                let before = current.accepted.get(rule.title);
                if before.is_some_and(|a| Rule::same(&a.choices, &rule.choices)) {
                    return None;
                }
                Some(Suggestion {
                    title: rule.title.to_owned(),
                    summary: rule.summary.clone(),
                    update: doc.rules().contains(&rule.title),
                    changes: changes(before.map_or(&[][..], |a| &a.choices), &rule.choices),
                    confidence: confidence(rule),
                    moments: rule
                        .moments
                        .iter()
                        .map(|m| StyleMoment {
                            video: evidence[m.source].recording.clone(),
                            time_us: m.time_us,
                            line: m.line.clone(),
                        })
                        .collect(),
                    text: rule.text.clone(),
                })
            })
            .collect();
        Ok(StyleView {
            version: current.index,
            own: doc.own(),
            rules,
            suggestions,
            not_learned: current
                .frozen
                .iter()
                .filter(|(title, _)| doc::rule_heading(title).is_some())
                .map(|(title, reason)| NotLearned { title: title.clone(), reason: *reason })
                .collect(),
            sources: evidence
                .iter()
                .rev()
                .map(|e| LearnedFrom { title: e.title.clone(), kind: e.kind, at_ms: e.at_ms, matched: e.matched })
                .collect(),
            versions: versions
                .iter()
                .rev()
                .map(|v| StyleVersion { index: v.index, label: v.label.clone(), at_ms: v.at_ms })
                .collect(),
            text: current.text,
        })
    }
}

/// The style as an agent reads it: what the app shows, with the first moments of each
/// suggestion and the newest versions.
pub fn for_agent(view: &StyleView) -> Result<serde_json::Value> {
    let mut value = serde_json::to_value(view)?;
    for suggestion in value["suggestions"].as_array_mut().into_iter().flatten() {
        if let Some(moments) = suggestion["moments"].as_array_mut() {
            moments.truncate(4);
        }
    }
    if let Some(versions) = value["versions"].as_array_mut() {
        versions.truncate(10);
    }
    Ok(value)
}

/// The rows of EDIT.md's Settings that stand in for tool arguments an agent leaves out, read anew
/// on every call, after those of the project's template, which win in its project. A row that does not hold a
/// value the tool takes is skipped with a warning, so the style never stops an edit; so is an EDIT.md that
/// exists but cannot be read.
#[derive(Default)]
pub struct Defaults {
    rows: Vec<(String, String)>,
    template: Vec<(String, String)>,
    unreadable: Option<String>,
    used: serde_json::Map<String, serde_json::Value>,
    from_template: serde_json::Map<String, serde_json::Value>,
    warnings: Vec<String>,
}

impl Defaults {
    /// The style's rows after the rows of `template`, the project's.
    pub fn read(template: Option<&nuzky_engine::model::ProjectTemplate>) -> Self {
        let template = template.map(|t| Doc::parse(&t.text).settings()).unwrap_or_default();
        match fs::read_to_string(learning::style_path()) {
            Ok(text) => Self { rows: Doc::parse(&text).settings(), template, ..Self::default() },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self { template, ..Self::default() },
            Err(e) => Self { unreadable: Some(e.to_string()), template, ..Self::default() },
        }
    }

    /// Where new captions sit: their middle's offset from the frame's middle, a share of its height.
    pub fn caption_y(&mut self) -> Option<f32> {
        self.take("build_captions y", "transform_y", "a number from -0.45 to 0.45", |v| {
            v.trim().parse::<f32>().ok().filter(|y| (-0.45..=0.45).contains(y))
        })
    }

    /// How often and how far to punch in: "1.20x, 8.0 per minute", or "none" for never.
    pub fn punch_in(&mut self) -> Option<nuzky_analysis::Punch> {
        self.take("Punch in", "punch_in", "\"none\" or a scale and a rate, such as 1.20x, 8.0 per minute", |v| {
            if v.trim() == "none" {
                return Some(nuzky_analysis::Punch { per_minute: 0.0, scale: 1.0 });
            }
            let (scale, rate) = v.split_once(',')?;
            let scale: f64 = scale.trim().strip_suffix('x')?.trim().parse().ok()?;
            let per_minute: f64 = rate.trim().strip_suffix("per minute")?.trim().parse().ok()?;
            ((1.0..=3.0).contains(&scale) && (0.0..=60.0).contains(&per_minute))
                .then_some(nuzky_analysis::Punch { per_minute, scale })
        })
    }

    pub fn pause_us(&mut self) -> Option<i64> {
        self.take("edit_transcript shorten_pauses_us", "shorten_pauses_us", "a whole number from 0 to 10000000", |v| {
            v.parse().ok().filter(|us| (0..=10_000_000).contains(us))
        })
    }

    // An unreadable EDIT.md is reported once the rows every edit relies on are read; these optional rows stay quiet,
    // so a pause the agent gives itself still warns about nothing.
    pub fn keep_before_word_us(&mut self) -> Option<i64> {
        if self.unreadable.is_some() {
            return None;
        }
        self.take(
            "edit_transcript keep_before_word_us",
            "keep_before_word_us",
            "a whole number from 0 to 1000000",
            |v| v.parse().ok().filter(|us| (0..=1_000_000).contains(us)),
        )
    }

    pub fn keep_after_word_us(&mut self) -> Option<i64> {
        if self.unreadable.is_some() {
            return None;
        }
        self.take("edit_transcript keep_after_word_us", "keep_after_word_us", "a whole number from 0 to 1000000", |v| {
            v.parse().ok().filter(|us| (0..=1_000_000).contains(us))
        })
    }

    pub fn max_words(&mut self) -> Option<usize> {
        self.take("build_captions max_words", "max_words", "a whole number above 0", |v| {
            v.parse().ok().filter(|&n| n > 0)
        })
    }

    pub fn max_chars(&mut self) -> Option<usize> {
        self.take("build_captions max_chars", "max_chars", "a whole number above 0", |v| {
            v.parse().ok().filter(|&n| n > 0)
        })
    }

    /// The learned caption look on a canvas of this size. Learning writes its sizes for a frame
    /// 1080 pixels across its shorter side.
    pub fn caption_style(&mut self, (width, height): (u32, u32)) -> Option<TextStyle> {
        self.take("build_captions style", "style", "a caption style that fits this canvas", |v| {
            let mut style: TextStyle = serde_json::from_str(v).ok()?;
            style.scale_pixels(unit_of(width, height));
            nuzky_session::text_style(&style, (width, height)).is_ok().then_some(style)
        })
    }

    fn take<T: Serialize>(
        &mut self,
        row: &str,
        argument: &str,
        expected: &str,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Option<T> {
        if let Some(error) = self.unreadable.take() {
            self.warnings.push(format!("EDIT.md could not be read ({error}), so the defaults apply instead"));
        }
        if let Some((_, value)) = self.template.iter().find(|(name, _)| name == row) {
            match parse(value) {
                Some(parsed) => {
                    self.from_template.insert(argument.to_owned(), serde_json::to_value(&parsed).unwrap_or_default());
                    return Some(parsed);
                }
                None => self.warnings.push(format!(
                    "The template's Settings row \"{row}\" is not {expected}, so the style or the default applies instead"
                )),
            }
        }
        let (_, value) = self.rows.iter().find(|(name, _)| name == row)?;
        let parsed = parse(value);
        if let Some(p) = &parsed {
            self.used.insert(argument.to_owned(), serde_json::to_value(p).unwrap_or_default());
        } else {
            self.warnings
                .push(format!("EDIT.md's Settings row \"{row}\" is not {expected}, so the default applies instead"));
        }
        parsed
    }

    /// `response` with `from_style` and `from_template`, the values taken from the style and from the project's
    /// template, and `style_warnings`.
    pub fn note(self, mut response: serde_json::Value) -> serde_json::Value {
        if !self.used.is_empty() {
            response["from_style"] = self.used.into();
        }
        if !self.from_template.is_empty() {
            response["from_template"] = self.from_template.into();
        }
        if !self.warnings.is_empty() {
            response["style_warnings"] = self.warnings.into();
        }
        response
    }
}

fn accept(rule: &Rule) -> Accepted {
    Accepted { summary: rule.summary.clone(), choices: rule.choices.clone(), template: None }
}

/// The style `current` with the template's kept rules in it: EDIT.md, what learning knows of its rules, and the
/// titles of the rules it replaces. A rule the creator kept out of learning comes back, as they chose it now.
#[allow(clippy::type_complexity)]
fn adding(
    current: &Version,
    template: &Template,
    leave_out: &[String],
) -> Result<(String, BTreeMap<String, Accepted>, BTreeMap<String, Frozen>, Vec<String>)> {
    let rules = template.style_rules(leave_out);
    ensure!(!rules.is_empty(), "NOTHING_KEPT: keep at least one thing the template teaches");
    let mut doc = Doc::parse(current.text.as_deref().unwrap_or(""));
    let (mut accepted, mut frozen) = (current.accepted.clone(), current.frozen.clone());
    let replaces: Vec<String> =
        rules.iter().filter(|r| doc.rules().contains(&r.title)).map(|r| r.title.to_owned()).collect();
    for rule in &rules {
        doc.set(doc::rule_heading(rule.title).expect("template rules have headings"), rule.text.clone());
        doc.rebuild_settings(Some((rule.title, &rule.settings)));
        accepted.insert(rule.title.to_owned(), Accepted { template: Some(template.name.clone()), ..accept(rule) });
        frozen.remove(rule.title);
    }
    if doc.preamble().trim().is_empty() {
        doc.set_preamble(doc::PREAMBLE.to_owned());
    }
    Ok((doc.text(), accepted, frozen, replaces))
}

/// A learned style with the creator's own rules from `current`.
fn replacing(current: &Version, learned: &Learned) -> String {
    let mut doc = Doc::parse(&learned.document());
    let old = Doc::parse(current.text.as_deref().unwrap_or(""));
    if let Some(own) = old.get(doc::OWN) {
        doc.set(doc::OWN, own.to_owned());
    }
    let mut rows = doc.settings();
    rows.extend(old.settings().into_iter().filter(|(name, _)| {
        matches!(name.as_str(), "edit_transcript keep_before_word_us" | "edit_transcript keep_after_word_us")
    }));
    doc.set(doc::SETTINGS_HEADING, learning::settings_block(&rows));
    doc.text()
}

fn learned_from(evidence: &[Evidence]) -> Option<Learned> {
    let sources: Vec<Source> = evidence.iter().map(Evidence::source).collect();
    (!sources.is_empty()).then(|| learning::learned(&sources))
}

fn rule_in(doc: &Doc, title: &str) -> Result<&'static str> {
    doc::rule_heading(title)
        .filter(|h| doc.get(h).is_some())
        .with_context(|| format!("UNKNOWN_RULE: your style has no rule {title}"))
}

/// Learning leaves alone what the creator changed by hand, and forgets rules they deleted.
fn hand_edits(old: &Doc, new: &Doc, accepted: &mut BTreeMap<String, Accepted>, frozen: &mut BTreeMap<String, Frozen>) {
    for name in doc::edited(old, new) {
        let gone = doc::rule_heading(&name).is_some_and(|h| new.get(h).is_none());
        if gone {
            accepted.remove(&name);
        }
        frozen.insert(name, if gone { Frozen::Removed } else { Frozen::Edited });
    }
}

/// Without learned rules the text around them goes too, so a style of the creator's own rules
/// reads as only that.
fn tidy(doc: &mut Doc, frozen: &BTreeMap<String, Frozen>) {
    if !doc.rules().is_empty() {
        return;
    }
    if !frozen.contains_key("overview") {
        doc.remove(OVERVIEW);
    }
    if !frozen.contains_key("rare") {
        doc.remove(RARE);
    }
    if !frozen.contains_key("header") && doc.preamble_is_ours() {
        doc.set_preamble(if doc.blocks.len() > 1 { doc::PREAMBLE.to_owned() } else { String::new() });
    }
}

fn changes(before: &[Choice], after: &[Choice]) -> Vec<Change> {
    let mut out: Vec<Change> = after
        .iter()
        .filter_map(|new| {
            let old = before.iter().find(|c| c.name == new.name);
            (!old.is_some_and(|old| old.same(new))).then(|| Change {
                name: new.name.clone(),
                from: old.map(|c| c.value.clone()),
                to: Some(new.value.clone()),
            })
        })
        .collect();
    out.extend(before.iter().filter(|old| !after.iter().any(|c| c.name == old.name)).map(|old| Change {
        name: old.name.clone(),
        from: Some(old.value.clone()),
        to: None,
    }));
    out
}

/// An empty or missing file counts as ending well.
fn ends_with_newline(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = File::open(path) else { return true };
    if file.seek(SeekFrom::End(-1)).is_err() {
        return true;
    }
    let mut last = [0u8];
    file.read_exact(&mut last).is_ok_and(|()| last[0] == b'\n')
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Writes beside the target first, so a reader never sees half a file.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path.file_name().context("A style file needs a name")?.to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.{}.part", std::process::id()));
    fs::write(&tmp, bytes)
        .and_then(|()| fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
        .with_context(|| format!("Cannot write {}", path.display()))
}

fn write_style(path: &Path, text: Option<&str>) -> Result<()> {
    match text {
        Some(text) => write_whole(path, text.as_bytes()),
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).context("Removing EDIT.md"),
            _ => Ok(()),
        },
    }
}

/// A video file with its words, recognised now if none are stored.
pub struct Video {
    pub asset: Asset,
    pub record: Record,
}

/// How a video whose words are not stored is recognised: with which speech model, and where the word timing model comes
/// from.
#[derive(Clone, Debug)]
pub struct Hearing {
    pub model: String,
    pub timing: Timing,
}

/// The best installed model, or the one the app offers, and the word timing model downloaded on first use.
impl Default for Hearing {
    fn default() -> Self {
        Self { model: best_model().into(), timing: Timing::Download }
    }
}

/// Reads a video and its words the way `nuzky style` always has: stored words when they are in
/// `language` (any for "auto"), else recognised as `hearing` says.
pub fn video(
    path: &Path,
    language: &str,
    hearing: &Hearing,
    store: &TranscriptStore,
    cache: &Path,
    cancel: &AtomicBool,
    stage: impl FnMut(Stage),
) -> Result<Video> {
    let asset = nuzky_engine::media::probe(path, stable_id(path)?)
        .with_context(|| format!("Cannot read {}", file_name(path)))?;
    ensure!(nuzky_engine::audio::has_audio(&asset), "{} has no sound", file_name(path));
    // Nuzky hears speech in videos only; a sound file on the timeline is music.
    ensure!(
        asset.kind == AssetKind::Video,
        "{} has no picture: style learns from and scores video recordings",
        file_name(path)
    );
    // A language asked for explicitly corrects a recognition stored in another one.
    if let Some(record) = store.get(&asset)?
        && (language == "auto" || record.language == language)
    {
        return Ok(Video { asset, record });
    }
    let Hearing { model, timing } = hearing;
    let record = recognise(store, &asset, cache, model, &models(model)?, language, *timing, cancel, stage)?;
    Ok(Video { asset, record })
}

/// Measures the finished video at `path` for a template, all on this computer: its words as `hearing` says when it has
/// sound (`stage` as `video` reports it), then its picture (`progress`, 0 to 1) and sound.
/// `name` is what the template is called, the file's name without it. Its words and sound are worked on in a folder
/// of their own in `cache`, which goes when measuring ends however it ends, so nothing of the video stays.
pub fn measure(
    path: &Path,
    name: Option<&str>,
    hearing: &Hearing,
    cache: &Path,
    cancel: &AtomicBool,
    stage: impl FnMut(Stage),
    progress: &mut dyn FnMut(f32),
) -> Result<Template> {
    let asset = nuzky_engine::media::probe(path, stable_id(path)?)
        .with_context(|| format!("UNREADABLE: {} is not a video Nuzky can read", file_name(path)))?;
    ensure!(asset.kind == AssetKind::Video, "NO_PICTURE: {} has no picture: choose a finished video", file_name(path));
    let scratch = cache.join(format!("template-{}", nuzky_engine::edit::new_id()));
    let measured = (|| {
        let words = if nuzky_engine::audio::has_audio(&asset) {
            let store = TranscriptStore::at(scratch.join("transcripts"))?;
            video(path, "auto", hearing, &store, &scratch, cancel, stage)?.record.words
        } else {
            Vec::new()
        };
        learning::template(&asset, &words, &scratch, progress, &|| cancel.load(Ordering::Relaxed))
    })();
    let _ = fs::remove_dir_all(&scratch);
    let mut template = measured?;
    template.name = name.map_or_else(|| file_name(path), str::to_owned);
    Ok(template)
}

/// Downloads the video a YouTube link points at into the cache, joined into one file, for `measure`: its path and
/// title. The picture and sound downloaded go at once; the caller deletes the joined file once measured. The user must have agreed to YouTube's terms first, as for any
/// video from a link.
pub fn fetch_link(
    link: &str,
    cache: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(f32),
) -> Result<(PathBuf, String)> {
    let video = crate::videos::link(link, cancel)?;
    let download = crate::videos::fetch(&video.id, cache, cancel, progress)?;
    let path = cache.join("youtube").join(format!("template-{}-{}.mp4", video.id, nuzky_engine::edit::new_id()));
    let joined = nuzky_engine::join::join(&download.picture, Some(&download.sound), &path, None, cancel);
    // Only the joined file is measured, and it goes once measured; nothing of the video stays in the cache.
    let _ = fs::remove_file(&download.picture);
    let _ = fs::remove_file(&download.sound);
    if let Err(error) = joined {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok((path, video.title))
}

/// The same file gets the same id, so its sound is extracted once into the shared cache.
fn stable_id(path: &Path) -> Result<String> {
    use std::hash::{Hash, Hasher};
    let path = dunce::canonicalize(path).with_context(|| format!("Cannot find {}", path.display()))?;
    let metadata = path.metadata()?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (&path, metadata.len(), metadata.modified()?).hash(&mut hash);
    Ok(format!("style-{:016x}", hash.finish()))
}

/// Where the cut came from in the recording, refused when too little of it is there: by sound,
/// and by the words the cut says, which a cut of another recording only seems to share.
pub fn aligned(recording: &Video, cut: &Video, cache: &Path, cancelled: &dyn Fn() -> bool) -> Result<Alignment> {
    let mut alignment = learning::align(&recording.asset, &cut.asset, cache, cancelled)?;
    if let Some(words) = alignment.words_found(&recording.record.words, &cut.record.words) {
        alignment.matched = alignment.matched.min(words);
    }
    ensure!(
        alignment.matched >= MIN_MATCH,
        "NO_MATCH: only {:.0}% of the speech of {} is in {}, so it was not cut from it",
        alignment.matched * 100.0,
        cut.asset.name,
        recording.asset.name
    );
    Ok(alignment)
}

/// What a recording and the finished video cut from it teach.
pub fn compare(
    recording: &Video,
    cut: &Video,
    store: &TranscriptStore,
    cache: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Evidence> {
    let alignment = aligned(recording, cut, cache, cancelled)?;
    let picture = learning::picture(&recording.asset, &cut.asset, &alignment, cancelled)?;
    if cancelled() {
        bail!("CANCELLED: learning was stopped");
    }
    Ok(Evidence {
        seq: 0,
        key: format!("pair:{}:{}", store.fingerprint(&recording.asset)?, store.fingerprint(&cut.asset)?),
        kind: EvidenceKind::Pair,
        title: format!("{} and {}", recording.asset.name, cut.asset.name),
        at_ms: now_ms(),
        matched: Some(alignment.matched),
        recording: recording.asset.name.clone(),
        cut: cut.asset.name.clone(),
        language: recording.record.language.clone(),
        recording_us: recording.asset.duration_us,
        words: recording.record.words.clone(),
        cut_words: cut.record.words.clone(),
        alignment,
        picture,
        places: None,
        corrections: Vec::new(),
    })
}

/// Framing is read this often within a clip, and this far from its ends, as in a finished video.
const SAMPLE_US: i64 = 500_000;
const EDGE_US: i64 = 200_000;
/// A smaller change of scale is not a zoom.
const MIN_ZOOM: f32 = 0.03;

/// What a project teaches, read from its timeline: the words its heard clips play, where each
/// clip comes from, the pauses between words, its captions and how its clips are framed and
/// zoomed. The recording is every transcribed video it hears, one after another. None when it
/// hears no transcribed speech or plays everything that was recorded.
pub fn project_evidence(project: &Project, path: &Path, transcripts: &TranscriptStore) -> Result<Option<Evidence>> {
    let heard = crate::transcript::heard_assets(project);
    let mut records = Vec::new();
    for asset in project.assets.iter().filter(|a| heard.contains(&a.id)) {
        if let Some(record) = transcripts.get(asset)? {
            records.push((asset, record));
        }
    }
    let Some((_, first)) = records.first() else { return Ok(None) };
    let language = first.language.clone();
    let sources = records.iter().map(|(a, r)| (a.id.clone(), r.words.clone())).collect();
    let derived = crate::transcript::Derived::new(project, sources, Vec::new());
    // Each file's words after the files before it.
    let mut offsets = std::collections::HashMap::new();
    let (mut words, mut owners) = (Vec::new(), Vec::new());
    let mut recorded = 0;
    for (asset, _) in &records {
        // Footage a YouTube video's part keeps hidden was never part of the recording the user saw.
        let (from, to) = crate::recap::imported_span(project, asset);
        offsets.insert(asset.id.as_str(), recorded - from);
        for word in derived.sources[&asset.id].iter().filter(|w| w.start_us >= from && w.end_us <= to) {
            let shift = recorded - from;
            words.push(Word { start_us: word.start_us + shift, end_us: word.end_us + shift, ..word.clone() });
            owners.push((asset.id.as_str(), word.start_us));
        }
        recorded += to - from;
    }
    // Every clip that is heard playing a transcribed file is a piece of the recording.
    let mut clips: Vec<_> = project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().filter(move |c| is_heard(project, t, c)))
        .filter_map(|c| match &c.content {
            ClipContent::Media { asset_id, source_in_us, .. } => {
                offsets.get(asset_id.as_str()).map(|offset| (c, offset + source_in_us))
            }
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => None,
        })
        .collect();
    clips.sort_by_key(|(c, _)| (c.start_us, c.id.clone()));
    let pieces: Vec<Piece> = clips
        .iter()
        .map(|(c, from)| Piece { start_us: c.start_us, end_us: c.end_us(), offset_us: from - c.start_us })
        .collect();
    let mut places: Vec<Place> = vec![None; words.len()];
    for word in &derived.words {
        let Some(i) = owners.iter().position(|&(a, s)| a == word.asset_id && s == word.source_start_us) else {
            continue;
        };
        let piece = clips.iter().position(|(c, _)| c.id == word.clip_id);
        if places[i].is_none()
            && let Some(piece) = piece
        {
            places[i] = Some((piece, word.start_us, word.end_us));
        }
    }
    // Every word, each file in one piece: the recording as it was, nothing cut.
    if places.iter().all(Option::is_some) && clips.len() <= records.len() {
        return Ok(None);
    }
    let cut_words: Vec<Word> = derived
        .words
        .iter()
        .map(|w| Word { start_us: w.start_us, end_us: w.end_us, text: w.text.clone(), probability: w.probability })
        .collect();
    let alignment = Alignment {
        recording_pauses: learning::pauses_between(&words),
        cut_pauses: learning::pauses_between(&cut_words),
        matched: 1.0,
        cut_duration_us: project.duration_us(),
        pieces,
    };
    let corrections = project
        .word_corrections
        .iter()
        .filter_map(|c| {
            let word =
                derived.words.iter().find(|w| w.asset_id == c.asset_id && w.source_start_us == c.source_start_us)?;
            Some(Correction { time_us: word.start_us, heard: c.original.clone(), text: c.text.clone() })
        })
        .collect();
    let key = format!("project:{}", dunce::canonicalize(path).unwrap_or_else(|_| path.to_owned()).display());
    Ok(Some(Evidence {
        seq: 0,
        key,
        kind: EvidenceKind::Project,
        title: project.name.clone(),
        at_ms: now_ms(),
        matched: None,
        recording: project.name.clone(),
        cut: format!("{}, as edited", project.name),
        language,
        recording_us: recorded,
        words,
        cut_words,
        picture: project_picture(project, &clips.iter().map(|(c, _)| *c).collect::<Vec<_>>()),
        alignment,
        places: Some(places),
        corrections,
    }))
}

/// Captions and their look from the Captions track; framing and zoom from the clips of the recording.
fn project_picture(project: &Project, clips: &[&nuzky_engine::model::Clip]) -> Picture {
    let to_reel = 1080.0 / project.canvas.width.min(project.canvas.height).max(1) as f32;
    let mut captions: Vec<Caption> = Vec::new();
    let mut heights: Vec<f32> = Vec::new();
    let mut looks: Vec<CaptionLook> = Vec::new();
    for clip in project.tracks.iter().filter(|t| t.is_speech_captions() && !t.hidden).flat_map(|t| &t.clips) {
        let ClipContent::Text { text, style, transform, .. } = &clip.content else { continue };
        captions.push(Caption {
            start_us: clip.start_us,
            end_us: clip.end_us(),
            words: text.split_whitespace().count(),
        });
        heights.push(0.5 + transform.y);
        // The size viewers see: keyframes set the scale drawn, and its middle is past any animation.
        let scale = transform_at(clip, clip.start_us + clip.duration_us / 2).0.scale;
        // Half pixels, so Reel's 7.5 pixel outline stays as it is.
        let px = |v: f32| (v * scale * to_reel * 2.0).round() / 2.0;
        looks.push(CaptionLook {
            font: style.font_family.clone(),
            size: px(style.font_size),
            color: style.color.clone(),
            bold: style.bold,
            weight: style.font_weight,
            outline: (style.stroke_width > 0.0).then(|| (style.stroke_color.clone(), px(style.stroke_width))),
            shadow: style.shadow.clone(),
            letter_spacing: style.letter_spacing,
            line_spacing: style.line_spacing,
            background: style.background.clone(),
            highlight: style.highlight.clone(),
            keywords: style.keywords.clone(),
            letter_case: style.letter_case,
            align: style.align,
            box_radius: style.box_radius,
        });
    }
    captions.sort_by_key(|c| c.start_us);
    heights.sort_by(f32::total_cmp);
    let caption_band = heights.get(heights.len() / 2).map(|&middle| (middle, middle));
    // The picture of the recording: video clips, which a detached sound clip is not.
    let pictured: Vec<&nuzky_engine::model::Clip> = project
        .tracks
        .first()
        .into_iter()
        .flat_map(|t| &t.clips)
        .filter(|c| match &c.content {
            ClipContent::Media { asset_id, .. } => {
                project.asset(asset_id).is_some_and(|a| a.kind == AssetKind::Video)
                    && clips
                        .iter()
                        .any(|h| matches!(&h.content, ClipContent::Media { asset_id: a, .. } if a == asset_id))
            }
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => false,
        })
        .collect();
    let mut framing = Vec::new();
    let mut zooms = Vec::new();
    for (i, clip) in pictured.iter().enumerate() {
        let mut t = clip.start_us + EDGE_US;
        while t < clip.end_us() - EDGE_US {
            let (transform, _) = transform_at(clip, t);
            framing.push(Framing { time_us: t, scale: transform.scale, x: transform.x, y: transform.y });
            t += SAMPLE_US;
        }
        if let Some(next) = pictured.get(i + 1).filter(|n| n.start_us == clip.end_us()) {
            let (from, to) = (transform_at(clip, clip.end_us() - 1).0.scale, transform_at(next, next.start_us).0.scale);
            if (to - from).abs() >= MIN_ZOOM {
                zooms.push(ZoomChange { start_us: next.start_us, end_us: next.start_us, from, to, at_cut: true });
            }
        }
        for pair in clip.keyframes.windows(2) {
            let (from, to) = (pair[0].transform.scale, pair[1].transform.scale);
            if (to - from).abs() >= MIN_ZOOM {
                let at = |t_us: i64| clip.start_us + t_us;
                let (start_us, end_us) = (at(pair[0].t_us), at(pair[1].t_us));
                zooms.push(ZoomChange { start_us, end_us, from, to, at_cut: false });
            }
        }
    }
    zooms.sort_by_key(|z| z.start_us);
    Picture { skipped: None, captions, caption_band, framing, zooms, look: CaptionLook::most_common(looks) }
}

/// A project to learn from as it was at one moment, with the AI runs before it, so what it
/// teaches is checked against that same state however long learning takes.
pub struct Moment {
    project: Project,
    path: PathBuf,
    edited: bool,
    runs: Option<(Project, Option<Project>)>,
    /// Where the creator's settings are read again when the lesson is worked out, as they may turn learning off
    /// while an export runs.
    style: PathBuf,
}

/// What learning from a project the creator exported, or `edited` after an AI cut it, needs, taken
/// now. None while the creator turned off learning from their edits, while an AI run is open, for a project with the
/// tour's sample video on its timeline, which is nobody's own cut, or for edits when no AI run was kept. It costs a
/// look at the project's newest versions, so the slow part is left to `Moment::lesson`.
pub fn moment(session: &ProjectSession, project: Project, run_open: bool, edited: bool) -> Result<Option<Moment>> {
    moment_for(&Store::default(), session, project, run_open, edited)
}

fn moment_for(
    store: &Store,
    session: &ProjectSession,
    project: Project,
    run_open: bool,
    edited: bool,
) -> Result<Option<Moment>> {
    if !store.settings().learn_from_edits {
        return Ok(None);
    }
    let on_timeline = |asset: &Asset| {
        project
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .any(|clip| matches!(&clip.content, ClipContent::Media { asset_id, .. } if *asset_id == asset.id))
    };
    if run_open || project.assets.iter().any(|asset| on_timeline(asset) && crate::sample::is_sample(asset)) {
        return Ok(None);
    }
    let runs = session.run_versions()?;
    if edited && runs.is_none() {
        return Ok(None);
    }
    Ok(Some(Moment { project, path: session.path(), edited, runs, style: store.dir.clone() }))
}

impl Moment {
    /// What it teaches. Nothing from a project exactly as the AI's last run left it: the AI would
    /// only learn its own cut. Edits that undo the run teach nothing either, while an export of
    /// the creator's own cut from before the run does.
    pub fn lesson(&self, transcripts: &TranscriptStore) -> Result<Option<Evidence>> {
        if !Store::at(&self.style).settings().learn_from_edits {
            return Ok(None);
        }
        let Some(evidence) = project_evidence(&self.project, &self.path, transcripts)? else { return Ok(None) };
        if let Some((after, before)) = &self.runs {
            for other in std::iter::once(after).chain(before.as_ref().filter(|_| self.edited)) {
                if project_evidence(other, &self.path, transcripts)?.is_some_and(|o| o.same_lesson(&evidence)) {
                    return Ok(None);
                }
            }
        }
        Ok(Some(evidence))
    }
}

/// What an imported timeline offers to learn from, read at once: the recordings it hears and what
/// is missing or not read. Recognising their speech is left to learning.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TimelinePlan {
    pub path: String,
    /// The timeline's name, or its file's.
    pub name: String,
    pub duration_us: i64,
    pub recordings: Vec<PlannedRecording>,
    /// Captions and titles on it.
    pub texts: usize,
    /// What the file holds that is not read, in plain words.
    pub unread: Vec<String>,
    /// Why nothing can be read from it.
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PlannedRecording {
    pub path: String,
    pub name: String,
    /// How many of its clips are heard.
    pub clips: usize,
    /// Why it cannot be learned from, such as "not on this computer".
    pub missing: Option<String>,
}

/// What an imported timeline plays, with its media made canonical, so one file is one recording
/// however its clips name it.
fn read_timeline(path: &Path) -> Result<(nuzky_interchange::Read, String)> {
    let mut read = nuzky_interchange::read(path)?.played();
    for clip in read.timeline.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        if let Some(canonical) = clip.path.as_ref().and_then(|p| dunce::canonicalize(p).ok()) {
            clip.path = Some(canonical);
        }
    }
    let name = match read.timeline.name.trim() {
        "" => path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        name => name.to_owned(),
    };
    Ok((read, name))
}

/// Why a recording a timeline names cannot be read.
const NOT_HERE: &str = "not on this computer";

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub fn plan(path: &Path) -> TimelinePlan {
    let mut plan = TimelinePlan {
        path: path.display().to_string(),
        name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        duration_us: 0,
        recordings: Vec::new(),
        texts: 0,
        unread: Vec::new(),
        error: None,
    };
    let (read, name) = match read_timeline(path) {
        Ok(read) => read,
        Err(error) => {
            plan.error = Some(error.to_string());
            return plan;
        }
    };
    let timeline = &read.timeline;
    plan.name = name;
    plan.duration_us = timeline.duration_us();
    plan.texts = timeline.tracks.iter().map(|t| t.texts.len()).sum();
    plan.recordings = learning::heard_media(timeline)
        .into_iter()
        .map(|media| PlannedRecording {
            path: media.display().to_string(),
            name: file_name(media),
            clips: learning::speech_clips(timeline, media).len(),
            missing: if !media.is_file() {
                Some(NOT_HERE.into())
            } else {
                match nuzky_engine::media::probe(media, String::new()) {
                    Err(_) => Some("not a video Nuzky can read".into()),
                    Ok(a) if a.kind != AssetKind::Video => Some("a sound file; style learns from videos".into()),
                    Ok(a) if !nuzky_engine::audio::has_audio(&a) => Some("a video without sound".into()),
                    Ok(_) => None,
                }
            },
        })
        .collect();
    if plan.recordings.is_empty() {
        plan.error = Some("It plays no media files on this computer".into());
    }
    plan.unread = read.unread;
    plan
}

/// What an imported timeline teaches, recording by recording, in the order they are heard: the
/// evidence, or why there is none. `video` reads a recording with its words, the slow part.
pub fn timeline_lessons(
    path: &Path,
    transcripts: &TranscriptStore,
    cancelled: &dyn Fn() -> bool,
    mut video: impl FnMut(&Path) -> Result<Video>,
) -> Result<Vec<(String, Result<Evidence, String>)>> {
    let (read, name) = read_timeline(path)?;
    let timeline = &read.timeline;
    let media = learning::heard_media(timeline);
    let mut videos = Vec::new();
    for &m in &media {
        ensure!(!cancelled(), "CANCELLED: learning was stopped");
        // Anything but a regular file, such as a pipe a shared timeline names, would never end reading.
        videos.push(if m.is_file() { video(m).map_err(|e| format!("{e:#}")) } else { Err(NOT_HERE.into()) });
    }
    ensure!(!cancelled(), "CANCELLED: learning was stopped");
    let recordings: Vec<learning::Recording> = media
        .iter()
        .zip(&videos)
        .filter_map(|(m, v)| {
            let v = v.as_ref().ok()?;
            Some(learning::Recording {
                path: m,
                name: v.asset.name.clone(),
                language: v.record.language.clone(),
                duration_us: v.asset.duration_us,
                words: &v.record.words,
            })
        })
        .collect();
    let mut taught = learning::lessons(timeline, &name, &recordings).into_iter();
    let key = format!("timeline:{}", dunce::canonicalize(path).unwrap_or_else(|_| path.to_owned()).display());
    let mut out = Vec::new();
    for (m, v) in media.iter().zip(videos) {
        let video = match v {
            Ok(video) => video,
            Err(why) => {
                out.push((file_name(m), Err(why)));
                continue;
            }
        };
        let lesson = taught.next().expect("a lesson for every recording read");
        out.push((
            video.asset.name.clone(),
            match lesson {
                Ok(l) => Ok(Evidence {
                    seq: 0,
                    key: format!("{key}:{}", transcripts.fingerprint(&video.asset)?),
                    kind: EvidenceKind::Timeline,
                    title: format!("{} in {name}", video.asset.name),
                    at_ms: now_ms(),
                    matched: None,
                    recording: l.recording,
                    cut: l.cut,
                    language: l.language,
                    recording_us: l.recording_us,
                    words: l.words,
                    cut_words: l.cut_words,
                    alignment: l.alignment,
                    picture: l.picture,
                    places: Some(l.places),
                    corrections: Vec::new(),
                }),
                Err(why) => Err(why.to_owned()),
            },
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use nuzky_analysis::Range;
    use nuzky_analysis::style::{Caption, Piece};
    use nuzky_session::host::Host;

    use super::*;

    /// A recording of retakes, fillers and a side remark, cut the way a creator would, with
    /// pauses of `pause_us` left between the kept sentences.
    fn evidence(key: &str, pause_us: i64) -> Evidence {
        let sentences = [
            ("So today I want to", false),
            ("So today I want to show you my edit.", true),
            ("First I record it all", false),
            ("First I record it all in one take.", true),
            ("Um", false),
            ("Then I remove the", false),
            ("Then I remove the slips and pauses.", true),
            ("This is a side remark nobody needs.", false),
            ("Captions go on top.", true),
            ("That is all for today.", true),
        ];
        let (mut words, mut cut_words, mut pieces) = (Vec::new(), Vec::new(), Vec::new());
        let (mut t, mut c) = (500_000i64, 0i64);
        for (text, kept) in sentences {
            let first = words.len();
            for w in text.split(' ') {
                words.push(Word { start_us: t, end_us: t + 300_000, text: w.into(), probability: 1.0 });
                t += 350_000;
            }
            let (start, end) = (words[first].start_us - 50_000, words.last().unwrap().end_us + 50_000);
            if kept {
                let offset = start - c;
                cut_words.extend(words[first..].iter().map(|w| Word {
                    start_us: w.start_us - offset,
                    end_us: w.end_us - offset,
                    ..w.clone()
                }));
                pieces.push(Piece { start_us: c, end_us: c + end - start, offset_us: offset });
                c += end - start;
            }
            t += 800_000;
        }
        let alignment = Alignment {
            cut_pauses: pieces
                .windows(2)
                .map(|p| Range { start_us: p[1].start_us - pause_us / 2, end_us: p[1].start_us + pause_us / 2 })
                .collect(),
            recording_pauses: vec![Range { start_us: 0, end_us: 500_000 }],
            matched: 1.0,
            cut_duration_us: c,
            pieces,
        };
        let captions =
            (0..c / 500_000).map(|i| Caption { start_us: i * 500_000, end_us: (i + 1) * 500_000, words: 2 }).collect();
        Evidence {
            seq: 0,
            key: key.into(),
            kind: EvidenceKind::Pair,
            title: format!("{key}.mov and reel.mp4"),
            at_ms: 1,
            matched: Some(1.0),
            recording: format!("{key}.mov"),
            cut: "reel.mp4".into(),
            language: "en".into(),
            recording_us: t,
            words,
            cut_words,
            alignment,
            picture: Picture {
                skipped: None,
                captions,
                caption_band: Some((0.6, 0.66)),
                framing: Vec::new(),
                zooms: Vec::new(),
                look: None,
            },
            places: None,
            corrections: Vec::new(),
        }
    }

    fn add(store: &Store, evidence: Evidence) -> StyleView {
        store.keep_evidence(evidence).unwrap();
        store.view().unwrap()
    }

    fn store() -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("nuzky-style-{}", nuzky_engine::edit::new_id()));
        (Store::at(&dir), dir)
    }

    fn file(dir: &Path) -> Option<String> {
        fs::read_to_string(dir.join("EDIT.md")).ok()
    }

    fn titles(view: &StyleView) -> Vec<String> {
        view.suggestions.iter().map(|s| s.title.clone()).collect()
    }

    #[test]
    fn learning_suggests_and_accepting_all_writes_what_the_cli_writes() {
        let (store, dir) = store();
        let view = add(&store, evidence("talk", 120_000));
        assert_eq!(file(&dir), None, "learning alone never writes the style");
        assert!(view.suggestions.len() >= 4 && view.versions.is_empty(), "{:?}", titles(&view));
        assert!(view.suggestions.iter().all(|s| !s.update && s.confidence.videos == 1 && s.confidence.of == 1));
        // One video backs a rule as much as the moments it was seen at.
        let level = |title: &str| view.suggestions.iter().find(|s| s.title == title).map(|s| s.confidence.level);
        assert_eq!(level("Restarted sentences"), Some(Level::Medium), "seen at 3 moments");
        assert_eq!(level("Captions"), Some(Level::High), "seen at 10 or more moments");
        let restart = view.suggestions.iter().find(|s| s.title == "Restarted sentences").unwrap();
        assert!(restart.moments.len() == 3 && restart.moments[0].video == "talk.mov", "{:?}", restart.moments);

        let seen: Vec<String> = view.suggestions.iter().map(|s| s.text.clone()).collect();
        let changed = StyleAction::Accept {
            titles: titles(&view),
            seen: seen.iter().map(|t| t.replace("120 ms", "90 ms")).collect(),
        };
        assert!(
            store.act(changed).unwrap_err().to_string().starts_with("STYLE_CHANGED"),
            "only what was shown is accepted"
        );
        let view = store.act(StyleAction::Accept { titles: titles(&view), seen }).unwrap();
        let cli = learning::learn(&[evidence("talk", 120_000).source()]);
        assert_eq!(file(&dir).unwrap(), cli, "accepting every suggestion gives the CLI's EDIT.md byte for byte");
        assert!(view.suggestions.is_empty() && view.versions[0].label.starts_with("Accepted "), "{:?}", view.versions);
        assert!(view.rules.iter().all(|r| r.confidence.is_some() && r.state == RuleState::Backed), "{:?}", view.rules);

        // The same video learned again with a few more milliseconds of pause is no news; a much
        // longer pause is, and only for Pauses.
        let view = add(&store, evidence("talk", 130_000));
        assert!(view.suggestions.is_empty(), "{:?}", titles(&view));
        assert_eq!(view.sources.len(), 1, "learning a video again replaces it");
        let view = add(&store, evidence("talk", 400_000));
        assert_eq!(titles(&view), ["Pauses"]);
        let pauses = &view.suggestions[0];
        assert!(
            pauses.update
                && pauses.changes[0].from.as_deref() == Some("120 ms")
                && pauses.changes[0].to.as_deref() == Some("400 ms"),
            "{:?}",
            pauses.changes
        );
        // The accepted rule is not backed by what learning finds now; the others still are.
        let pauses = view.rules.iter().find(|r| r.title == "Pauses").unwrap();
        assert!(pauses.confidence.is_none() && pauses.state == RuleState::ChangeSuggested, "{pauses:?}");
        let restart = view.rules.iter().find(|r| r.title == "Restarted sentences").unwrap();
        assert!(restart.confidence.is_some() && restart.state == RuleState::Backed, "{restart:?}");
        assert_eq!(file(&dir).unwrap(), cli, "a suggestion changes nothing until accepted");
        // Rejected, the change no longer waits and the style keeps the rule as it was accepted.
        let view = store.act(StyleAction::Reject { title: "Pauses".into() }).unwrap();
        let pauses = view.rules.iter().find(|r| r.title == "Pauses").unwrap();
        assert!(pauses.confidence.is_none() && pauses.state == RuleState::Kept, "{pauses:?}");
        assert_eq!(file(&dir).unwrap(), cli);
        fs::remove_dir_all(dir).unwrap();
    }

    fn template() -> Template {
        let rule = |title: &str, summary: &str, settings: &[(&str, &str)]| nuzky_analysis::style::TemplateRule {
            title: title.into(),
            summary: summary.into(),
            text: format!("{}\n\n{summary}.\n\n", doc::rule_heading(title).unwrap()),
            settings: settings.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect(),
            choices: vec![Choice { name: title.into(), value: summary.into(), number: None }],
        };
        Template {
            name: "reel.mp4".into(),
            duration_us: 30_000_000,
            measured_us: 30_000_000,
            width: 1080,
            height: 1920,
            numbers: Default::default(),
            rules: vec![
                rule("Pauses", "Pauses at most 250 ms", &[("edit_transcript shorten_pauses_us", "250000")]),
                rule("Zoom", "Punches in to 1.20x 8.0 times a minute", &[("Punch in", "1.20x, 8.0 per minute")]),
                rule("Music under the voice", "No music", &[]),
            ],
            unmeasured: Vec::new(),
        }
    }

    #[test]
    fn a_template_adds_its_rules_over_the_same_ones_and_keeps_the_rest() {
        let (store, dir) = store();
        let view = add(&store, evidence("talk", 120_000));
        store.act(StyleAction::Accept { titles: titles(&view), seen: Vec::new() }).unwrap();
        store.act(StyleAction::SetOwn { index: None, text: "Never cut my sign-off.".into(), was: None }).unwrap();
        let leave_out = vec!["Music under the voice".to_owned()];
        let preview = store.adding_template(&template(), &leave_out).unwrap();
        assert_eq!(preview.replaces, ["Pauses"]);
        assert!(preview.text.contains("| Punch in | 1.20x, 8.0 per minute |"), "{}", preview.text);
        assert!(preview.text.contains("| edit_transcript shorten_pauses_us | 250000 |"), "{}", preview.text);
        assert!(preview.text.contains("- Never cut my sign-off.") && preview.text.contains("### Restarted sentences"));
        assert!(!preview.text.contains("## Music under the voice"), "{}", preview.text);
        assert_ne!(file(&dir).unwrap(), preview.text, "a preview writes nothing");

        let stale = store.add_template(&template(), &leave_out, "", Some(preview.version - 1)).unwrap_err();
        assert!(stale.to_string().starts_with("STYLE_CHANGED"), "{stale}");
        let view = store.add_template(&template(), &leave_out, "", Some(preview.version)).unwrap();
        assert_eq!(file(&dir).unwrap(), preview.text);
        assert_eq!(view.versions[0].label, "Learned from reel.mp4");
        let rule = |title: &str| view.rules.iter().find(|r| r.title == title).unwrap();
        assert!(rule("Zoom").state == RuleState::FromTemplate && rule("Zoom").template.as_deref() == Some("reel.mp4"));
        // The creator's own video still finds 120 ms pauses, so learning suggests going back to them.
        assert_eq!(rule("Pauses").state, RuleState::ChangeSuggested);
        assert_eq!(rule("Restarted sentences").state, RuleState::Backed);
        assert!(view.own == ["Never cut my sign-off."]);

        let nothing =
            store.adding_template(&template(), &["Pauses".into(), "Zoom".into(), "Music under the voice".into()]);
        assert!(nothing.unwrap_err().to_string().starts_with("NOTHING_KEPT"));
        // Undo is a version like any other.
        let view = store.act(StyleAction::Restore { index: preview.version }).unwrap();
        assert!(!file(&dir).unwrap().contains("Punch in") && view.versions[0].label.starts_with("Restored: "));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_projects_template_wins_over_the_style_and_says_so() {
        let row = |n: &str, v: &str| (n.to_owned(), v.to_owned());
        let mut from = Defaults {
            rows: vec![row("edit_transcript shorten_pauses_us", "400000"), row("build_captions max_words", "4")],
            template: vec![
                row("edit_transcript shorten_pauses_us", "150000"),
                row("Punch in", "1.25x, 6.0 per minute"),
                row("build_captions max_words", "lots"),
            ],
            ..Defaults::default()
        };
        assert_eq!(from.pause_us(), Some(150_000));
        assert_eq!(from.punch_in(), Some(nuzky_analysis::Punch { per_minute: 6.0, scale: 1.25 }));
        assert_eq!(from.max_words(), Some(4), "a row the template gets wrong falls back to the style");
        let note = from.note(serde_json::json!({}));
        assert_eq!(note["from_template"]["shorten_pauses_us"], 150_000);
        assert_eq!(note["from_template"]["punch_in"]["scale"], 1.25);
        assert_eq!(note["from_style"]["max_words"], 4);
        assert!(note["style_warnings"][0].as_str().unwrap().starts_with("The template's Settings row"), "{note}");
        let mut never = Defaults { template: vec![row("Punch in", "none")], ..Defaults::default() };
        assert_eq!(never.punch_in().map(|p| p.per_minute), Some(0.0));
    }

    #[test]
    fn confidence_counts_videos_and_moments() {
        assert_eq!(Level::of(1, 2), Level::Low);
        assert_eq!(Level::of(1, 3), Level::Medium);
        assert_eq!(Level::of(1, 9), Level::Medium);
        assert_eq!(Level::of(1, 10), Level::High);
        assert_eq!(Level::of(2, 2), Level::Medium);
        assert_eq!(Level::of(3, 3), Level::High);

        let (store, dir) = store();
        add(&store, evidence("one", 120_000));
        add(&store, evidence("two", 130_000));
        let view = add(&store, evidence("three", 140_000));
        let restart = view.suggestions.iter().find(|s| s.title == "Restarted sentences").unwrap();
        let c = restart.confidence;
        assert!((c.level, c.videos, c.of, c.moments) == (Level::High, 3, 3, 9), "{c:?}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejected_and_removed_rules_stay_out_until_learned_again() {
        let (store, dir) = store();
        add(&store, evidence("talk", 120_000));
        let view = store.act(StyleAction::Reject { title: "Pauses".into() }).unwrap();
        assert!(!titles(&view).contains(&"Pauses".to_owned()));
        assert_eq!(file(&dir), None, "rejecting writes no style");
        let view = store.act(StyleAction::Accept { titles: titles(&view), seen: Vec::new() }).unwrap();
        assert!(!file(&dir).unwrap().contains("## Pauses") && view.suggestions.is_empty());
        let view = add(&store, evidence("talk", 400_000));
        assert!(view.suggestions.is_empty(), "a rejected rule is not suggested again: {:?}", titles(&view));

        let view = store.act(StyleAction::Remove { title: "Captions".into() }).unwrap();
        let text = file(&dir).unwrap();
        assert!(!text.contains("## Captions") && !text.contains("build_captions"), "{text}");
        assert!(view.not_learned.iter().any(|n| n.title == "Captions" && n.reason == Frozen::Removed));
        let view = store.act(StyleAction::LearnAgain { title: "Pauses".into() }).unwrap();
        assert_eq!(titles(&view), ["Pauses"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn own_rules_and_hand_edits_outlive_learning() {
        let (store, dir) = store();
        store.act(StyleAction::SetOwn { index: None, text: "Never cut  the product name.".into(), was: None }).unwrap();
        assert!(file(&dir).unwrap().contains("## Your rules\n\nThe creator's own instructions."), "{:?}", file(&dir));
        let view = add(&store, evidence("talk", 120_000));
        let view = store.act(StyleAction::Accept { titles: titles(&view), seen: Vec::new() }).unwrap();
        assert_eq!(view.own, ["Never cut the product name."]);
        let text = file(&dir).unwrap();
        assert!(text.find("## Your rules").unwrap() < text.find("## Settings").unwrap(), "{text}");

        // The creator sets a pause and the silence around cuts by hand: learning leaves those rules alone from then on.
        let padding =
            "| edit_transcript keep_before_word_us | 30000 |\n| edit_transcript keep_after_word_us | 40000 |\n";
        let edited = text.replace("|---|---|\n", &format!("|---|---|\n{padding}")).replace(
            "| edit_transcript shorten_pauses_us | 120000 |",
            "| edit_transcript shorten_pauses_us | 250000 |",
        );
        assert_ne!(edited, text);
        let stale = store.act(StyleAction::SetText { text: edited.clone(), base_version: view.version - 1 });
        assert!(stale.unwrap_err().to_string().starts_with("STYLE_CHANGED"));
        let view = store.act(StyleAction::SetText { text: edited.clone(), base_version: view.version }).unwrap();
        let pauses = view.rules.iter().find(|r| r.title == "Pauses").unwrap();
        assert!(pauses.by_you && pauses.summary.is_empty() && pauses.confidence.is_none(), "{pauses:?}");
        let view = add(&store, evidence("talk", 400_000));
        assert!(view.suggestions.is_empty(), "{:?}", titles(&view));
        assert_eq!(file(&dir).unwrap(), edited);

        // Learning from given files replaces the learned rules and keeps the creator's own, over the
        // version the creator saw only.
        let learned = learning::learned(&[evidence("talk", 120_000).source()]);
        let (preview, shown) = store.replacing(&learned).unwrap();
        assert_eq!(shown, view.version);
        let stale = store.replace(&learned, "Learned from 1 project", Some(view.version - 1));
        assert!(stale.unwrap_err().to_string().starts_with("STYLE_CHANGED"));
        assert_eq!(file(&dir).unwrap(), edited);
        let view = store.replace(&learned, "Learned with nuzky style learn", Some(view.version)).unwrap();
        let text = file(&dir).unwrap();
        assert_eq!(text, preview, "what was shown is what is written");
        assert!(text.contains(padding), "{text}");
        assert!(text.contains("- Never cut the product name.") && text.contains("| 120000 |"), "{text}");
        assert_eq!(view.versions[0].label, "Learned with nuzky style learn");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_change_outside_nuzky_is_a_version_and_any_version_comes_back() {
        let (store, dir) = store();
        let view = add(&store, evidence("talk", 120_000));
        let accepted = store.act(StyleAction::Accept { titles: titles(&view), seen: Vec::new() }).unwrap();
        let learned = file(&dir).unwrap();
        let outside = learned.replace("Cut every earlier attempt", "Cut each earlier attempt");
        assert_ne!(outside, learned);
        fs::write(dir.join("EDIT.md"), outside).unwrap();
        // Edited while Nuzky was closed: the version says when, so a newer change on another computer wins over it.
        let edited_ms = now_ms() - 3_600_000;
        let edited_at = UNIX_EPOCH + std::time::Duration::from_millis(edited_ms);
        File::options().write(true).open(dir.join("EDIT.md")).unwrap().set_modified(edited_at).unwrap();
        let view = store.view().unwrap();
        assert_eq!(view.versions[0].label, "Changed outside Nuzky");
        assert_eq!(store.shared().unwrap().at_ms, edited_ms);
        assert!(view.rules.iter().any(|r| r.title == "Restarted sentences" && r.by_you), "{:?}", view.rules);

        let view = store.act(StyleAction::Restore { index: accepted.version }).unwrap();
        assert_eq!(file(&dir).unwrap(), learned);
        assert!(view.versions[0].label.starts_with("Restored: Accepted"), "{:?}", view.versions[0]);

        let view = store.act(StyleAction::Revert { title: "Pauses".into() }).unwrap();
        assert!(!file(&dir).unwrap().contains("## Pauses"), "before it was accepted, the style had no Pauses");
        assert!(view.not_learned.iter().any(|n| n.title == "Pauses" && n.reason == Frozen::Removed));

        // A write that stopped after its version is finished by the next change...
        let after = file(&dir).unwrap();
        fs::write(dir.join("EDIT.md"), &learned).unwrap();
        fs::write(dir.join("style/writing"), view.version.to_string()).unwrap();
        let view = store.view().unwrap();
        assert_eq!(file(&dir).unwrap(), after);
        assert!(!dir.join("style/writing").exists() && view.versions[0].label == "Removed Pauses");
        // ...while the same text put back by hand is the creator's change.
        fs::write(dir.join("EDIT.md"), &learned).unwrap();
        let view = store.view().unwrap();
        assert_eq!((view.versions[0].label.as_str(), file(&dir).unwrap()), ("Changed outside Nuzky", learned.clone()));
        store.act(StyleAction::Restore { index: view.versions[1].index }).unwrap();
        assert_eq!(file(&dir).unwrap(), after);

        // The style before any change comes back too, and what was learned stays.
        let view = store.act(StyleAction::Restore { index: 0 }).unwrap();
        assert_eq!(file(&dir), None);
        assert!(
            !view.sources.is_empty()
                && !view.suggestions.is_empty()
                && view.versions[0].label == "Restored: No style yet"
        );
        store.act(StyleAction::Restore { index: view.versions[1].index }).unwrap();
        assert_eq!(file(&dir).unwrap(), after);

        // A version cut short by a full disk does not swallow the next one.
        let mut versions = fs::OpenOptions::new().append(true).open(dir.join("style/versions.jsonl")).unwrap();
        versions.write_all(b"{\"index\":99,\"lab").unwrap();
        drop(versions);
        store.act(StyleAction::SetOwn { index: None, text: "Keep it short.".into(), was: None }).unwrap();
        let view = store.view().unwrap();
        assert_eq!(view.versions[0].label, "Added your rule");
        assert_eq!(view.own, ["Keep it short."]);
        let moved = store.act(StyleAction::SetOwn { index: Some(0), text: String::new(), was: Some("Gone.".into()) });
        assert!(
            moved.unwrap_err().to_string().starts_with("STYLE_CHANGED"),
            "a rule that moved is never removed instead"
        );
        store
            .act(StyleAction::SetOwn { index: Some(0), text: String::new(), was: Some("Keep it short.".into()) })
            .unwrap();

        let view = store.act(StyleAction::Reset).unwrap();
        assert_eq!(file(&dir), None);
        assert!(view.sources.is_empty() && view.suggestions.is_empty() && view.own.is_empty());
        let view = store.act(StyleAction::Restore { index: view.versions[1].index }).unwrap();
        assert_eq!(file(&dir).unwrap(), after, "back to default can be undone");
        assert!(view.versions.len() >= 6);
        fs::remove_dir_all(dir).unwrap();
    }

    /// A 30 s talk of six four-word sentences on one clip, its words stored.
    fn talk() -> (PathBuf, Host) {
        use nuzky_engine::edit::EditCmd;
        use nuzky_engine::model::Asset;
        use nuzky_session::transcripts::VERSION;
        let dir = std::env::temp_dir().join(format!("nuzky-style-talk-{}", nuzky_engine::edit::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("talk.mp4");
        fs::write(&path, "talk").unwrap();
        let asset = Asset {
            id: "talk".into(),
            name: "talk.mp4".into(),
            path: path.to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 30_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        };
        let words = (0..6)
            .flat_map(|s: i64| {
                (0..4).map(move |w: i64| Word {
                    start_us: 1_000_000 + s * 5_000_000 + w * 500_000,
                    end_us: 1_400_000 + s * 5_000_000 + w * 500_000,
                    text: format!("w{s}{w}{}", if w == 3 { "." } else { "" }),
                    probability: 0.9,
                })
            })
            .collect();
        let mut project = Project::new("Talk");
        project.apply(EditCmd::AddAssets { assets: vec![asset.clone()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "talk".into(), start_us: None, track_id: None }).unwrap();
        let file = dir.join("talk.nuzky");
        fs::write(&file, serde_json::to_vec(&project).unwrap()).unwrap();
        let transcripts = TranscriptStore::at(dir.join("transcripts")).unwrap();
        let record = Record {
            version: VERSION,
            fingerprint: transcripts.fingerprint(&asset).unwrap(),
            duration_us: asset.duration_us,
            model: "fixture".into(),
            language: "en".into(),
            words,
            segments: vec![],
            alignment: None,
        };
        transcripts.put(&asset, &record).unwrap();
        let session = nuzky_session::ProjectSession::open(&file, nuzky_session::Mode::Write, None).unwrap();
        (dir.clone(), Host { session, jobs: Default::default(), transcripts, cache_dir: dir.join("cache") })
    }

    /// Cuts a sentence, with `before` sentences before it already cut; each cut takes 2 s.
    fn cut(sentence: i64, before: i64) -> Vec<nuzky_engine::edit::EditCmd> {
        let start = 900_000 + sentence * 5_000_000 - before * 2_000_000;
        vec![serde_json::from_value(serde_json::json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": start, "endUs": start + 2_000_000}]})).unwrap()]
    }

    /// Cuts the silence between the first two sentences, 3 s to 5.9 s.
    fn cut_silence() -> Vec<nuzky_engine::edit::EditCmd> {
        vec![
            serde_json::from_value(serde_json::json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": 3_000_000, "endUs": 5_900_000}]}))
                .unwrap(),
        ]
    }

    /// Which of the six sentences the evidence says were kept.
    fn kept(evidence: &Evidence) -> Vec<bool> {
        let places = evidence.places.as_ref().unwrap();
        (0..6).map(|s| places[s * 4..s * 4 + 4].iter().all(Option::is_some)).collect()
    }

    #[test]
    fn the_ai_never_learns_its_own_cut_and_the_creators_edits_teach() {
        let (dir, host) = talk();
        let learn = |edited| {
            let state = host.session.state().unwrap();
            let moment = moment(&host.session, state.project, state.open_run.is_some(), edited).unwrap();
            moment.and_then(|m| m.lesson(&host.transcripts).unwrap())
        };
        assert!(learn(false).is_none(), "a project that plays everything recorded teaches nothing");
        // Silence cut between two sentences: every word stays, and that is a cut too.
        host.session.edit(cut_silence(), None, Default::default()).unwrap();
        let taught = learn(false).unwrap();
        assert!(taught.places.as_ref().unwrap().iter().all(Option::is_some) && taught.alignment.pieces.len() == 2);
        host.session.undo().unwrap();
        host.session.edit(cut(5, 0), None, Default::default()).unwrap();
        assert!(learn(true).is_none(), "edits teach only after an AI cut");
        assert_eq!(kept(&learn(false).unwrap()), [true, true, true, true, true, false], "an export does");

        let run = host.session.begin_run("Rough cut".into()).unwrap().run_id;
        host.session.apply_edits(&run, "cut", cut(1, 0), Default::default()).unwrap();
        assert!(learn(true).is_none() && learn(false).is_none(), "nothing while the AI edits");
        host.session.end_run(&run, nuzky_session::EndAction::Keep).unwrap();
        assert!(learn(true).is_none() && learn(false).is_none(), "nor from the AI's cut as it left it");

        host.session.edit(cut(3, 1), None, Default::default()).unwrap();
        let taught = learn(true).unwrap();
        assert_eq!(kept(&taught), [true, false, true, false, true, false]);
        assert_eq!(taught.alignment.pieces.len(), 4, "three cuts and the silence after the last");
        assert_eq!(taught.kind, EvidenceKind::Project);
        assert!(taught.alignment.cut_pauses.iter().all(|p| p.end_us - p.start_us >= 80_000));
        host.session.undo().unwrap();
        assert!(learn(true).is_none(), "undoing the edit is the AI's cut again");
        host.session.undo_run(&run).unwrap();
        assert!(learn(true).is_none(), "undoing the AI's run teaches nothing");
        assert_eq!(
            kept(&learn(false).unwrap()),
            [true, true, true, true, true, false],
            "exporting the creator's own cut does"
        );
        drop(host);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn turning_off_learning_from_edits_stops_every_automatic_lesson() {
        let (dir, host) = talk();
        host.session.edit(cut_silence(), None, Default::default()).unwrap();
        let store = Store::at(dir.join("style-home"));
        let learns = || {
            let state = host.session.state().unwrap();
            moment_for(&store, &host.session, state.project, false, false).unwrap().is_some()
        };
        assert!(learns(), "an install without the setting learns as before");
        // Turned off while the export that took the moment still runs: what it would teach is not kept.
        let state = host.session.state().unwrap();
        let taken = moment_for(&store, &host.session, state.project, false, false).unwrap().unwrap();
        store.save_settings(&StyleSettings { learn_from_edits: false }).unwrap();
        assert!(taken.lesson(&host.transcripts).unwrap().is_none(), "a lesson after it was turned off");
        assert!(!store.settings().learn_from_edits);
        assert!(!learns(), "nothing from an export once it is off");
        store.save_settings(&StyleSettings::default()).unwrap();
        assert!(learns());
        drop(host);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_tour_sample_stops_learning_only_while_it_is_on_the_timeline() {
        use nuzky_engine::edit::EditCmd;
        let (dir, host) = talk();
        host.session.edit(cut_silence(), None, Default::default()).unwrap();
        let learns = || {
            let state = host.session.state().unwrap();
            moment(&host.session, state.project, false, false).unwrap().is_some()
        };
        assert!(learns());
        // The creator brings the tour's sample video into their own project, then deletes its clip again.
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sample/spotlight-effect.mp4");
        let sample = Asset {
            id: "sample".into(),
            name: "The spotlight effect.mp4".into(),
            path: dunce::canonicalize(file).unwrap().to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 61_366_667,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: Some(crate::sample::manifest().credit.clone()),
            part: None,
        };
        assert!(crate::sample::is_sample(&sample));
        let add = EditCmd::AddClip { asset_id: "sample".into(), start_us: None, track_id: None };
        host.session.edit(vec![EditCmd::AddAssets { assets: vec![sample] }, add], None, Default::default()).unwrap();
        assert!(!learns(), "nothing from a cut of the sample");
        let project = host.session.state().unwrap().project;
        let clip_ids = (project.tracks.iter().flat_map(|t| &t.clips))
            .filter(|c| matches!(&c.content, ClipContent::Media { asset_id, .. } if asset_id == "sample"))
            .map(|c| c.id.clone())
            .collect();
        host.session.edit(vec![EditCmd::DeleteClips { clip_ids }], None, Default::default()).unwrap();
        assert!(host.session.state().unwrap().project.asset("sample").is_some());
        assert!(learns(), "the sample left only among the media stops nothing");
        drop(host);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn speech_the_creator_speeds_up_teaches_its_speed_and_shorter_pauses_alone_do_not() {
        let (dir, host) = talk();
        // Every sentence's first word loses 150 ms with the silence before it, and the last sentence goes.
        let ranges: Vec<_> = (0..5)
            .map(|s| serde_json::json!({"startUs": 900_000 + s * 5_000_000, "endUs": 1_150_000 + s * 5_000_000}))
            .chain([serde_json::json!({"startUs": 25_900_000, "endUs": 27_900_000})])
            .collect();
        let trim = serde_json::from_value(serde_json::json!({"type": "rippleDeleteRanges", "ranges": ranges})).unwrap();
        host.session.edit(vec![trim], None, Default::default()).unwrap();
        let path = dir.join("talk.nuzky");
        let pace = |speed: Option<f64>| {
            if let Some(speed) = speed {
                let clips = host.session.state().unwrap().project.tracks[0].clips.clone();
                let edits = clips
                    .iter()
                    .map(|c| {
                        serde_json::from_value(
                            serde_json::json!({"type": "updateClip", "clipId": c.id, "speed": speed}),
                        )
                        .unwrap()
                    })
                    .collect();
                host.session.edit(edits, None, Default::default()).unwrap();
            }
            let evidence =
                project_evidence(&host.session.state().unwrap().project, &path, &host.transcripts).unwrap().unwrap();
            learning::learned(&[evidence.source()]).rules.into_iter().find(|r| r.title == "Pace")
        };
        assert!(pace(None).is_none(), "words cut into at the edges and a dropped sentence play as recorded");
        let rule = pace(Some(1.2)).expect("sped up speech is a rule");
        assert_eq!(rule.summary, "Play speech at 1.20x");
        assert_eq!(rule.settings, [("Speech speed".to_owned(), "1.20".to_owned())]);
        assert!(rule.text.contains("5 of 5 sentences the cut kept whole play faster"), "{}", rule.text);
        let slightly = pace(Some(1.1)).unwrap();
        assert_eq!(slightly.summary, "Play speech at 1.10x");
        let more = pace(Some(1.25)).unwrap();
        assert!(!learning::Rule::same(&slightly.choices, &more.choices), "1.10x and 1.25x are different choices");
        assert!(learning::Rule::same(&rule.choices, &more.choices), "1.20x and 1.25x are the same");
        drop(host);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_project_shows_its_captions_zoom_and_corrected_words() {
        let (dir, host) = talk();
        host.session.edit(cut(2, 0), None, Default::default()).unwrap();
        let mut project = host.session.state().unwrap().project;
        let main = &mut project.tracks[0].clips;
        if let ClipContent::Media { transform, .. } = &mut main[1].content {
            transform.scale = 1.25;
        }
        project.word_corrections = (0..3)
            .map(|w| nuzky_engine::model::WordCorrection {
                asset_id: "talk".into(),
                source_start_us: 1_000_000 + w * 500_000,
                original: format!("w0{w}"),
                text: "Nuzky".into(),
            })
            .collect();
        let mut captions = nuzky_engine::model::Track {
            id: "captions".into(),
            kind: nuzky_engine::model::TrackKind::Text,
            name: nuzky_engine::model::CAPTIONS_TRACK.into(),
            muted: false,
            hidden: false,
            keep_in_place: false,
            clips: Vec::new(),
            translation: None,
        };
        // The creator's look on three captions half again as large, two of them by keyframes, on a canvas half a
        // Reel's size; Reel on one.
        let mine = serde_json::json!({"fontSize": 40.0, "color": "#ffe14d", "bold": true, "fontWeight": 300, "strokeWidth": 2.5,
            "strokeColor": "#000000", "background": "#000000b3", "highlight": "#4ade80",
            "keywords": {"color": "#ff4d4d", "pick": "last"}, "letterCase": "upper"});
        (project.canvas.width, project.canvas.height) = (540, 960);
        for i in 0..4 {
            let mut clip = project.tracks[0].clips[0].clone();
            clip.id = format!("caption{i}");
            (clip.start_us, clip.duration_us) = (1_000_000 + i * 500_000, 500_000);
            let (style, scale) = if i == 1 {
                (serde_json::to_value(crate::params::reel_style()).unwrap(), 1.0)
            } else {
                (mine.clone(), 1.5)
            };
            let mut transform = nuzky_engine::model::Transform { y: 0.15, scale, ..Default::default() };
            if i >= 2 {
                let at = |t_us| nuzky_engine::model::Keyframe { t_us, transform, ease: Default::default() };
                clip.keyframes = vec![at(0), at(500_000)];
                transform.scale = 1.0;
            }
            clip.content = serde_json::from_value(
                serde_json::json!({"type": "text", "text": "two words", "style": style, "transform": transform}),
            )
            .unwrap();
            captions.clips.push(clip);
        }
        project.tracks.push(captions);
        let path = dir.join("talk.nuzky");
        project.tracks.last_mut().unwrap().hidden = true;
        let hidden = project_evidence(&project, &path, &host.transcripts).unwrap().unwrap();
        assert!(
            hidden.picture.captions.is_empty() && hidden.picture.caption_band.is_none(),
            "hidden captions are not exported"
        );
        project.tracks.last_mut().unwrap().hidden = false;
        let evidence = project_evidence(&project, &path, &host.transcripts).unwrap().unwrap();
        let picture = &evidence.picture;
        assert_eq!(
            (picture.captions.len(), picture.captions[0].words, picture.caption_band),
            (4, 2, Some((0.65, 0.65)))
        );
        let zoom = picture.zooms[0];
        assert!(zoom.at_cut && zoom.from == 1.0 && zoom.to == 1.25, "{zoom:?}");
        assert!(picture.framing.iter().any(|f| f.scale == 1.25) && picture.framing.iter().any(|f| f.scale == 1.0));
        let times: Vec<i64> = evidence.corrections.iter().map(|c| c.time_us).collect();
        assert_eq!(times, [1_000_000, 1_500_000, 2_000_000]);
        let style = learning::learn(&[evidence.source()]);
        assert!(style.contains("## Spelling") && style.contains("| w00 | Nuzky | 1 |"), "{style}");
        let rules = learning::learned(&[evidence.source()]).rules;
        let rule = rules.iter().find(|r| r.title == "Spelling").unwrap();
        assert_eq!(rule.summary, r#"Write "w00" as "Nuzky", "w01" as "Nuzky", "w02" as "Nuzky""#);
        let before = r#"{"summary":"","choices":[{"name":"Corrections","value":"\"w00\" as \"Nuzky\", \"w01\" as \"Nuzky\", \"w02\" as \"Nuzky\""}]}"#;
        let before: Accepted = serde_json::from_str(before).unwrap();
        assert!(
            Rule::same(&before.choices, &rule.choices),
            "Spelling accepted as one list is the same rule: {before:?}"
        );
        // The look most captions have, as build_captions takes it: sizes for a frame 1080 pixels across.
        let captions = rules.iter().find(|r| r.title == "Captions").unwrap();
        let row = &captions.settings.iter().find(|(name, _)| name == "build_captions style").unwrap().1;
        assert_eq!(serde_json::from_str::<serde_json::Value>(row).unwrap()["fontWeight"], 300);
        let learned: nuzky_engine::model::TextStyle = serde_json::from_str(row).unwrap();
        let expected = nuzky_engine::model::TextStyle {
            font_size: 120.0,
            stroke_width: 7.5,
            ..serde_json::from_value(mine).unwrap()
        };
        assert_eq!(learned, expected, "{row}");
        assert!(
            captions.text.contains("light in capitals, 120 pixels, #ffe14d with a #000000 outline 7.5 pixels"),
            "{}",
            captions.text
        );
        let before: learning::CaptionLook =
            serde_json::from_str(r##"{"font":null,"size":95.0,"color":"#ffffff","bold":false,"outline":null}"##)
                .unwrap();
        assert!(before.weight.is_none());
        assert!(before.background.is_none() && before.keywords.is_none(), "evidence from before still reads");
        drop(host);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_shot_held_at_its_framing_is_one_moment() {
        let (dir, host) = talk();
        // The last sentence cut: one shot of 26 s at scale 1 that plays speech, and a silent tail.
        host.session.edit(cut(5, 0), None, Default::default()).unwrap();
        let project = host.session.state().unwrap().project;
        let evidence = project_evidence(&project, &dir.join("talk.nuzky"), &host.transcripts).unwrap().unwrap();
        assert!(evidence.picture.zooms.is_empty() && evidence.picture.framing.len() > 40, "{:?}", evidence.picture);
        let (store, store_dir) = store();
        let view = add(&store, evidence);
        let zoom = view.suggestions.iter().find(|s| s.title == "Zoom").unwrap();
        let c = zoom.confidence;
        assert!((c.level, c.moments) == (Level::Low, 1), "{c:?}");
        assert!(
            zoom.text.contains("framed at scale 1.00")
                && zoom.text.lines().filter(|l| l.starts_with("- ") && l.contains(" scale 1.00, ")).count() >= 3,
            "the style still shows the framing on its samples: {}",
            zoom.text
        );
        drop(host);
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(store_dir).unwrap();
    }

    #[test]
    fn an_edit_md_from_before_keeps_the_creators_own_text() {
        let (store, dir) = store();
        let cli = learning::learn(&[evidence("talk", 120_000).source()]);
        let mine = cli
            .replacen("| Recording | Language", "Always keep my intro.\n\n| Recording | Language", 1)
            .replace("## Pauses\n", "## My brand\n\nSay Nuzky, never Nůžky.\n\n## Pauses\n");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("EDIT.md"), &mine).unwrap();
        let view = add(&store, evidence("talk", 400_000));
        assert_eq!(view.versions[0].label, "Found EDIT.md");
        assert!(view.suggestions.iter().all(|s| s.update), "{:?}", titles(&view));
        store.act(StyleAction::Accept { titles: titles(&view), seen: Vec::new() }).unwrap();
        let text = file(&dir).unwrap();
        assert!(
            text.contains("Always keep my intro.") && text.contains("## My brand\n\nSay Nuzky, never Nůžky.\n\n"),
            "{text}"
        );
        assert!(text.contains("| edit_transcript shorten_pauses_us | 400000 |"), "{text}");
        store.act(StyleAction::Remove { title: "Cuts".into() }).unwrap();
        assert!(file(&dir).unwrap().contains("## My brand\n\nSay Nuzky"), "{}", file(&dir).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_video_learned_again_is_the_newest_and_the_newest_12_stay() {
        let (store, dir) = store();
        for i in 0..12 {
            store.keep_evidence(evidence(&format!("take{i}"), 120_000)).unwrap();
        }
        store.keep_evidence(evidence("take0", 130_000)).unwrap();
        store.keep_evidence(evidence("take12", 120_000)).unwrap();
        let titles: Vec<String> = store.view().unwrap().sources.iter().map(|s| s.title.clone()).collect();
        assert_eq!(titles.len(), 12);
        assert_eq!(titles[..2], ["take12.mov and reel.mp4", "take0.mov and reel.mp4"]);
        assert!(!titles.contains(&"take1.mov and reel.mp4".to_owned()), "the one learned longest ago goes: {titles:?}");
        fs::remove_dir_all(dir).unwrap();
    }
}
