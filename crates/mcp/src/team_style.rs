//! Whose style a video is edited by, and the style of a team. A video of a team the account is in goes by, in this order,
//! what the user asks for, the team's rules and values, the project's template, the creator's own style where the team says
//! nothing, and Nuzky's defaults. Any other video goes by the creator's own style as it always has.
//!
//! People change the team's style themselves, one rule or value at a time. An agent only proposes a change: it waits in
//! `proposals.json` beside the team's library, also while the app is not running, until a person confirms or refuses it in
//! the app (`confirm`, `refuse`), which no tool can do.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::style::doc::{ForAgent, Label, Topic};
use nuzky_engine::Project;
use nuzky_session::hash::{FNV_OFFSET, hash_bytes};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::style::{Defaults, MAX_OWN_RULE, Store, StyleAction, VALUES, similar};
use crate::team_library::{self, Action, Item, Kind, Library, Team, meta_text};

/// A learned rule of someone's own style is longer than one a person types.
const MAX_RULE: usize = 8_000;
const MAX_HEADING: usize = 120;
const MAX_PROPOSALS: usize = 100;
const CHANGED: &str = "STYLE_CHANGED: the team's style changed meanwhile. Look at it as it is now.";

// ---------- Whose ----------

/// Whose style and library a video goes by.
#[derive(Clone, Debug, PartialEq)]
pub enum Whose {
    /// The creator's own, as in every personal video and in one of a team the account is not in.
    Personal,
    Team(Team),
}

/// What an agent follows, in the order it wins.
pub struct InForce {
    pub team: Option<TeamRules>,
    pub own: Option<ForAgent>,
}

pub struct TeamRules {
    pub team: String,
    /// None while the team has no rules.
    pub text: Option<String>,
}

impl Whose {
    pub fn of(project: &Project) -> Self {
        team_library::of(project).map_or(Self::Personal, Self::Team)
    }

    /// As `of`, for the project file at `path`, without checking or opening it.
    pub fn in_file(path: &Path) -> Self {
        #[derive(Deserialize)]
        struct Marked {
            #[serde(default)]
            team: Option<nuzky_engine::model::ProjectTeam>,
        }
        let read = std::fs::File::open(path).ok();
        let read = read.and_then(|file| serde_json::from_reader::<_, Marked>(std::io::BufReader::new(file)).ok());
        let team = read.and_then(|marked| marked.team).and_then(|team| team_library::team(&team.id).ok()?);
        team.map_or(Self::Personal, Self::Team)
    }

    pub fn team(&self) -> Option<&Team> {
        match self {
            Self::Personal => None,
            Self::Team(team) => Some(team),
        }
    }

    pub fn style(&self) -> InForce {
        let team = self.team().map(|team| TeamRules { team: team.name.clone(), text: text_of(team) });
        InForce { team, own: Store::personal().for_agent() }
    }

    /// The style as one text, for `nuzky://style`: none while there is no rule.
    pub fn text(&self) -> Option<String> {
        let own = std::fs::read_to_string(nuzky_analysis::style::personal_path()).ok();
        let own = own.filter(|text| !text.trim().is_empty());
        let Some(team) = self.team() else { return own };
        let team = text_of(team).map(|text| format!("# The style of the team {}\n\n{text}", team.name));
        let own = own.map(|text| format!("# The creator's own style, only where the team says nothing\n\n{text}"));
        let parts: Vec<String> = team.into_iter().chain(own).collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    /// Another one whenever what an agent should follow changed. It starts with whose it is.
    pub fn fingerprint(&self) -> String {
        let mut hash = FNV_OFFSET;
        hash_bytes(&mut hash, self.text().unwrap_or_default().as_bytes());
        format!("{}{hash:016x}", self.owner())
    }

    /// Whether `fingerprint` is of a style of the same team, or also of the creator's own.
    pub fn owns(&self, fingerprint: &str) -> bool {
        fingerprint.starts_with(&self.owner())
    }

    fn owner(&self) -> String {
        let mut hash = FNV_OFFSET;
        hash_bytes(&mut hash, self.team().map_or("", |team| &team.id).as_bytes());
        format!("{hash:016x}")
    }
}

/// The team's rules and values to read. A library that cannot be read leaves the agent without them, and says so.
fn text_of(team: &Team) -> Option<String> {
    match team_library::edit_md(&team.id) {
        Ok(text) => text,
        Err(error) => {
            log::warn!("Reading the team's style failed: {error:#}");
            Some("The team's rules could not be read. Tell the user before you edit.".to_owned())
        }
    }
}

// ---------- The style, for people ----------

/// A rule of the team's style.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamRule {
    pub id: String,
    pub heading: String,
    pub text: String,
    /// Who last changed it; empty until the account has it.
    pub author: String,
    pub updated_at: String,
}

/// A row of Settings, which Nuzky's tools apply by themselves.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamValue {
    pub id: String,
    pub name: String,
    pub value: String,
    pub author: String,
    pub updated_at: String,
}

/// The team's style as the app shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct TeamStyle {
    pub rules: Vec<TeamRule>,
    pub values: Vec<TeamValue>,
    /// Both as one text to read, none while there is no rule.
    pub text: Option<String>,
    /// What agents propose and nobody has decided yet, oldest first.
    pub proposals: Vec<Waiting>,
}

pub fn view(team: &str) -> Result<TeamStyle> {
    let items = team_library::library(team)?.seen();
    let rule = |item: Item| TeamRule {
        text: meta_text(&item, "text").to_owned(),
        id: item.id,
        heading: item.name,
        author: item.author,
        updated_at: item.updated_at,
    };
    let value = |item: Item| TeamValue {
        value: meta_text(&item, "value").to_owned(),
        id: item.id,
        name: item.name,
        author: item.author,
        updated_at: item.updated_at,
    };
    Ok(TeamStyle {
        rules: team_library::rules_of(&items).into_iter().map(rule).collect(),
        values: team_library::settings_of(&items).into_iter().map(value).collect(),
        text: team_library::edit_md(team)?,
        proposals: waiting(team, &items)?,
    })
}

/// Adds a rule after the others.
pub fn add_rule(team: &str, heading: &str, text: &str) -> Result<TeamStyle> {
    let said = said(Kind::Rule, heading, text)?;
    change(team, |library| put(library, None, Kind::Rule, &said))
}

/// Changes the rule `id`, which said `was` when the person began to change it.
pub fn change_rule(team: &str, id: &str, was: &str, heading: &str, text: &str) -> Result<TeamStyle> {
    let said = said(Kind::Rule, heading, text)?;
    change(team, |library| {
        let now = live(library, id)?;
        ensure!(now.kind == Kind::Rule && meta_text(&now, "text") == was, CHANGED);
        put(library, Some(id), Kind::Rule, &said)
    })
}

/// Moves the rule `id` right after the rule `after`, or first.
pub fn move_rule(team: &str, id: &str, after: Option<&str>) -> Result<TeamStyle> {
    change(team, |library| {
        let mut rules = team_library::rules_of(&library.seen());
        let at = rules.iter().position(|rule| rule.id == id).context(CHANGED)?;
        let moved = rules.remove(at);
        let to = match after {
            Some(after) => rules.iter().position(|rule| rule.id == after).context(CHANGED)? + 1,
            None => 0,
        };
        let order = |rule: &Item| rule.meta.get("order").and_then(Value::as_f64);
        let before = to.checked_sub(1).map(|at| order(&rules[at]));
        let next = rules.get(to).map(order);
        // Only the moved rule changes, so one a colleague changes meanwhile stays theirs.
        let between = match (before, next) {
            (Some(Some(before)), Some(Some(next))) => {
                Some((before + next) / 2.0).filter(|at| *at > before && *at < next)
            }
            (Some(Some(before)), None) => Some(before + 1.0),
            (None, Some(Some(next))) => Some(next - 1.0),
            (None, None) => Some(1.0),
            _ => None,
        };
        if let Some(order) = between {
            return place(library, &moved, order);
        }
        rules.insert(to, moved);
        for (at, rule) in rules.iter().enumerate() {
            place(library, rule, at as f64 + 1.0)?;
        }
        Ok(())
    })
}

/// Puts the rule or value `id` into the team's trash, from where it can come back (`team_library::restore`).
pub fn delete(team: &str, id: &str) -> Result<TeamStyle> {
    change(team, |library| {
        let item = live(library, id)?;
        ensure!(matches!(item.kind, Kind::Rule | Kind::Setting), "INVALID_ARGUMENTS: {id:?} is no rule");
        remove(library, &item)
    })
}

/// Sets a row of Settings, or removes it with an empty `value`. The look of captions is one of the team's caption styles
/// by name.
pub fn set_value(team: &str, name: &str, value: &str) -> Result<TeamStyle> {
    let (name, value) = (name.trim(), value.trim());
    let row = |library: &Library| team_library::settings_of(&library.seen()).into_iter().find(|item| item.name == name);
    if value.is_empty() {
        return change(team, |library| match row(library) {
            Some(item) => remove(library, &item),
            None => Ok(()),
        });
    }
    check_value(team, name, value)?;
    let said = Said { name: name.to_owned(), text: value.to_owned() };
    change(team, |library| {
        let there = row(library).map(|item| item.id);
        put(library, there.as_deref(), Kind::Setting, &said)
    })
}

/// One rule or value of the person's own style, exactly as it would go to the team.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "OwnStyleRule"))]
#[serde(rename_all = "camelCase")]
pub struct OwnRule {
    /// `rule` or `setting`.
    #[cfg_attr(feature = "ts", ts(type = r#""rule" | "setting""#))]
    pub kind: Kind,
    pub name: String,
    pub text: String,
}

/// What of the person's own style can go to a team, for them to look at first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OwnStyle {
    pub rules: Vec<OwnRule>,
    /// How many of their rules stay out, since they name a recording.
    pub left_out: usize,
}

/// The rules and values of the person's EDIT.md, without the recordings, quotes and videos they were learned from.
/// Nothing leaves until `share_own`.
pub fn own_to_share() -> Result<OwnStyle> {
    let own = Store::personal().shareable()?;
    let of = |kind: Kind| move |(name, text): (String, String)| OwnRule { kind, name, text };
    let rules = own.rules.into_iter().filter(|(_, text)| text.chars().count() <= MAX_RULE).map(of(Kind::Rule));
    Ok(OwnStyle { rules: rules.chain(own.values.into_iter().map(of(Kind::Setting))).collect(), left_out: own.left_out })
}

/// Gives the team those of `own_to_share` the person chose, word for word. A value takes the place of the team's; a rule
/// the team has already is not added again.
pub fn share_own(team: &str, chosen: &[OwnRule]) -> Result<TeamStyle> {
    let offered = own_to_share()?.rules;
    ensure!(
        chosen.iter().all(|rule| offered.contains(rule)),
        "STYLE_CHANGED: your style changed meanwhile. Look again at what would go to the team."
    );
    change(team, |library| {
        for rule in chosen {
            let there = library.seen().into_iter().find(|item| {
                item.deleted_at.is_none()
                    && item.kind == rule.kind
                    && item.name == rule.name
                    && (rule.kind == Kind::Setting || meta_text(item, "text") == rule.text)
            });
            if rule.kind == Kind::Rule && there.is_some() {
                continue;
            }
            let said = Said { name: rule.name.clone(), text: rule.text.clone() };
            put(library, there.map(|item| item.id).as_deref(), rule.kind, &said)?;
        }
        Ok(())
    })
}

// ---------- Proposals ----------

/// A rule or value in words: its heading and text, or its row and value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStyleText"))]
pub struct Said {
    pub name: String,
    pub text: String,
}

/// One rule or value a proposal adds (no `before`), changes, or removes (no `after`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStyleChange"))]
#[serde(rename_all = "camelCase")]
pub struct ProposedChange {
    #[cfg_attr(feature = "ts", ts(type = r#""rule" | "setting""#))]
    pub kind: Kind,
    pub item_id: Option<String>,
    /// The item's revision the agent read, 0 for one the account does not have.
    pub revision: u64,
    pub before: Option<Said>,
    pub after: Option<Said>,
}

/// What an agent proposes to change in the team's style, as one step for a person to decide.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStyleProposal"))]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    /// The account it was made under; under another one it neither shows nor applies.
    pub subject: Option<String>,
    pub team: String,
    /// The video the agent worked on, which stays on this device.
    pub project: String,
    pub at: String,
    pub changes: Vec<ProposedChange>,
}

/// A proposal nobody has decided yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStyleWaiting"))]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub proposal: Proposal,
    /// The team's style changed since where the proposal changes it, so it can only be refused.
    pub outdated: bool,
}

/// What changes whenever the style of a team the account is in changes, or what is proposed for it.
pub fn files() -> Vec<std::path::PathBuf> {
    let teams = team_library::teams().unwrap_or_default();
    let folders = teams.iter().filter_map(|team| team_library::folder(&team.id).ok());
    folders.flat_map(|folder| [folder.join("library.json"), folder.join("proposals.json")]).collect()
}

fn proposals_path(team: &str) -> Result<std::path::PathBuf> {
    Ok(team_library::folder(team)?.join("proposals.json"))
}

fn proposals(team: &str) -> Result<Vec<Proposal>> {
    nuzky_session::read_settings(&proposals_path(team)?, "The proposed changes of the team's style")
}

fn write_proposals(team: &str, proposals: &[Proposal]) -> Result<()> {
    std::fs::create_dir_all(team_library::folder(team)?).context(UNWRITABLE)?;
    nuzky_session::write_json_atomic(&proposals_path(team)?, &proposals).context(UNWRITABLE)
}

const UNWRITABLE: &str =
    "TEAM_UNWRITABLE: Nuzky couldn't save the change of the team's style. Check that the disk has free space.";

fn waiting(team: &str, items: &[Item]) -> Result<Vec<Waiting>> {
    let subject = team_library::subject()?;
    let mine = proposals(team)?.into_iter().filter(|proposal| proposal.subject == subject);
    Ok(mine
        .map(|proposal| Waiting { outdated: !proposal.changes.iter().all(|change| stands(change, items)), proposal })
        .collect())
}

fn said_by(item: &Item) -> Said {
    let text = meta_text(item, if item.kind == Kind::Rule { "text" } else { "value" }).to_owned();
    Said { name: item.name.clone(), text }
}

/// Whether the team's style still says where `change` applies what the agent read. The words decide: an item's revision
/// also grows when it first reaches the account or only moves.
fn stands(change: &ProposedChange, items: &[Item]) -> bool {
    let live = |item: &&Item| item.deleted_at.is_none() && item.kind == change.kind;
    match (&change.item_id, &change.after) {
        (Some(id), _) => {
            let now = items.iter().filter(live).find(|item| item.id == *id);
            now.map(said_by) == change.before
        }
        (None, Some(after)) => !items.iter().filter(live).map(said_by).any(|now| match change.kind {
            Kind::Setting => now.name == after.name,
            _ => now == *after,
        }),
        (None, None) => false,
    }
}

/// Keeps `changes` for a person to decide. The same ones proposed again are the proposal that waits already.
fn propose(team: &Team, project: &str, changes: Vec<ProposedChange>) -> Result<Proposal> {
    ensure!(!changes.is_empty(), "INVALID_ARGUMENTS: the team's style already says that");
    let _lock = team_library::lock()?;
    let subject = team_library::subject()?;
    ensure!(team_library::team(&team.id)?.is_some(), "NOT_IN_TEAM: this account isn't in that team");
    let mut all = proposals(&team.id)?;
    // Asked for again, it comes up again where the agent works now rather than waiting unseen since the first time.
    if let Some(at) = all.iter().position(|there| there.subject == subject && there.changes == changes) {
        let mut again = all.remove(at);
        again.project = project.to_owned();
        again.at = jiff::Timestamp::now().to_string();
        all.push(again.clone());
        write_proposals(&team.id, &all)?;
        return Ok(again);
    }
    ensure!(
        all.len() < MAX_PROPOSALS,
        "TOO_MANY_PROPOSALS: {MAX_PROPOSALS} changes of the team's style wait already. Ask the user to decide them in Nuzky first."
    );
    let proposal = Proposal {
        id: team_library::new_uuid(),
        subject,
        team: team.id.clone(),
        project: project.to_owned(),
        at: jiff::Timestamp::now().to_string(),
        changes,
    };
    all.push(proposal.clone());
    write_proposals(&team.id, &all)?;
    Ok(proposal)
}

/// Makes the proposal `id` the team's style, for the person who pressed Confirm. It is checked again against the account,
/// the team and the style as they are now, and applies whole or not at all.
pub fn confirm(team: &str, id: &str) -> Result<TeamStyle> {
    {
        let _lock = team_library::lock()?;
        let mut all = proposals(team)?;
        let at = position(&all, team, id)?;
        let proposal = all.remove(at);
        team_library::update_locked(team, |library| {
            let items = library.seen();
            ensure!(proposal.changes.iter().all(|change| stands(change, &items)), CHANGED);
            for change in &proposal.changes {
                match (&change.item_id, &change.after) {
                    (id, Some(after)) => {
                        said(change.kind, &after.name, &after.text)?;
                        put(library, id.as_deref(), change.kind, after)?;
                    }
                    (Some(id), None) => remove(library, &live(library, id)?)?,
                    (None, None) => {}
                }
            }
            Ok(())
        })?;
        write_proposals(team, &all)?;
    }
    team_library::nudge();
    view(team)
}

/// Drops the proposal `id`, for the person who refused it.
pub fn refuse(team: &str, id: &str) -> Result<TeamStyle> {
    {
        let _lock = team_library::lock()?;
        let mut all = proposals(team)?;
        let at = position(&all, team, id)?;
        all.remove(at);
        write_proposals(team, &all)?;
    }
    view(team)
}

fn position(all: &[Proposal], team: &str, id: &str) -> Result<usize> {
    ensure!(team_library::team(team)?.is_some(), "NOT_IN_TEAM: this account isn't in that team");
    let subject = team_library::subject()?;
    all.iter()
        .position(|proposal| proposal.id == id && proposal.team == team && proposal.subject == subject)
        .context("UNKNOWN_PROPOSAL: that change was already decided")
}

// ---------- For agents ----------

/// What an agent wants of the team's style, as a proposal. Its rules are named by their place in `get_style`'s `team.rules`.
pub(crate) fn change_for_agent(team: &Team, project: &str, action: StyleAction) -> Result<Proposal> {
    let items = team_library::library(&team.id)?.seen();
    let change = match action {
        StyleAction::SetOwn { index, text, was, topic, only_for, beside } => {
            let rules = team_library::rules_of(&items);
            let there = match index {
                Some(index) => Some(rules.get(index).context("UNKNOWN_RULE: the team has no rule there")?),
                None => None,
            };
            ensure!(
                there.zip(was.as_ref()).is_none_or(|(rule, was)| meta_text(rule, "text") == was),
                "STYLE_CHANGED: that rule of the team changed meanwhile; read the style again"
            );
            let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
            let text = line(&text);
            ensure!(there.is_some() || !text.is_empty(), "INVALID_ARGUMENTS: write the rule first");
            ensure!(text.chars().count() <= MAX_OWN_RULE, "TOO_LONG: keep a rule under {MAX_OWN_RULE} characters");
            let (label, bare) = Label::of(&text);
            let only_for = only_for.map(|only| line(&only)).filter(|only| !only.is_empty()).or(label.only_for);
            let heading = match (topic, there) {
                (Some(topic), _) => topic.heading().to_owned(),
                (None, Some(rule)) => rule.name.clone(),
                (None, None) => label.topic.heading().to_owned(),
            };
            let text = Label { topic: Topic::General, only_for }.on(bare);
            let texts: Vec<String> = rules.iter().map(|rule| meta_text(rule, "text").to_owned()).collect();
            if there.is_none()
                && beside != Some(true)
                && let Some(i) = similar(&texts, &text)
            {
                bail!(
                    "SIMILAR_RULE: nothing was proposed, since rule {i} of the team is about the same: {:?}. When the new one refines or replaces it, change that one with index {i} and was, keeping what still holds of it. Only when both hold side by side, add this one with beside true.",
                    texts[i]
                );
            }
            let after = if bare.is_empty() { None } else { Some(said(Kind::Rule, &heading, &text)?) };
            proposed(Kind::Rule, there, after)
        }
        StyleAction::SetValue { name, value } => {
            let (name, value) = (name.trim(), value.trim());
            let there = team_library::settings_of(&items).into_iter().find(|item| item.name == name);
            ensure!(!value.is_empty() || there.is_some(), "INVALID_ARGUMENTS: the team has no value {name}");
            let after = match value {
                "" => None,
                value => {
                    check_value(&team.id, name, value)?;
                    Some(Said { name: name.to_owned(), text: value.to_owned() })
                }
            };
            proposed(Kind::Setting, there.as_ref(), after)
        }
        _ => bail!(
            "TEAM_STYLE: this video is made for the team {}, whose style takes only setOwn and setValue, one rule or value at a time. The creator's own style is changed from a personal project or in the app.",
            team.name
        ),
    };
    propose(team, project, change.into_iter().collect())
}

/// The rules and values of a measured template as a proposal for the team's style.
pub(crate) fn add_template(
    team: &Team,
    project: &str,
    template: &nuzky_analysis::style::Template,
    leave_out: &[String],
) -> Result<Proposal> {
    let rules = template.style_rules(leave_out);
    ensure!(!rules.is_empty(), "NOTHING_KEPT: keep at least one thing the template teaches");
    let items = team_library::library(&team.id)?.seen();
    let (there, values) = (team_library::rules_of(&items), team_library::settings_of(&items));
    let mut changes = Vec::new();
    for rule in rules {
        let text = rule.text.trim().lines().skip(1).collect::<Vec<_>>().join("\n");
        let same: Vec<&Item> = there.iter().filter(|item| item.name == rule.title).collect();
        let texts: Vec<String> = same.iter().map(|item| meta_text(item, "text").to_owned()).collect();
        let replaces = similar(&texts, text.trim()).map(|at| same[at]);
        changes.extend(proposed(Kind::Rule, replaces, Some(said(Kind::Rule, rule.title, &text)?)));
        for (name, value) in rule.settings.iter().filter(|(name, value)| Defaults::fits(name, value) == Some(true)) {
            let after = Said { name: name.clone(), text: value.clone() };
            changes.extend(proposed(Kind::Setting, values.iter().find(|item| item.name == *name), Some(after)));
        }
    }
    propose(team, project, changes)
}

fn proposed(kind: Kind, there: Option<&Item>, after: Option<Said>) -> Option<ProposedChange> {
    let before = there.map(said_by);
    (before != after).then(|| ProposedChange {
        kind,
        item_id: there.map(|item| item.id.clone()),
        revision: there.map_or(0, |item| item.revision),
        before,
        after,
    })
}

/// What an agent is told once it proposed a change, with the ids by which the app's chat offers to `confirm` it.
pub(crate) fn told(team: &Team, proposal: &Proposal) -> Value {
    json!({
        "proposal_id": proposal.id,
        "team_id": proposal.team,
        "proposed": in_short(proposal),
        "note": format!(
            "Nothing changed yet: this waits for a person to confirm it in Nuzky, in the style of the team {}, also when Nuzky is not open now. Tell the user what you proposed, and until get_style shows it, follow the team's style as it is.",
            team.name
        ),
    })
}

fn in_short(proposal: &Proposal) -> Value {
    json!(
        proposal
            .changes
            .iter()
            .map(|change| json!({"before": change.before, "after": change.after}))
            .collect::<Vec<_>>()
    )
}

/// What `get_style` says in a project of a team: the team's part, then the creator's own as `own` gives it.
pub(crate) fn for_agent(team: &Team, own: Value) -> Result<Value> {
    let TeamStyle { rules, values, proposals, .. } = view(&team.id)?;
    let rules: Vec<Value> = rules
        .iter()
        .enumerate()
        .map(|(index, rule)| json!({"index": index, "heading": rule.heading, "text": rule.text}))
        .collect();
    let values: serde_json::Map<String, Value> = values.into_iter().map(|row| (row.name, row.value.into())).collect();
    let mut part = json!({"name": team.name, "rules": rules, "settings": values});
    if !proposals.is_empty() {
        part["waiting_for_the_user"] = proposals.iter().map(|waiting| in_short(&waiting.proposal)).collect();
    }
    Ok(json!({
        "order": "What the user asks for in this video, then team, then a template in get_state, then personal only where the team says nothing, then the guide.",
        "team": part,
        "personal": own,
    }))
}

// ---------- Changing the library ----------

fn change(team: &str, change: impl FnOnce(&mut Library) -> Result<()>) -> Result<TeamStyle> {
    team_library::update(team, change)?;
    team_library::nudge();
    view(team)
}

/// `name` and `text` as a rule or value may be kept.
fn said(kind: Kind, name: &str, text: &str) -> Result<Said> {
    let (mut name, text) = (name.split_whitespace().collect::<Vec<_>>().join(" "), text.trim());
    // A rule about nothing in particular, as "Always end on the logo", stands under the heading of such rules.
    if kind == Kind::Rule && name.is_empty() {
        name = Topic::General.heading().to_owned();
    }
    ensure!(
        (1..=MAX_HEADING).contains(&name.chars().count()) && !name.starts_with('#'),
        "INVALID_ARGUMENTS: a heading has 1 to {MAX_HEADING} characters and does not start with #"
    );
    ensure!(!text.is_empty(), "INVALID_ARGUMENTS: write the rule first");
    ensure!(
        kind != Kind::Rule || text.chars().count() <= MAX_RULE,
        "TOO_LONG: keep a rule under {MAX_RULE} characters"
    );
    Ok(Said { name, text: text.to_owned() })
}

fn check_value(team: &str, name: &str, value: &str) -> Result<()> {
    let team = team_library::team(team)?.context("NOT_IN_TEAM: this account isn't in that team")?;
    let fits = match Defaults::fits(name, value) {
        Some(false) if name == "build_captions style" => {
            crate::caption_styles::find(&Whose::Team(team), value)?;
            Some(true)
        }
        fits => fits,
    };
    ensure!(
        fits.is_some(),
        "INVALID_ARGUMENTS: no value {name}; the values are {}, build_captions style and Punch in",
        VALUES.join(", ")
    );
    ensure!(fits == Some(true), "INVALID_ARGUMENTS: {name} cannot be {value:?}");
    Ok(())
}

fn live(library: &Library, id: &str) -> Result<Item> {
    let item = library.seen().into_iter().find(|item| item.id == id && item.deleted_at.is_none());
    item.context(CHANGED)
}

/// Adds a rule or value, or writes the one with the id `id` again. A rule keeps its place; a new one goes last.
fn put(library: &mut Library, id: Option<&str>, kind: Kind, said: &Said) -> Result<()> {
    let items = library.seen();
    let there = id.and_then(|id| items.iter().find(|item| item.id == id));
    let meta = match kind {
        Kind::Rule => {
            let order = |item: &Item| item.meta.get("order").and_then(Value::as_f64);
            let last = items.iter().filter(|item| item.kind == Kind::Rule).filter_map(order).fold(0.0, f64::max);
            json!({"text": said.text, "order": there.and_then(order).unwrap_or(last + 1.0)})
        }
        _ => json!({"value": said.text}),
    };
    let id = id.map_or_else(team_library::new_uuid, str::to_owned);
    library.queue(&id, Action::Put { kind, name: said.name.clone(), meta, sha256: None })
}

fn place(library: &mut Library, rule: &Item, order: f64) -> Result<()> {
    let meta = json!({"text": meta_text(rule, "text"), "order": order});
    library.queue(&rule.id, Action::Put { kind: Kind::Rule, name: rule.name.clone(), meta, sha256: None })
}

/// Removes a rule, or every item of a value's row, so none a colleague added at the same time takes its place.
fn remove(library: &mut Library, item: &Item) -> Result<()> {
    for same in library.seen().iter().filter(|other| {
        other.deleted_at.is_none()
            && (other.id == item.id
                || item.kind == Kind::Setting && other.kind == Kind::Setting && other.name == item.name)
    }) {
        library.queue(&same.id, Action::Trash)?;
    }
    Ok(())
}
