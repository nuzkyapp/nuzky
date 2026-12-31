//! EDIT.md in blocks. A block starts at a heading Nuzky writes and runs to the next one, so one
//! rule can be added, replaced or removed while everything else stays as the creator left it.
//! Text before the first such heading is the preamble; other headings, such as the creator's own
//! sections or a rule's subsections, belong to the block above them. A section of the creator's
//! own stays when the block above it is written again or removed.
//!
//! The file reads from the top: the creator's own rules, the learned rules as instructions, the values Nuzky fills in
//! by itself, and at the end the evidence the learned rules come from. Older versions of Nuzky read the same headings,
//! and see the evidence as sections of the creator's own, which they keep.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use super::form::{Split, split};
use super::{Choice, RULES, Rule, SETTINGS, settings_block};

pub const OWN: &str = "## Your rules";
pub const SETTINGS_HEADING: &str = "## Settings";
pub const OVERVIEW: &str = "## What gets cut";
pub const RARE: &str = "## Seen too rarely for a rule";
/// Where the learned rules come from, at the end of the file.
pub const EVIDENCE: &str = "## Evidence";
/// How a style starts.
pub const PREAMBLE: &str = "# Editing style\n\nHow this creator edits. Your rules win over everything below, and what is below wins over Nuzky's general guide, which covers the rest. The evidence at the end only shows where the learned rules come from. Change this file by hand to change the style; delete it to go back to the defaults.\n\n";
/// How older versions started a style with only the creator's own rules, and a learned one.
const OLD_PREAMBLE: &str = "# Editing style\n\nAn agent editing through Nuzky follows the rules here instead of the general defaults in nuzky://guide, and keeps the defaults for anything this file does not cover.\n\n";
const OLD_LEARNED: &str = "# Editing style\n\nNuzky measured how these recordings became their finished cuts.";
const OWN_INTRO: &str =
    "The creator's own instructions. A rule holds for every video unless it starts with what it is only for.";
const OLD_OWN_INTRO: &str = "The creator's own instructions. They win over every rule below and over the guide.";
/// What stands under "Settings" above its table.
pub const SETTINGS_INTRO: &str = "Values Nuzky's tools fill in by themselves when they are left out. Lengths ending in _us are in microseconds: 190000 is 190 ms.";
/// What stands under "What gets cut" above its rules.
pub const OVERVIEW_TEXT: &str = "How much of the recording stays is what these rules lead to, never a goal: do not cut a sentence only to get shorter.";
/// Subheadings a rule writes itself.
const SUBHEADINGS: &[&str] = &["### Zoom ins", "### Zoom outs", "### Slow moves"];

/// Where the creator's own sections start in a block: the first heading after its first line
/// that Nuzky does not write.
fn foreign(text: &str) -> usize {
    let mut at = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let bare = line.trim_end();
        if i > 0 && bare.starts_with('#') && !SUBHEADINGS.contains(&bare) {
            return at;
        }
        at += line.len();
    }
    text.len()
}

/// The headings of what each rule, and "What gets cut", was learned from.
static EVIDENCE_OF: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    std::iter::once(&OVERVIEW)
        .chain(RULES)
        .map(|heading| (title(heading), format!("### Evidence: {}", title(heading))))
        .collect()
});

/// The heading of what the rule named `title` was learned from.
fn evidence_heading(title: &str) -> Option<&'static str> {
    EVIDENCE_OF.iter().find(|(name, _)| *name == title).map(|(_, heading)| heading.as_str())
}

/// Every heading that starts a block, in the order blocks are written.
fn headings() -> impl Iterator<Item = &'static str> {
    [OWN, OVERVIEW]
        .into_iter()
        .chain(RULES.iter().copied())
        .chain([SETTINGS_HEADING, EVIDENCE])
        .chain(EVIDENCE_OF.iter().map(|(_, heading)| heading.as_str()))
        .chain([RARE])
}

/// What `edited` calls the evidence of the rule named `title`.
pub fn evidence_name(title: &str) -> String {
    format!("Evidence: {title}")
}

/// Whether the block only shows where rules come from.
fn is_evidence(heading: &str) -> bool {
    heading == EVIDENCE || heading == RARE || EVIDENCE_OF.iter().any(|(_, evidence)| evidence == heading)
}

/// Where a block goes: the preamble first, then in the order of `headings`.
fn rank(heading: Option<&str>) -> usize {
    heading.map_or(0, |h| 1 + headings().position(|known| known == h).unwrap_or(usize::MAX - 1))
}

/// The heading of the rule named `title`.
pub fn rule_heading(title: &str) -> Option<&'static str> {
    RULES.iter().copied().find(|h| h.trim_start_matches('#').trim_start() == title)
}

/// The name of a rule from its heading.
pub fn title(heading: &str) -> &str {
    heading.trim_start_matches('#').trim_start()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// None for the preamble.
    pub heading: Option<&'static str>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    /// The preamble first, then the rest in file order.
    pub blocks: Vec<Block>,
}

impl Doc {
    pub fn parse(text: &str) -> Self {
        let mut blocks = vec![Block { heading: None, text: String::new() }];
        for line in text.split_inclusive('\n') {
            let bare = line.trim_end_matches(['\n', '\r']).trim_end();
            match headings().find(|h| *h == bare) {
                Some(heading) if !blocks.iter().any(|b| b.heading == Some(heading)) => {
                    blocks.push(Block { heading: Some(heading), text: line.to_owned() });
                }
                _ => blocks.last_mut().expect("the preamble is always there").text.push_str(line),
            }
        }
        Self { blocks }
    }

    pub fn text(&self) -> String {
        self.blocks.iter().map(|b| b.text.as_str()).collect()
    }

    pub fn get(&self, heading: &str) -> Option<&str> {
        self.blocks.iter().find(|b| b.heading == Some(heading)).map(|b| b.text.as_str())
    }

    pub fn preamble(&self) -> &str {
        &self.blocks[0].text
    }

    /// The preamble is one Nuzky wrote, so learning may write it again.
    pub fn preamble_is_ours(&self) -> bool {
        let preamble = self.preamble();
        preamble.trim().is_empty()
            || preamble == PREAMBLE
            || preamble == OLD_PREAMBLE
            || preamble.starts_with(OLD_LEARNED)
    }

    /// The table of recordings in a preamble an older Nuzky wrote; any other table there is the creator's.
    fn recordings(&self) -> String {
        let lines = self.preamble().split_inclusive('\n');
        lines
            .skip_while(|line| !line.starts_with("| Recording | Language | Length |"))
            .take_while(|line| line.starts_with('|'))
            .collect()
    }

    /// What the creator added to a preamble Nuzky wrote, with an empty line after it.
    fn added_to_preamble(&self) -> String {
        let table = self.recordings();
        let ours = |line: &str| {
            table.contains(line) && line.starts_with('|')
                || [PREAMBLE, OLD_PREAMBLE, OLD_LEARNED]
                    .iter()
                    .flat_map(|text| text.lines())
                    .any(|known| !known.is_empty() && line.starts_with(known))
        };
        let added: String = self.preamble().split_inclusive('\n').filter(|line| !ours(line)).collect();
        match added.trim() {
            "" => String::new(),
            added => format!("{added}\n\n"),
        }
    }

    /// Writes the preamble again, keeping the creator's own sections in it.
    pub fn set_preamble(&mut self, text: String) {
        let old = &self.blocks[0].text;
        self.blocks[0].text = text + &old[foreign(old)..];
    }

    /// Writes the block again, keeping the creator's own sections in it, or puts it where its
    /// heading belongs.
    pub fn set(&mut self, heading: &'static str, mut text: String) {
        if let Some(block) = self.blocks.iter_mut().find(|b| b.heading == Some(heading)) {
            // The creator's sections stay as they are here, never doubled by ones the new text brings.
            text.truncate(foreign(&text));
            block.text = text + &block.text[foreign(&block.text)..];
            return;
        }
        let at = self.blocks.iter().rposition(|b| rank(b.heading) <= rank(Some(heading))).map_or(0, |i| i + 1);
        self.blocks.insert(at, Block { heading: Some(heading), text });
    }

    /// Removes the block; the creator's own sections in it join the block above.
    pub fn remove(&mut self, heading: &str) {
        let Some(at) = self.blocks.iter().position(|b| b.heading == Some(heading)) else { return };
        let block = self.blocks.remove(at);
        self.blocks[at - 1].text.push_str(&block.text[foreign(&block.text)..]);
    }

    /// Writes a learned rule, its settings and what it was learned from, unless `ours` says that the creator wrote
    /// there themselves.
    pub fn set_rule(&mut self, rule: &Rule, ours: impl Fn(&str) -> bool) {
        self.set(rule_heading(rule.title).expect("learned rules have headings"), rule.text.clone());
        if ours(&evidence_name(rule.title)) {
            self.set_evidence(rule.title, rule.evidence.as_deref());
        }
        self.rebuild_settings(Some((rule.title, &rule.settings)));
    }

    /// Writes what the rule named `title` was learned from, or removes it.
    pub fn set_evidence(&mut self, title: &str, evidence: Option<&str>) {
        let Some(heading) = evidence_heading(title) else { return };
        match evidence {
            Some(evidence) => {
                if self.get(EVIDENCE).is_none() {
                    self.set(EVIDENCE, evidence_block(""));
                }
                self.set(heading, format!("{heading}\n\n{}\n\n", evidence.trim()));
            }
            None => self.remove(heading),
        }
    }

    /// Removes a rule with its settings and what it was learned from, unless `ours` says that the creator wrote there.
    pub fn remove_rule(&mut self, title: &str, ours: impl Fn(&str) -> bool) {
        let Some(heading) = rule_heading(title) else { return };
        self.rebuild_settings(Some((title, &[])));
        self.remove(heading);
        if ours(&evidence_name(title)) {
            self.set_evidence(title, None);
        }
    }

    /// Removes all that only goes with learned rules, but what `ours` says the creator wrote; their own sections in it
    /// stay.
    pub fn remove_evidence(&mut self, ours: impl Fn(&str) -> bool) {
        let evidence: Vec<&str> = self.blocks.iter().filter_map(|b| b.heading.filter(|h| is_evidence(h))).collect();
        evidence.into_iter().filter(|h| *h != RARE && ours(title(h))).for_each(|heading| self.remove(heading));
    }

    /// Sets the rules `learned` says learning wrote apart from their evidence, as `split` does, and puts every block
    /// where it belongs. Answers what the split changed of the choices of a rule: none left when the rule went. The
    /// same text always gives the same text, and a text in this form stays as it is.
    pub fn arrange(&mut self, learned: &dyn Fn(&str) -> bool) -> Vec<(&'static str, Option<Vec<Choice>>)> {
        let mut changed = Vec::new();
        for title in self.rules() {
            let heading = rule_heading(title).expect("a rule of the file has a heading");
            if !learned(title) {
                continue;
            }
            let text = self.get(heading).expect("a rule of the file has a block");
            let body = text[..foreign(text)].trim_end()[heading.len()..].to_owned();
            let Some(Split { does, evidence, settings, choices }) = split(title, &body, &self.settings_of(title))
            else {
                continue;
            };
            match does {
                Some(does) => {
                    self.set(heading, format!("{heading}\n\n{does}\n\n"));
                    self.set_evidence(title, Some(&evidence));
                    self.rebuild_settings(Some((title, &settings)));
                    if choices.is_some() {
                        changed.push((title, choices));
                    }
                }
                None => {
                    self.remove_rule(title, |_| true);
                    changed.push((title, None));
                }
            }
        }
        self.blocks.sort_by_key(|block| rank(block.heading));
        changed
    }

    /// Brings what an older Nuzky wrote around the rules into this form: how the file starts with the table of
    /// recordings, and how much the cuts kept. `header` and `overview` say whether they are Nuzky's to write.
    pub fn arrange_around(&mut self, header: bool, overview: bool) {
        if header && self.preamble_is_ours() && self.preamble() != PREAMBLE {
            let table = self.recordings();
            self.blocks[0].text = PREAMBLE.to_owned() + &self.added_to_preamble();
            if !table.is_empty() {
                self.set(EVIDENCE, evidence_block(&table));
            }
        }
        for block in &mut self.blocks {
            if block.heading == Some(OWN) {
                block.text = block.text.replacen(OLD_OWN_INTRO, OWN_INTRO, 1);
            } else if block.heading == Some(SETTINGS_HEADING) && !block.text.contains(SETTINGS_INTRO) {
                let table = format!("{SETTINGS_HEADING}\n\n|");
                block.text = block.text.replacen(&table, &format!("{SETTINGS_HEADING}\n\n{SETTINGS_INTRO}\n\n|"), 1);
            }
        }
        if overview
            && let Some(text) = self.get(OVERVIEW)
            && let old = text[..foreign(text)][OVERVIEW.len()..].trim().to_owned()
            && old.starts_with("The finished cuts kept")
        {
            self.set(OVERVIEW, overview_block());
            self.set_evidence(title(OVERVIEW), Some(&old));
        }
        self.blocks.sort_by_key(|block| rank(block.heading));
    }

    /// Sets one row of Settings, or removes it.
    pub fn set_value(&mut self, name: &str, value: Option<&str>) {
        let mut rows = self.settings();
        match (rows.iter().position(|(row, _)| row == name), value) {
            (Some(at), Some(value)) => rows[at].1 = value.to_owned(),
            (Some(at), None) => drop(rows.remove(at)),
            (None, Some(value)) => rows.push((name.to_owned(), value.to_owned())),
            (None, None) => {}
        }
        self.write_settings(rows);
        if self.preamble().trim().is_empty() {
            self.set_preamble(PREAMBLE.to_owned());
        }
    }

    fn settings_of(&self, title: &str) -> Vec<(String, String)> {
        let of = |name: &str| SETTINGS.iter().any(|(n, owner)| *n == name && *owner == title);
        self.settings().into_iter().filter(|(name, _)| of(name)).collect()
    }

    /// The rules in the file, by title, in file order.
    pub fn rules(&self) -> Vec<&'static str> {
        self.blocks.iter().filter_map(|b| b.heading.filter(|h| RULES.contains(h)).map(title)).collect()
    }

    /// What the rule named `title` says, without its heading and without the creator's own sections after it.
    pub fn rule_text(&self, title: &str) -> Option<&str> {
        let heading = rule_heading(title)?;
        let text = self.get(heading)?;
        Some(text[..foreign(text)][heading.len()..].trim())
    }

    /// The rows of the Settings table.
    pub fn settings(&self) -> Vec<(String, String)> {
        let Some(block) = self.get(SETTINGS_HEADING) else { return Vec::new() };
        block
            .lines()
            .filter(|l| l.trim_start().starts_with('|'))
            .skip(2)
            .filter_map(|l| {
                let cells: Vec<&str> = l.trim().trim_start_matches('|').trim_end_matches('|').split('|').collect();
                match cells[..] {
                    [name, value] => Some((name.trim().to_owned(), value.trim().to_owned())),
                    _ => None,
                }
            })
            .collect()
    }

    /// Writes the Settings table again: each rule's rows in rule order, `rows` for `title`, then
    /// rows no rule writes. Other text in the Settings section stays; without rows or other text
    /// there is no section.
    pub fn rebuild_settings(&mut self, title: Option<(&str, &[(String, String)])>) {
        let old = self.settings();
        let owner = |name: &str| SETTINGS.iter().find(|(n, _)| *n == name).map(|(_, owner)| *owner);
        let mut rows: Vec<(String, String)> = Vec::new();
        for rule in self.rules() {
            match title {
                Some((t, new)) if t == rule => rows.extend(new.iter().cloned()),
                _ => rows.extend(old.iter().filter(|(name, _)| owner(name) == Some(rule)).cloned()),
            }
        }
        // A row whose rule is not in the file is a value the creator set.
        let rules = self.rules();
        rows.extend(old.iter().filter(|(name, _)| owner(name).is_none_or(|o| !rules.contains(&o))).cloned());
        self.write_settings(rows);
    }

    fn write_settings(&mut self, rows: Vec<(String, String)>) {
        let Some(block) = self.blocks.iter_mut().find(|b| b.heading == Some(SETTINGS_HEADING)) else {
            if !rows.is_empty() {
                self.set(SETTINGS_HEADING, settings_block(&rows));
            }
            return;
        };
        let whole = settings_block(&rows);
        let table = if rows.is_empty() { "" } else { &whole[whole.find('|').unwrap_or(0)..whole.len() - 1] };
        let lines: Vec<&str> = block.text.split_inclusive('\n').collect();
        let is_row = |l: &str| l.trim_start().starts_with('|');
        let text = match lines.iter().position(|l| is_row(l)) {
            Some(first) => {
                let end = first + lines[first..].iter().take_while(|l| is_row(l)).count();
                [lines[..first].concat(), table.to_owned(), lines[end..].concat()].concat()
            }
            None => [lines[..1].concat(), "\n".to_owned(), table.to_owned(), lines[1..].concat()].concat(),
        };
        if rows.is_empty() && text.lines().skip(1).all(|l| l.trim().is_empty() || l.trim() == SETTINGS_INTRO) {
            self.remove(SETTINGS_HEADING);
        } else {
            block.text = text;
        }
    }

    /// The creator's own rules: the list items of their block.
    pub fn own(&self) -> Vec<String> {
        self.get(OWN)
            .map(|block| block.lines().filter_map(|l| l.strip_prefix("- ")).map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// Adds, changes (`Some(i)`, text) or removes (`Some(i)`, none) one of the creator's rules,
    /// leaving any other text in their block as it is. A new rule goes after the last one that reads before it:
    /// what always holds first, by topic, then what is only for something.
    pub fn set_own(&mut self, index: Option<usize>, text: Option<&str>) {
        let block = self.get(OWN).map_or_else(|| format!("{OWN}\n\n{OWN_INTRO}\n\n\n"), str::to_owned);
        let mut lines: Vec<String> = block.split_inclusive('\n').map(str::to_owned).collect();
        let items: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].starts_with("- ")).collect();
        let line = text.map(|t| format!("- {t}\n"));
        match (index.and_then(|i| items.get(i).copied()), line) {
            (Some(at), Some(line)) => lines[at] = line,
            (Some(at), None) => drop(lines.remove(at)),
            (None, Some(line)) => {
                let place = |line: &str| Label::of(line.trim_start_matches("- ").trim_end()).0.place();
                let after = items.iter().rfind(|&&i| place(&lines[i]) <= place(&line));
                // Else before the first item, or before the blank line that ends the block.
                let at = after.map(|&i| i + 1).or(items.first().copied());
                let at = at.unwrap_or_else(|| lines.len().saturating_sub(1));
                lines.insert(at, line);
            }
            (None, None) => {}
        }
        self.write_own(lines.concat());
    }

    /// Where the creator's rules end in their block and their own sections, under headings as large, start.
    fn own_end(block: &str) -> usize {
        let mut at = 0;
        for (i, line) in block.split_inclusive('\n').enumerate() {
            if i > 0 && (line.starts_with("# ") || line.starts_with("## ")) {
                return at;
            }
            at += line.len();
        }
        block.len()
    }

    /// Everything the creator wrote as their rules, each whole on one line: also lines a rule goes on to, paragraphs,
    /// and rules under a smaller heading, which then says so.
    pub fn own_whole(&self) -> Vec<String> {
        let Some(block) = self.get(OWN) else { return Vec::new() };
        let (mut rules, mut heading, mut open) = (Vec::<String>::new(), String::new(), false);
        for line in block[..Self::own_end(block)].lines().skip(1) {
            let bare = line.trim();
            if bare.is_empty() || [OWN_INTRO, OLD_OWN_INTRO].contains(&bare) {
                open = false;
                continue;
            }
            if bare.starts_with('#') {
                heading = bare.trim_start_matches('#').trim().to_owned();
                open = false;
                continue;
            }
            let item = ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark));
            match rules.last_mut().filter(|_| open && item.is_none()) {
                Some(rule) => *rule = format!("{rule} {bare}"),
                None if heading.is_empty() => rules.push(item.unwrap_or(bare).trim().to_owned()),
                None => rules.push(format!("({heading}) {}", item.unwrap_or(bare).trim())),
            }
            open = true;
        }
        rules
    }

    /// Writes `rules` in place of everything `own_whole` gives, in the order they read best.
    pub fn set_all_own(&mut self, rules: &[String]) {
        let mut rules = rules.to_vec();
        rules.sort_by_key(|rule| Label::of(rule).0.place());
        let block = self.get(OWN).unwrap_or_default();
        let sections = block[Self::own_end(block)..].to_owned();
        let list: String = rules.iter().map(|rule| format!("- {rule}\n")).collect();
        self.write_own(format!("{OWN}\n\n{OWN_INTRO}\n\n{list}\n{sections}"));
    }

    /// What the rule named `title` was learned from, without the heading.
    pub fn evidence(&self, title: &str) -> Option<&str> {
        let heading = evidence_heading(title)?;
        let text = self.get(heading)?;
        Some(text[..foreign(text)][heading.len()..].trim())
    }

    fn write_own(&mut self, block: String) {
        let bare = [OWN_INTRO, OLD_OWN_INTRO].iter().any(|intro| block.trim() == format!("{OWN}\n\n{intro}"));
        if bare {
            self.remove(OWN);
        } else if let Some(own) = self.blocks.iter_mut().find(|b| b.heading == Some(OWN)) {
            // Whole, with rules the creator put under headings of their own.
            own.text = block;
        } else {
            self.set(OWN, block);
        }
        if self.preamble().trim().is_empty() {
            self.set_preamble(PREAMBLE.to_owned());
        }
    }

    /// What an agent follows, without the evidence but where `written` says that the creator wrote there themselves.
    pub fn for_agent(&self, written: impl Fn(&str) -> bool) -> ForAgent {
        let mut out = ForAgent::default();
        out.learned.push_str(&self.added_to_preamble());
        for block in &self.blocks {
            match block.heading {
                Some(OWN) => {
                    let mut covers = false;
                    for line in block.text.split_inclusive('\n').skip(1) {
                        if [OWN_INTRO, OLD_OWN_INTRO].contains(&line.trim()) {
                            continue;
                        }
                        if let Some(rule) = line.strip_prefix("- ") {
                            covers = Label::of(rule.trim_end()).0.topic == Topic::Covers;
                        } else if !line.starts_with(char::is_whitespace) {
                            covers = false;
                        }
                        if covers { &mut out.covers } else { &mut out.own }.push_str(line);
                    }
                }
                Some(RARE) if written("rare") => out.learned.push_str(&block.text),
                Some(heading) if is_evidence(heading) && written(title(heading)) => out.learned.push_str(&block.text),
                Some(heading) if is_evidence(heading) => out.learned.push_str(&block.text[foreign(&block.text)..]),
                Some(_) => out.learned.push_str(&block.text),
                None => {}
            }
        }
        for part in [&mut out.own, &mut out.covers, &mut out.learned] {
            *part = part.trim().to_owned();
        }
        out
    }

    /// Nothing an agent could follow: no rules of either kind and only Nuzky's own preamble.
    pub fn is_empty(&self) -> bool {
        let preamble = self.preamble().trim();
        self.blocks.len() == 1
            && (preamble.is_empty() || preamble == PREAMBLE.trim() || preamble == OLD_PREAMBLE.trim())
    }
}

/// The style as an agent reads it, in parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForAgent {
    /// The creator's own rules, but those only for covers.
    pub own: String,
    /// The creator's own rules for covers, which matter only while making one.
    pub covers: String,
    /// The learned rules, Settings and the creator's own sections.
    pub learned: String,
}

/// What one of the creator's rules is about, in the order rules are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Topic {
    /// Several of the others, or none.
    #[default]
    General,
    /// What is cut and kept, pauses and pace.
    Cuts,
    Captions,
    /// Framing, zoom, titles, graphics, B-roll, transitions and colour.
    Picture,
    /// Voice, music and sound effects.
    Sound,
    /// Covers and thumbnails.
    Covers,
    Export,
}

const TOPICS: &[(Topic, &str)] = &[
    (Topic::Cuts, "Cuts"),
    (Topic::Captions, "Captions"),
    (Topic::Picture, "Picture"),
    (Topic::Sound, "Sound"),
    (Topic::Covers, "Covers"),
    (Topic::Export, "Export"),
];

impl Topic {
    /// The heading a team's rules of this topic stand under.
    pub fn heading(self) -> &'static str {
        TOPICS.iter().find(|(topic, _)| *topic == self).map_or("General", |(_, name)| name)
    }
}

/// How one of the creator's rules starts: "**Covers, only for Northwind:** ". A rule without one always holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Label {
    pub topic: Topic,
    pub only_for: Option<String>,
}

impl Label {
    /// The label of a rule and what follows it.
    pub fn of(rule: &str) -> (Self, &str) {
        let none = (Self::default(), rule);
        let Some((label, text)) = rule.strip_prefix("**").and_then(|rest| rest.split_once(":**")) else { return none };
        let (topic, scope) = match label.split_once(',') {
            Some((topic, scope)) => (topic.trim(), Some(scope.trim())),
            None if label.to_lowercase().starts_with("only for ") => ("", Some(label.trim())),
            None => (label.trim(), None),
        };
        let topic = match topic {
            "" => Topic::General,
            name => match TOPICS.iter().find(|(_, known)| known.eq_ignore_ascii_case(name)) {
                Some((topic, _)) => *topic,
                None => return none,
            },
        };
        let only_for = match scope {
            Some(scope) => match scope.get(..9).filter(|start| start.eq_ignore_ascii_case("only for ")) {
                Some(_) => Some(scope[9..].trim().to_owned()),
                None => return none,
            },
            None => None,
        };
        (Self { topic, only_for }, text.trim_start())
    }

    /// `text` as a rule with this label.
    pub fn on(&self, text: &str) -> String {
        let topic = TOPICS.iter().find(|(topic, _)| *topic == self.topic).map(|(_, name)| *name);
        match (topic, &self.only_for) {
            (None, None) => text.to_owned(),
            (Some(topic), None) => format!("**{topic}:** {text}"),
            (None, Some(only)) => format!("**Only for {only}:** {text}"),
            (Some(topic), Some(only)) => format!("**{topic}, only for {only}:** {text}"),
        }
    }

    /// Where a rule goes: what always holds first, then what is only for the same thing together.
    fn place(&self) -> (bool, String, Topic) {
        (self.only_for.is_some(), self.only_for.as_deref().unwrap_or_default().to_lowercase(), self.topic)
    }
}

/// "What gets cut" above its rules.
pub fn overview_block() -> String {
    format!("{OVERVIEW}\n\n{OVERVIEW_TEXT}\n\n")
}

/// The start of the evidence with the table of recordings.
pub fn evidence_block(table: &str) -> String {
    let table = table.trim();
    let table = if table.is_empty() { String::new() } else { format!("{table}\n\n") };
    format!("{EVIDENCE}\n\nWhere the learned rules come from. Nothing below is an instruction.\n\n{table}")
}

/// What the creator changed between two texts of the style, as the names learning must leave
/// alone: rules whose section or settings changed, "header", "overview" or "rare".
pub fn edited(old: &Doc, new: &Doc) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if old.preamble() != new.preamble() {
        out.insert("header".to_owned());
    }
    let evidence = EVIDENCE_OF.iter().map(|(_, heading)| heading.as_str());
    let titled = evidence.chain([EVIDENCE]).chain(RULES.iter().copied()).map(|heading| (heading, title(heading)));
    for (heading, name) in [(OVERVIEW, "overview"), (RARE, "rare")].into_iter().chain(titled) {
        if old.get(heading) != new.get(heading) {
            out.insert(name.to_owned());
        }
    }
    let rows = |doc: &Doc, owner: &str| -> Vec<(String, String)> {
        let names: Vec<&str> = SETTINGS.iter().filter(|(_, o)| *o == owner).map(|(n, _)| *n).collect();
        doc.settings().into_iter().filter(|(n, _)| names.contains(&n.as_str())).collect()
    };
    for (_, owner) in SETTINGS {
        if rows(old, owner) != rows(new, owner) {
            out.insert((*owner).to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: &str = "# Editing style\n\nIntro.\n\n## Settings\n\n| Setting | Value |\n|---|---|\n| edit_transcript shorten_pauses_us | 420000 |\n| Cuts per minute | 6.0 |\n\n## What gets cut\n\nKept 80%.\n\n### Restarted sentences\n\nCut them.\n\n- 0:01.0 cut \"a\"\n\n## My notes\n\nMine.\n\n## Pauses\n\nShorten.\n\n## Cuts\n\nSix.\n\n## Zoom\n\nBase.\n\n### Zoom ins\n\nIns.\n\n";

    #[test]
    fn blocks_give_back_the_text_and_keep_foreign_headings_with_the_block_above() {
        let doc = Doc::parse(STYLE);
        assert_eq!(doc.text(), STYLE);
        assert_eq!(doc.rules(), ["Restarted sentences", "Pauses", "Cuts", "Zoom"]);
        assert!(doc.get("### Restarted sentences").unwrap().ends_with("## My notes\n\nMine.\n\n"));
        assert!(doc.get("## Zoom").unwrap().contains("### Zoom ins"));
        assert_eq!(doc.settings()[1], ("Cuts per minute".to_owned(), "6.0".to_owned()));
    }

    #[test]
    fn the_creators_own_sections_outlive_rules_written_again_or_removed() {
        let mut doc = Doc::parse(&STYLE.replace(
            "| Cuts per minute | 6.0 |\n",
            "| Cuts per minute | 6.0 |\n\nKeep the brand name.\n\n## Brand\n\nAlways say Nuzky.\n",
        ));
        doc.set("### Restarted sentences", "### Restarted sentences\n\nCut them all.\n\n".into());
        doc.set("## Zoom", "## Zoom\n\nNone.\n\n".into());
        doc.rebuild_settings(Some(("Cuts", &[("Cuts per minute".into(), "7.0".into())])));
        let text = doc.text();
        assert!(text.contains("### Restarted sentences\n\nCut them all.\n\n## My notes\n\nMine.\n\n"), "{text}");
        assert!(text.contains("## Zoom\n\nNone.\n\n") && !text.contains("### Zoom ins"), "{text}");
        assert!(
            text.contains("| Cuts per minute | 7.0 |\n\nKeep the brand name.\n\n## Brand\n\nAlways say Nuzky.\n"),
            "{text}"
        );
        ["Restarted sentences", "Pauses", "Cuts"].iter().for_each(|title| doc.remove_rule(title, |_| true));
        let text = doc.text();
        assert!(text.contains("Kept 80%.\n\n## My notes\n\nMine.\n\n## Zoom"), "{text}");
        assert!(
            text.contains("## Settings\n\n\nKeep the brand name.\n\n## Brand") && !text.contains("| Setting"),
            "{text}"
        );
    }
}
