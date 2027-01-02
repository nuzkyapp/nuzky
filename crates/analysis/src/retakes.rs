//! Restarted sentences and filler words, found in the words of a whole timeline.
//!
//! A creator restarts sentences ("Dneska vám ukážu, jak natočit." "Dneska vám ukážu, jak natočit
//! video za deset minut.") and fills them ("Jakoby, potom řešíte světlo.", "Kamera stojí, ehm,
//! pevně."). This groups the attempts at one sentence, recommends keeping the best one (`best`) and proposes deleting
//! the others and the fillers. A sentence that says again the last clause of the
//! one before it is only for review: words alone cannot tell a retake of that clause from a repetition
//! the speaker meant. It only reads words: the same words always give the same result, with fixed
//! thresholds and no ordering taken from maps or sets.

use std::cmp::Reverse;
use std::collections::HashMap;

use nuzky_engine::speech::TimelineWord;
use serde::Serialize;

use crate::false_starts::{FalseStart, false_starts, said_twice, stopped_short};
use crate::thinking::{Spoken, may_mean};

/// A pause this long ends a sentence, as in get_transcript.
const SENTENCE_GAP_US: i64 = 600_000;
const SENTENCE_ENDS: [char; 8] = ['.', '!', '?', '…', '。', '！', '？', '؟'];
/// A pause this long after "jakoby" or "prostě" sets it apart from the rest of the sentence.
const FILLER_PAUSE_US: i64 = 150_000;
const CLEAN_CUT_GAP_US: i64 = 40_000;
/// A sentence of at most this many compared words may stand between two attempts.
const ASIDE_WORDS: usize = 3;
/// A trailing-off attempt is at most this many words.
const UNFINISHED_WORDS: usize = 12;
/// A restart inside a sentence repeats at least this many words of its opening, within this many
/// words of where it began.
const RESTART_WORDS: usize = 3;
const RESTART_SPAN: usize = 12;
/// A sentence given up is begun again at most this many sentences later, when someone else spoke in between, after at
/// most this many words such as "Now,".
const INTERRUPTED_SENTENCES: usize = 5;
const INTERRUPTED_LEAD: usize = 2;
/// A sentence that says again the last clause of the previous one shares at least this many words with it.
const TAIL_WORDS: usize = 4;
/// A word this long is a content word: said differently instead of misheard, it changes what the
/// sentence says ("mikrofonu" and "kamery"); shorter ones ("z" and "s") are often misheard.
const CONTENT_LETTERS: usize = 4;
/// Two attempts share at least two words with this many letters: "Tak jo." is too little.
const MIN_SHARED_LETTERS: usize = 6;
/// Silence this long between two words of an attempt, where no comma or dash parts them, is a pause that breaks it up.
const MID_PAUSE_US: i64 = 300_000;
/// A whole sentence of at most this many words said twice is as often meant so, or two people talking: "We'll see. We'll
/// see."
const ECHO_WORDS: usize = 3;
const INTERRUPTED: &str = "given up and begun again after what was said in between";
const BROKEN_OFF: &str = "broken off and begun again";
pub(crate) const STOPS_SHORT: &str = "stops on a word no clause ends on, where another begins";
/// Recognition writes an ellipsis for a thought given up and for a pause in a sentence that goes on alike.
pub(crate) const TRAILS_OFF: &str = "trails off: given up, or only a pause before the sentence goes on";

/// Fillers only when a comma or a pause sets them apart: "Jakoby, potom…" but not "Jakoby to
/// nešlo". "No" is left out because it often answers or negates; "so" and "well" carry meaning.
const SET_APART: &[&str] = &["jakoby", "proste", "vlastne", "like"];
/// Words that negate, without diacritics. Czech also negates verbs with "ne-", see `negated`.
const NEGATIONS: &[&str] = &[
    "ne", "neni", "nikdy", "nic", "nikdo", "zadny", "zadna", "zadne", "not", "no", "never", "nothing", "nobody", "none",
];
/// Number words recognition writes either way: "deset" and "10" are the same.
const NUMBERS: &[(&str, &str)] = &[
    ("nula", "0"),
    ("jeden", "1"),
    ("jedna", "1"),
    ("jedno", "1"),
    ("jednu", "1"),
    ("dva", "2"),
    ("dve", "2"),
    ("tri", "3"),
    ("ctyri", "4"),
    ("pet", "5"),
    ("sest", "6"),
    ("sedm", "7"),
    ("osm", "8"),
    ("devet", "9"),
    ("deset", "10"),
    ("jedenact", "11"),
    ("dvanact", "12"),
    ("trinact", "13"),
    ("ctrnact", "14"),
    ("patnact", "15"),
    ("sestnact", "16"),
    ("sedmnact", "17"),
    ("osmnact", "18"),
    ("devatenact", "19"),
    ("dvacet", "20"),
    ("tricet", "30"),
    ("ctyricet", "40"),
    ("padesat", "50"),
    ("sedesat", "60"),
    ("sedmdesat", "70"),
    ("osmdesat", "80"),
    ("devadesat", "90"),
    ("sto", "100"),
    ("tisic", "1000"),
    ("zero", "0"),
    ("one", "1"),
    ("two", "2"),
    ("three", "3"),
    ("four", "4"),
    ("five", "5"),
    ("six", "6"),
    ("seven", "7"),
    ("eight", "8"),
    ("nine", "9"),
    ("ten", "10"),
    ("eleven", "11"),
    ("twelve", "12"),
    ("thirteen", "13"),
    ("fourteen", "14"),
    ("fifteen", "15"),
    ("sixteen", "16"),
    ("seventeen", "17"),
    ("eighteen", "18"),
    ("nineteen", "19"),
    ("twenty", "20"),
    ("thirty", "30"),
    ("forty", "40"),
    ("fifty", "50"),
    ("sixty", "60"),
    ("seventy", "70"),
    ("eighty", "80"),
    ("ninety", "90"),
    ("hundred", "100"),
    ("thousand", "1000"),
];

/// One attempt at a sentence. Word indices are inclusive timeline word numbers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Attempt {
    pub from: usize,
    pub to: usize,
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    /// No later attempt goes on past where this one stops, and no earlier one is clearly longer.
    pub complete: bool,
    /// Filler words inside it, after its first word that is not one: those that open it go cleanly before it.
    pub fillers: usize,
    /// Words said twice in a row ("ukážu ukážu") or broken off ("nato-").
    pub stutters: usize,
    /// Silences of MID_PAUSE_US or more between its words where no comma or dash parts them; one beside a filler word goes
    /// with it when the filler is cut, so it does not count.
    pub pauses: usize,
}

impl Attempt {
    fn new(words: &[TimelineWord], filler: &[bool], from: usize, to: usize, complete: bool) -> Self {
        let first = (from..=to).find(|&k| !filler[k]).unwrap_or(to);
        let tokens: Vec<String> = words[from..=to].iter().map(|w| token(&w.text)).collect();
        let stutters = (from..=to)
            .filter(|&k| !filler[k])
            .filter(|&k| {
                let said = &tokens[k - from];
                let broken = words[k].text.trim_end().ends_with('-') && k < to;
                broken || (k < to && said.chars().count() >= 2 && *said == tokens[k + 1 - from])
            })
            .count();
        let pauses = (from..to)
            .filter(|&k| !filler[k] && !filler[k + 1])
            .filter(|&k| !words[k].text.trim_end().ends_with([',', ';', ':', '-', '–', '—', '…']))
            .filter(|&k| words[k + 1].start_us - words[k].end_us >= MID_PAUSE_US)
            .count();
        Attempt {
            from,
            to,
            start_us: words[from].start_us,
            end_us: words[to].end_us,
            text: text(words, from, to),
            complete,
            fillers: (first..=to).filter(|&k| filler[k]).count(),
            stutters,
            pauses,
        }
    }

    /// Better is greater: whole, then fewer filler words and stutters, then fewer pauses, then later (`k`).
    fn rank(&self, k: usize) -> (bool, Reverse<usize>, Reverse<usize>, usize) {
        (self.complete, Reverse(self.fillers + self.stutters), Reverse(self.pauses), k)
    }
}

/// Attempts at one sentence, in timeline order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RetakeGroup {
    pub sentences: Vec<Attempt>,
    /// Index into `sentences` of the attempt to keep: the best one (`best`).
    pub keep: usize,
    /// Why it is the best, in a few words: "only whole take", "no filler words or stutters", "fewest pauses
    /// mid-sentence", "latest of equal takes"...
    pub why: String,
    /// Inclusive word ranges of every other attempt.
    pub delete: Vec<[usize; 2]>,
}

/// The attempt to keep and why: the whole one with the fewest filler words and stutters, then the fewest pauses, then
/// the latest, as a creator most often says a sentence again to say it better.
pub fn best(attempts: &[Attempt]) -> (usize, String) {
    let order = |k: &usize| attempts[*k].rank(*k);
    let keep = (0..attempts.len()).max_by_key(order).unwrap_or(0);
    let Some(next) = (0..attempts.len()).filter(|&k| k != keep).max_by_key(order) else {
        return (keep, String::new());
    };
    let (a, b) = (&attempts[keep], &attempts[next]);
    let why = if a.complete != b.complete {
        "only whole take"
    } else if a.fillers + a.stutters != b.fillers + b.stutters {
        if a.fillers + a.stutters == 0 { "no filler words or stutters" } else { "fewest filler words and stutters" }
    } else if a.pauses != b.pauses {
        if a.pauses == 0 { "no pauses mid-sentence" } else { "fewest pauses mid-sentence" }
    } else {
        "latest of equal takes"
    };
    (keep, why.to_owned())
}

/// Filler words, never the meaningful rest of a sentence.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Filler {
    pub from: usize,
    pub to: usize,
    pub text: String,
}

/// Two consecutive sentences that would be one restarted sentence, but differ in a negation, a
/// number or a content word, a sentence and the last clause of the one before it that it says
/// again, a clause broken off and begun again, or attempts at a sentence with only pieces of it
/// between them. They are not a group and nothing of them is in `suggested_delete`: only their
/// meaning tells a slip from a list or an echo.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Review {
    pub sentences: Vec<Attempt>,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Retakes {
    pub groups: Vec<RetakeGroup>,
    pub fillers: Vec<Filler>,
    /// Words given up and said again right after: they trail off ("I'll just… I'll just go"), or break off in the middle
    /// of a sentence ("I didn't I didn't notice").
    pub unfinished: Vec<Filler>,
    pub review: Vec<Review>,
    /// Words that may only fill their sentence, for a person or an agent to decide: nothing of them is in
    /// `suggested_delete`.
    pub maybe: Vec<Filler>,
    /// Every group's `delete`, every filler and every unfinished attempt, sorted and merged.
    pub suggested_delete: Vec<[usize; 2]>,
}

impl Retakes {
    /// What is given up and said again, so a finished cut that still holds it was most likely made without looking. All
    /// of it can go at once: an attempt a group keeps, which may be the only one left, is never listed as given up.
    pub fn said_again(&self) -> Vec<Filler> {
        let given_up = |a: &Attempt| Filler { from: a.from, to: a.to, text: a.text.clone() };
        let attempts = self.groups.iter().flat_map(|g| {
            g.sentences.iter().enumerate().filter(|(k, _)| *k != g.keep).map(|(_, attempt)| given_up(attempt))
        });
        let kept: Vec<&Attempt> = self.groups.iter().map(|g| &g.sentences[g.keep]).collect();
        let stays = |a: &Attempt| kept.iter().any(|k| a.from <= k.to && k.from <= a.to);
        let reviewed = self
            .review
            .iter()
            .filter(|r| [BROKEN_OFF, INTERRUPTED].contains(&r.reason.as_str()) && !stays(&r.sentences[0]));
        let mut found: Vec<Filler> = attempts
            .chain(self.unfinished.iter().cloned())
            .chain(reviewed.map(|r| given_up(&r.sentences[0])))
            .collect();
        found.sort_by_key(|f| f.from);
        found
    }
}

/// A sentence: inclusive words, its fillers and the words compared with other sentences.
struct Sentence {
    from: usize,
    to: usize,
    /// Last word of the fillers that start it.
    filler_to: Option<usize>,
    /// Inclusive word ranges of the fillers inside it.
    inner: Vec<[usize; 2]>,
    /// Compared words: word index and normalised token.
    words: Vec<(usize, String)>,
    /// It breaks off inside its last word: "contrasts between i-".
    broken: bool,
}

impl Sentence {
    fn tokens(&self) -> Vec<&str> {
        self.words.iter().map(|(_, t)| t.as_str()).collect()
    }

    /// The attempts recognition wrote as one sentence, each saying all of the one before it again: "And the same
    /// contrasts between in- and the same contrasts between indigence and…".
    fn at_restarts(self, words: &[TimelineWord]) -> Vec<Sentence> {
        let tokens = self.tokens();
        let end = |next: usize| self.words.get(next).map_or(self.to, |(word, _)| word - 1);
        let mut starts = vec![0];
        while let Some(at) = restart(&tokens, starts[starts.len() - 1]) {
            let next = restart(&tokens, at).unwrap_or(tokens.len());
            let (earlier, later) = (&tokens[starts[starts.len() - 1]..at], &tokens[at..next]);
            let again = prefix_match(earlier, later).says_all_again()
                || ends_broken(words, end(next)) && prefix_match(later, earlier).says_all_again();
            if !again {
                break;
            }
            starts.push(at);
        }
        if starts.len() == 1 {
            return vec![self];
        }
        let attempt = |k: usize| {
            let from = if k == 0 { self.from } else { self.words[starts[k]].0 };
            let next = starts.get(k + 1).copied().unwrap_or(self.words.len());
            let to = end(next);
            Sentence {
                from,
                to,
                filler_to: self.filler_to.filter(|_| k == 0),
                inner: self.inner.iter().copied().filter(|&[a, _]| (from..=to).contains(&a)).collect(),
                words: self.words[starts[k]..next].to_vec(),
                broken: ends_broken(words, to),
            }
        };
        (0..starts.len()).map(attempt).collect()
    }
}

/// Where the opening at `i` is said again, at least RESTART_WORDS words of it within RESTART_SPAN.
fn restart(tokens: &[&str], i: usize) -> Option<usize> {
    let n = tokens.len();
    let letters = || (0..RESTART_WORDS).map(|k| tokens[i + k].chars().count()).sum::<usize>();
    if i + 2 * RESTART_WORDS > n || letters() < MIN_SHARED_LETTERS + 2 {
        return None;
    }
    (i + RESTART_WORDS..=(i + RESTART_SPAN).min(n - RESTART_WORDS))
        .find(|&j| (0..RESTART_WORDS).all(|k| alike(tokens[i + k], tokens[j + k])))
}

fn ends_broken(words: &[TimelineWord], k: usize) -> bool {
    words[k].text.trim_end().ends_with('-')
}

/// A word the speaker stopped inside of: "indi-", or "indi" before "indigence" in an attempt that breaks off itself. It is
/// no word of its own to compare.
fn broken_off(words: &[TimelineWord], k: usize, last: usize) -> bool {
    if words[k].text.trim_end().ends_with('-') {
        return true;
    }
    let (said, next) = (token(&words[k].text), words.get(k + 1).filter(|_| k < last).map(|w| token(&w.text)));
    ends_broken(words, last)
        && content(&said)
        && !numeric(&said)
        && next.is_some_and(|n| n.len() >= said.len() + 3 && n.starts_with(&said))
}

/// `words` are timeline words in timeline order, numbered as get_transcript numbers them.
/// `languages` are the recognised languages of their files: hesitation sounds are those of the language, and words that
/// may mean something are cut only in Czech and English, and in files missing from it; in others `maybe` has them.
pub fn retakes(words: &[TimelineWord], languages: &HashMap<String, String>) -> Retakes {
    let spoken = Spoken(languages);
    let mut sentences = sentences(words, spoken);
    let said = sentences.len();
    let mut filler = vec![false; words.len()];
    for s in &sentences {
        for [from, to] in s.filler_to.map(|to| [s.from, to]).into_iter().chain(s.inner.iter().copied()) {
            filler[from..=to].fill(true);
        }
    }
    let mut group_of: Vec<Option<usize>> = vec![None; said];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut pairs: Vec<(usize, usize, String)> = Vec::new();
    for s in 0..said {
        // The previous sentence, or the one before it when only a short aside stands between.
        let aside = s >= 2 && sentences[s - 1].words.len() <= ASIDE_WORDS;
        let mut paired = false;
        for p in [s.checked_sub(1), s.checked_sub(2).filter(|_| aside)].into_iter().flatten() {
            if group_of[p].is_some_and(|g| groups[g].last() != Some(&p)) {
                continue;
            }
            // "We'll see how it goes. Good luck. We'll see." answers; it is no attempt at the first.
            let answers =
                p + 1 < s && sentences[s].words.len() <= ECHO_WORDS.min(sentences[p].words.len().saturating_sub(1));
            if answers {
                continue;
            }
            // Every attempt already in the group, `p` last. A short unfinished attempt must not
            // bridge two different sentences, so the new one has to match all of them.
            let members = group_of[p].map_or_else(|| vec![p], |g| groups[g].clone());
            let relations: Vec<(usize, Relation)> =
                members.iter().map(|&m| (m, relate(&sentences[m], &sentences[s], words, 0))).collect();
            if matches!(relations.last(), Some((_, Relation::Unrelated))) {
                continue;
            }
            paired = true;
            if relations.iter().all(|(_, r)| matches!(r, Relation::Same)) {
                let g = *group_of[p].get_or_insert_with(|| {
                    groups.push(vec![p]);
                    groups.len() - 1
                });
                groups[g].push(s);
                group_of[s] = Some(g);
            } else {
                pairs.extend(relations.into_iter().filter_map(|(m, r)| match r {
                    Relation::Differs(reason) => Some((m, s, reason)),
                    _ => None,
                }));
            }
            break;
        }
        let reported = |p: usize| group_of[p].is_some() || pairs.iter().any(|(a, b, _)| *a == p || *b == p);
        if let Some(p) = s.checked_sub(1).filter(|&p| !paired && !reported(p))
            && let Some((tail, relation)) = repeated_tail(&sentences[p], &sentences[s], words)
        {
            let reason = match relation {
                Relation::Differs(reason) => format!("repeats the end of the previous sentence, but {reason}"),
                _ => "repeats the end of the previous sentence".to_owned(),
            };
            sentences.push(tail);
            pairs.push((sentences.len() - 1, s, reason));
        }
    }
    groups.sort_by_key(|members| members[0]);
    let mut joined = across_fragments(&sentences[..said], groups.clone(), words);
    joined.retain(|members| !groups.contains(members));
    pairs.retain(|(a, b, _)| {
        let whole =
            |k: usize| if k < said { k } else { sentences[..said].partition_point(|s| s.to < sentences[k].from) };
        !groups.iter().chain(&joined).any(|g| g.contains(&whole(*a)) && g.contains(&whole(*b)))
    });
    let mut groups: Vec<RetakeGroup> = groups
        .iter()
        .map(|members| {
            let sentences = attempts(members, &sentences, words, &filler);
            let (keep, why) = best(&sentences);
            let delete =
                sentences.iter().enumerate().filter(|(k, _)| *k != keep).map(|(_, a)| [a.from, a.to]).collect();
            RetakeGroup { sentences, keep, why, delete }
        })
        .collect();
    // Restarts inside a sentence, where recognition put no full stop between the attempts. A
    // sentence a group already deletes needs no second look.
    let deleted: Vec<[usize; 2]> = groups.iter().flat_map(|g| g.delete.iter().copied()).collect();
    let mut reviews_within = Vec::new();
    for sentence in sentences[..said].iter().filter(|s| !deleted.contains(&[s.from, s.to])) {
        let (found, review) = restarts_within(sentence, words, &filler);
        groups.extend(found);
        reviews_within.extend(review);
    }
    groups.sort_by_key(|g| g.sentences[0].from);
    reviews_within.extend(joined.iter().map(|members| Review {
        sentences: attempts(members, &sentences, words, &filler),
        reason: "attempts at one sentence with only pieces of it between them".into(),
    }));
    let given_up = joined.iter().flat_map(|members| &members[..members.len() - 1]);
    let given_up: Vec<[usize; 2]> = given_up.map(|&k| [sentences[k].from, sentences[k].to]).collect();
    // Clauses broken off after a few words, too short for the comparisons above.
    for FalseStart { from, to, said_again } in false_starts(words, spoken) {
        if groups.iter().flat_map(|g| &g.delete).chain(&given_up).any(|&[a, b]| a <= to && from <= b) {
            continue;
        }
        let end = sentences[..said].iter().map(|s| s.to).find(|&end| end > to).unwrap_or(words.len() - 1);
        let sentences =
            vec![Attempt::new(words, &filler, from, to, false), Attempt::new(words, &filler, to + 1, end, true)];
        if !said_again {
            reviews_within.retain(|r: &Review| r.sentences.iter().all(|s| s.to < from || to < s.from));
        }
        let reason = if said_again { BROKEN_OFF } else { "a sentence begun again with other words" };
        reviews_within.push(Review { sentences, reason: reason.into() });
    }
    let mut review: Vec<Review> = pairs
        .into_iter()
        .map(|(p, s, reason)| Review { sentences: attempts(&[p, s], &sentences, words, &filler), reason })
        .collect();
    review.extend(reviews_within);
    review.sort_by_key(|r| r.sentences[0].from);
    let fillers: Vec<Filler> = sentences[..said]
        .iter()
        .flat_map(|s| s.filler_to.map(|to| [s.from, to]).into_iter().chain(s.inner.iter().copied()))
        .map(|[from, to]| Filler { from, to, text: text(words, from, to) })
        .collect();
    let grouped: Vec<[usize; 2]> = groups.iter().flat_map(|g| g.delete.iter().copied()).collect();
    // What is given up right before the speaker says it again goes; what may be given up is for review.
    let apart = |a: &[usize; 2], b: &[usize; 2]| a[1] < b[0] || b[1] < a[0];
    // Of the attempt a group keeps only what that attempt itself says again may go: the others go already.
    let kept: Vec<[usize; 2]> =
        groups.iter().map(|g| &g.sentences[g.keep]).map(|attempt| [attempt.from, attempt.to]).collect();
    let repeat_stays = |cut: &[usize; 2]| {
        let again = (cut[1] + 1..words.len()).find(|&k| !spoken.sound(&words[k]));
        kept.iter().all(|k| apart(cut, k) || again.is_some_and(|again| (k[0]..=k[1]).contains(&again)))
    };
    let trailing = trailing_off(words).into_iter().filter(|cut| grouped.iter().all(|other| apart(cut, other)));
    let (mut again, trailing): (Vec<_>, Vec<_>) =
        trailing.partition(|&cut| said_again(words, cut, spoken) && repeat_stays(&cut));
    let clear = |cut: &[usize; 2], taken: &[[usize; 2]]| grouped.iter().chain(taken).all(|other| apart(cut, other));
    let twice: Vec<_> =
        said_twice(words, spoken).into_iter().filter(|cut| clear(cut, &again) && repeat_stays(cut)).collect();
    again.extend(twice);
    again.sort_unstable();
    let first = |r: &Review| [r.sentences[0].from, r.sentences[0].to];
    review.retain(|r| r.reason != BROKEN_OFF || clear(&first(r), &again));
    let reviewed: Vec<[usize; 2]> = review.iter().map(first).collect();
    let trailing = trailing.into_iter().map(|cut| (cut, TRAILS_OFF));
    for (cut, reason) in trailing.chain(stopped_short(words, spoken).into_iter().map(|cut| (cut, STOPS_SHORT))) {
        let [from, to] = cut;
        // A lone word that trails off, "So…", is hardly worth a look.
        let lone = words[from..=to].iter().filter(|w| !spoken.sound(w)).count() < 2;
        if lone || reviewed.contains(&cut) || !clear(&cut, &again) || !repeat_stays(&cut) {
            continue;
        }
        let end = sentences[..said].iter().map(|s| s.to).find(|&end| end > to).unwrap_or(words.len() - 1);
        let given_up = Attempt::new(words, &filler, from, to, false);
        let next = Attempt::new(words, &filler, to + 1, end, true);
        review.push(Review { sentences: vec![given_up, next], reason: reason.into() });
    }
    for (p, s) in interrupted(&sentences[..said], words) {
        let (first, next) = (&sentences[p], &sentences[s]);
        let cut = [first.from, first.to];
        // Not the attempt a group keeps, nor one listed with the pieces between it and the whole one.
        if !clear(&cut, &again) || kept.iter().chain(&given_up).any(|other| !apart(&cut, other)) {
            continue;
        }
        review.retain(|r| r.sentences[0].from < cut[0] || r.sentences[0].to > cut[1]);
        let given_up = Attempt::new(words, &filler, first.from, first.to, false);
        let next = Attempt::new(words, &filler, next.from, next.to, true);
        review.push(Review { sentences: vec![given_up, next], reason: INTERRUPTED.into() });
    }
    let unfinished: Vec<Filler> =
        again.into_iter().map(|[from, to]| Filler { from, to, text: text(words, from, to) }).collect();
    review.sort_by_key(|r| r.sentences[0].from);
    let attempts: Vec<[usize; 2]> = grouped.iter().copied().chain(unfinished.iter().map(|u| [u.from, u.to])).collect();
    let fillers = cut_cleanly(words, fillers, &attempts);
    let mut ranges: Vec<[usize; 2]> = grouped
        .into_iter()
        .chain(fillers.iter().map(|f| [f.from, f.to]))
        .chain(unfinished.iter().map(|u| [u.from, u.to]))
        .collect();
    ranges.sort_unstable();
    let mut suggested_delete: Vec<[usize; 2]> = Vec::new();
    for [from, to] in ranges {
        match suggested_delete.last_mut() {
            Some(last) if from <= last[1] + 1 => last[1] = last[1].max(to),
            _ => suggested_delete.push([from, to]),
        }
    }
    let maybe = maybe_fillers(words, spoken);
    Retakes { groups, fillers, unfinished, review, maybe, suggested_delete }
}

/// Sentences that trail off or break off and the later one each is begun again in, with others between: "You've just
/// returned from CAVES, the training pro…" "Yes, happy to see you." "Now, you just returned from CAVES, a training program."
fn interrupted(sentences: &[Sentence], words: &[TimelineWord]) -> Vec<(usize, usize)> {
    let given_up = |s: &Sentence| {
        let last = words[s.to].text.trim_end();
        s.broken || last.ends_with("...") || last.ends_with('…')
    };
    let again = |p: &Sentence, s: &Sentence| {
        let (earlier, later) = (p.tokens(), s.tokens());
        words[p.from].asset_id == words[s.from].asset_id
            && (0..=INTERRUPTED_LEAD.min(later.len())).any(|lead| {
                let found = prefix_match(&earlier, &later[lead..]);
                found.accepted() && found.matched >= TAIL_WORDS && found.meaning.is_empty() && found.swapped.is_empty()
            })
    };
    (0..sentences.len())
        .filter(|&p| given_up(&sentences[p]))
        .filter_map(|p| {
            let later = p + 2..=(p + INTERRUPTED_SENTENCES).min(sentences.len() - 1);
            Some((p, later.into_iter().find(|&s| again(&sentences[p], &sentences[s]))?))
        })
        .collect()
}

/// How many sentences back an attempt at a sentence may lie, with only fragments of it between.
const FRAGMENTS: usize = 6;

/// The `groups` with attempts joined that lie further apart: "No a v pátek vyšla…" "vyšla astra…" "vyšla GPT-63
/// Astra." "No a v pátek vyšla GPT-63 Astra a lidi…". Every sentence between the first attempt and the whole one must
/// be a piece of the whole one, so nothing is listed that is said only there.
fn across_fragments(sentences: &[Sentence], mut groups: Vec<Vec<usize>>, words: &[TimelineWord]) -> Vec<Vec<usize>> {
    let mut s = sentences.len();
    while s > 1 {
        s -= 1;
        let whole = &sentences[s];
        let first = (s.saturating_sub(FRAGMENTS)..s.saturating_sub(1)).find(|&p| {
            let same_file = words[sentences[p].from].asset_id == words[whole.from].asset_id;
            same_file
                && sentences[p].words.len() < whole.words.len()
                && matches!(relate(&sentences[p], whole, words, 3), Relation::Same)
                && (p + 1..s).all(|k| fragment(&sentences[k], whole, words))
        });
        let Some(first) = first else { continue };
        // A group reaching in keeps apart when one of its attempts says something the whole one does not.
        let said_again =
            |&m: &usize| (first..=s).contains(&m) || matches!(relate(&sentences[m], whole, words, 0), Relation::Same);
        if groups.iter().any(|g| g.iter().any(|m| (first..=s).contains(m)) && !g.iter().all(said_again)) {
            continue;
        }
        // Groups that lie in between, or reach into it, become this one. A short aside between their attempts belongs
        // to none of them, and still does not.
        let (inside, apart): (Vec<_>, Vec<_>) =
            groups.into_iter().partition(|g| g.iter().any(|m| (first..=s).contains(m)));
        groups = apart;
        let mut members: Vec<usize> = inside.into_iter().flatten().chain(first..=s).collect();
        members.sort_unstable();
        members.dedup();
        members.retain(|&k| !sentences[k].words.is_empty());
        groups.push(members);
        s = first;
    }
    groups
}

/// Every word of `part` is said in `whole` in the same order, with at most one in three words more between them. Its
/// last word may be broken off, and in a longer part one word of a letter or two may be misheard. A part that leaves
/// out a number or a negation of its clause says something else: "is good" of "is not good", "stojí 5 tisíc" of "stojí
/// jen 3 tisíce".
fn fragment(part: &Sentence, whole: &Sentence, words: &[TimelineWord]) -> bool {
    let (part, tokens) = (part.tokens(), whole.tokens());
    let more = part.len().div_ceil(3);
    let ends_clause = |k: usize| words[whole.words[k].0].text.trim_end().ends_with([',', ';', ':', '.', '!', '?', '…']);
    // "GPT-62" and "GPT-63" are a letter apart.
    let same_digits =
        |a: &str, b: &str| a.chars().filter(char::is_ascii_digit).eq(b.chars().filter(char::is_ascii_digit));
    // Only a hesitation sound.
    part.is_empty()
        || (0..tokens.len()).any(|from| {
            let clause = (0..from).rev().take_while(|&k| !ends_clause(k));
            if from > 0 && numeric(tokens[from - 1]) || clause.into_iter().any(|k| negates(tokens[k])) {
                return false;
            }
            let (mut at, mut left, mut misheard) = (from, more, part.len() > 3);
            part.iter().enumerate().all(|(k, word)| {
                let cut_short = k + 1 == part.len() && word.chars().count() >= 2 && !word.contains(char::is_numeric);
                let reach = if k == 0 { 1 } else { left + 1 };
                let found = (at..tokens.len()).take(reach).find(|&j| {
                    alike(word, tokens[j]) && same_digits(word, tokens[j]) || cut_short && tokens[j].starts_with(word)
                });
                match found {
                    Some(j) if tokens[at..j].iter().any(|w| numeric(w) || negates(w)) => return false,
                    Some(j) => (at, left) = (j + 1, left - (j - at)),
                    None if misheard && word.chars().count() <= 2 && !numeric(word) && !negates(word) => {
                        misheard = false
                    }
                    None => return false,
                }
                true
            })
        })
}

/// "not", "nikdy", and a verb that holds its negation: "don't", "nepotřebuješ". Of the other words with "ne" at the
/// start only the superlatives are told apart.
fn negates(token: &str) -> bool {
    const VERBS: &[&str] = &[
        "do", "ca", "wo", "does", "did", "is", "are", "was", "were", "have", "has", "had", "would", "could", "should",
        "must", "need", "ai",
    ];
    NEGATIONS.contains(&token)
        || token.strip_suffix("nt").is_some_and(|verb| VERBS.contains(&verb))
        || token.starts_with("ne") && !token.starts_with("nej") && token.chars().count() > 4
}

/// The fillers a cut can take without a piece of a word that stays: at least CLEAN_CUT_GAP_US of silence, a frame or
/// two of measured word times, parts them from a neighbour that stays, unless a cut is there already.
fn cut_cleanly(words: &[TimelineWord], mut fillers: Vec<Filler>, attempts: &[[usize; 2]]) -> Vec<Filler> {
    loop {
        let mut goes = vec![false; words.len()];
        for &[from, to] in attempts.iter().chain(fillers.iter().map(|f| [f.from, f.to]).collect::<Vec<_>>().iter()) {
            goes[from..=to].fill(true);
        }
        let parted = |a: usize, b: usize| {
            goes[a] && goes[b]
                || words[a].clip_id != words[b].clip_id
                || words[b].start_us - words[a].end_us >= CLEAN_CUT_GAP_US
        };
        let clean: Vec<Filler> = fillers
            .iter()
            .filter(|f| f.from == 0 || parted(f.from - 1, f.from))
            .filter(|f| f.to + 1 >= words.len() || parted(f.to, f.to + 1))
            .cloned()
            .collect();
        if clean.len() == fillers.len() {
            return clean;
        }
        fillers = clean;
    }
}

/// Words that trail off, ending in an ellipsis, followed in the same file by a new sentence that
/// recognition starts with a capital letter: "Měl jsem několik… Pak ale přišel…". At most
/// UNFINISHED_WORDS long, so a long passage that only ends hesitantly stays.
fn trailing_off(words: &[TimelineWord]) -> Vec<[usize; 2]> {
    let mut found = Vec::new();
    // Where the clause that may trail off begins: after a sentence end, a pause, or a comma, so
    // what the speaker finished saying before it stays.
    let mut from = 0;
    for (i, word) in words.iter().enumerate() {
        let text = word.text.trim();
        let next = words.get(i + 1).filter(|n| n.asset_id == word.asset_id);
        let trails = text.ends_with("...") || text.ends_with('…');
        if trails {
            let restarts =
                next.and_then(|n| n.text.trim().chars().find(|c| c.is_alphanumeric())).is_some_and(char::is_uppercase);
            if restarts && i + 1 - from <= UNFINISHED_WORDS {
                found.push([from, i]);
            }
        }
        let paused = next.is_none_or(|n| n.start_us - word.end_us >= SENTENCE_GAP_US);
        if trails || paused || text.ends_with(['.', '!', '?', ',', ';', ':']) {
            from = i + 1;
        }
    }
    found
}

/// The words after `from..=to` say them again, so nothing is lost with them: "I'll just… I'll just go." Of words that
/// only trail off, some go on after a pause: "KDE's window manager is going to have… Wayland support."
fn said_again(words: &[TimelineWord], [from, to]: [usize; 2], spoken: Spoken) -> bool {
    let said = |from: usize, to: usize| {
        let whole =
            words[from..=to].iter().filter(|w| !spoken.sound(w)).take_while(|w| !w.text.trim_end().ends_with('-'));
        let words = whole.map(|w| token(&w.text));
        words.filter(|t| !t.is_empty()).collect::<Vec<_>>()
    };
    let given_up = said(from, to);
    let next = said(to + 1, (to + UNFINISHED_WORDS).min(words.len() - 1));
    !given_up.is_empty() && next.len() >= given_up.len() && given_up.iter().zip(&next).all(|(a, b)| alike(a, b))
}

/// Restarts inside one sentence: the same opening of at least RESTART_WORDS words said again
/// within RESTART_SPAN words, as in "Co mi třeba přijde je, co mi třeba přijde je, že…" Each such
/// chain of attempts is a group that keeps the last one, which runs to the end of the sentence.
fn restarts_within(sentence: &Sentence, words: &[TimelineWord], filler: &[bool]) -> (Vec<RetakeGroup>, Vec<Review>) {
    let tokens = sentence.tokens();
    let n = tokens.len();
    let restart = |i: usize| restart(&tokens, i);
    let word = |k: usize| sentence.words[k].0;
    let attempt = |from: usize, to: usize, complete: bool| Attempt::new(words, filler, from, to, complete);
    let (mut found, mut review) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i + 2 * RESTART_WORDS <= n {
        let Some(next) = restart(i) else {
            i += 1;
            continue;
        };
        let mut starts = vec![i, next];
        while let Some(again) = restart(*starts.last().unwrap()) {
            starts.push(again);
        }
        starts.push(n);
        // An attempt is given up only when the next one says all of it again, give or take
        // recognition errors; "kávu a mám rád černou čokoládu" says something else, for review.
        let mut kept = 0;
        for m in 0..starts.len() - 2 {
            let (earlier, later) = (&tokens[starts[m]..starts[m + 1]], &tokens[starts[m + 1]..starts[m + 2]]);
            let found = prefix_match(earlier, later);
            // Nothing it said may be missing from the next one: "klopový" said once is not a restart.
            if found.says_all_again() {
                kept = m + 1;
                continue;
            }
            let span =
                |m: usize| (word(starts[m]), if starts[m + 1] == n { sentence.to } else { word(starts[m + 1]) - 1 });
            let ((a, b), (c, d)) = (span(m), span(m + 1));
            review.push(Review {
                sentences: vec![attempt(a, b, true), attempt(c, d, true)],
                reason: "a restart inside one sentence goes on differently".into(),
            });
            break;
        }
        if kept > 0 {
            let end = if starts[kept + 1] == n { sentence.to } else { word(starts[kept + 1]) - 1 };
            let mut attempts: Vec<Attempt> =
                (0..kept).map(|m| attempt(word(starts[m]), word(starts[m + 1]) - 1, false)).collect();
            attempts.push(attempt(word(starts[kept]), end, true));
            let (keep, why) = best(&attempts);
            let delete = attempts.iter().enumerate().filter(|(k, _)| *k != keep).map(|(_, a)| [a.from, a.to]).collect();
            found.push(RetakeGroup { keep, why, sentences: attempts, delete });
        }
        i = starts[starts.len() - 2] + RESTART_WORDS;
    }
    (found, review)
}

/// The last clause of `earlier`, after a comma, a semicolon or a colon, that `later` says again: "Máš
/// stálou práci, a když se tě někdo zeptá na práci, řekneš: Jo, dobrý." "A když se tě někdo zeptá na
/// práci, řekneš: Jo, dobrý." The longest such clause, compared as a sentence of its own; at least
/// TAIL_WORDS of its words must be the same, so "a taky kameru" opening another sentence is not reported.
fn repeated_tail(earlier: &Sentence, later: &Sentence, words: &[TimelineWord]) -> Option<(Sentence, Relation)> {
    (1..earlier.words.len())
        .filter(|&k| words[earlier.words[k - 1].0].text.trim_end().ends_with([',', ';', ':']))
        .map(|k| Sentence {
            from: earlier.words[k].0,
            to: earlier.to,
            filler_to: None,
            inner: Vec::new(),
            words: earlier.words[k..].to_vec(),
            broken: earlier.broken,
        })
        .find_map(|tail| match relate(&tail, later, words, TAIL_WORDS) {
            Relation::Unrelated => None,
            relation => Some((tail, relation)),
        })
}

/// Sentences end at . ! ? …, at a pause of SENTENCE_GAP_US and where the timeline moves to
/// another file: words of two recordings are never one sentence.
fn sentences(words: &[TimelineWord], spoken: Spoken) -> Vec<Sentence> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, word) in words.iter().enumerate() {
        let next = words.get(i + 1);
        let ends = word.text.trim_end().ends_with(SENTENCE_ENDS)
            || next.is_none_or(|n| n.start_us - word.end_us >= SENTENCE_GAP_US || n.asset_id != word.asset_id);
        if !ends {
            continue;
        }
        // Leading fillers are not compared with other sentences, in any language.
        let mut k = from;
        while k <= i && is_filler(words, k, i, spoken) {
            k += 1;
        }
        // Inside the sentence a word such as "jakoby" must be set apart before it too: "what it's
        // like." and "I'd um like, if possible" are not fillers, nor is the name in "ASUS Eee PC".
        let mut inner: Vec<[usize; 2]> = Vec::new();
        for j in k + 1..=i {
            let named = words[j].text.trim_start().starts_with(char::is_uppercase);
            if is_filler(words, j, i, spoken) && (spoken.sound(&words[j]) && !named || set_apart(words, j - 1)) {
                match inner.last_mut() {
                    Some(run) if run[1] + 1 == j => run[1] = j,
                    _ => inner.push([j, j]),
                }
            }
        }
        let compared: Vec<(usize, String)> = (k..=i)
            .filter(|&j| !broken_off(words, j, i))
            .map(|j| (j, token(&words[j].text)))
            .filter(|(_, t)| !t.is_empty())
            .collect();
        let filler_to = (k > from).then(|| k - 1);
        let whole = Sentence { from, to: i, filler_to, inner, words: compared, broken: ends_broken(words, i) };
        out.extend(whole.at_restarts(words));
        from = i + 1;
    }
    out
}

/// Word `k` of a sentence ending at `last` is a filler when it is a hesitation sound, or a word
/// such as "jakoby" set apart from what follows by a comma or a pause, or it ends the sentence.
fn is_filler(words: &[TimelineWord], k: usize, last: usize, spoken: Spoken) -> bool {
    let listed = || {
        spoken.language(&words[k]).is_none_or(|language| matches!(language, "cs" | "en"))
            && SET_APART.contains(&token(&words[k].text).as_str())
    };
    spoken.sound(&words[k]) || listed() && (k == last || set_apart(words, k))
}

/// Words that may only fill their sentence, in the languages whose ones are not cut: set apart by commas or pauses on
/// both sides, or at the start of a sentence.
fn maybe_fillers(words: &[TimelineWord], spoken: Spoken) -> Vec<Filler> {
    let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let count = spoken.language(&words[at]).map_or(0, |language| may_mean(&texts, at, language));
        let last = at + count.max(1) - 1;
        let begins = at == 0
            || words[at - 1].asset_id != words[at].asset_id
            || words[at - 1].text.trim_end().ends_with(SENTENCE_ENDS)
            || set_apart(words, at - 1);
        if count > 0 && begins && last + 1 < words.len() && set_apart(words, last) {
            let text = words[at..=last].iter().map(|word| word.text.trim()).collect::<Vec<_>>().join(" ");
            found.push(Filler { from: at, to: last, text });
        }
        at = last + 1;
    }
    found
}

/// A comma or a pause of FILLER_PAUSE_US sets word `k` apart from the word after it.
fn set_apart(words: &[TimelineWord], k: usize) -> bool {
    words[k].text.trim_end().ends_with([',', ';', ':', '…', '-', '–', '—'])
        || words[k + 1].start_us - words[k].end_us >= FILLER_PAUSE_US
}

enum Relation {
    Unrelated,
    /// One is the start of the other, or both say the same, give or take recognition errors.
    Same,
    /// As Same, except for a negation or a number.
    Differs(String),
}

/// The two say at least `min_words` of the same words, besides what `Match::accepted` asks.
fn relate(earlier: &Sentence, later: &Sentence, words: &[TimelineWord], min_words: usize) -> Relation {
    let flipped = earlier.words.len() > later.words.len();
    let (short, long) = if flipped { (later, earlier) } else { (earlier, later) };
    let found = prefix_match(&short.tokens(), &long.tokens());
    if !found.accepted() || found.matched < min_words {
        return Relation::Unrelated;
    }
    // Content words of the earlier attempt the later does not say: "klopový" said once is not a retake.
    // A later attempt that stops two words or more before the earlier one ends is cut short, and the
    // earlier one is kept.
    // One that says something of its own on the way is no repetition cut short.
    let cut_short = long.words.len() - found.end >= if later.broken { 1 } else { 2 };
    let lost: &[usize] = match flipped {
        false => &found.dropped,
        true if cut_short => &[],
        true => &found.unsaid,
    };
    let only_later = flipped && !found.dropped.is_empty();
    let name = short_name(earlier, later, words).filter(|_| !flipped);
    if found.meaning.is_empty() && found.swapped.is_empty() && lost.is_empty() && !only_later && name.is_none() {
        let end = |s: &Sentence| words[s.to].text.trim_end().chars().last().filter(|c| matches!(c, '.' | '!' | '?'));
        let (a, b) = (end(earlier), end(later));
        if a.is_some() && b.is_some() && long.words.len() - short.words.len() <= 1 {
            if (a == Some('?')) != (b == Some('?')) {
                return Relation::Differs("one of them is a question".into());
            }
            if long.words.len() <= ECHO_WORDS && short.words.len() == long.words.len() {
                return Relation::Differs("a short sentence said twice, which may be meant".into());
            }
        }
        return Relation::Same;
    }
    let said = |sentence: &Sentence, k: Option<usize>| match k {
        Some(k) => format!("\"{}\"", bare(&words[sentence.words[k].0].text)),
        None => "nothing".to_owned(),
    };
    // "and perform the mission. And the mission was…" share no more than they differ in.
    let content_matched = |s: &Sentence, l: &Sentence| {
        s.words.iter().filter(|(_, w)| content(w) && l.words.iter().any(|(_, o)| alike(w, o))).count()
    };
    if found.meaning.is_empty() && found.swapped.is_empty() && !flipped && content_matched(short, long) <= lost.len() {
        return Relation::Unrelated;
    }
    let reasons: Vec<String> = found
        .meaning
        .iter()
        .copied()
        .chain(found.swapped.iter().map(|&(s, l)| (Some(s), Some(l), "word")))
        .map(|(s, l, what)| {
            let (e, l) = if flipped { (said(long, l), said(short, s)) } else { (said(short, s), said(long, l)) };
            format!("a {what} differs: the earlier says {e}, the later {l}")
        })
        .chain(lost.iter().copied().chain(name).map(|k| format!("only the earlier says {}", said(earlier, Some(k)))))
        .chain(
            found.dropped.iter().filter(|_| flipped).map(|&k| format!("only the later says {}", said(later, Some(k)))),
        )
        .collect();
    Relation::Differs(reasons.join("; "))
}

/// A name too short for a content word that only `earlier` says: "They didn't go to L.A. They didn't go to San Francisco."
fn short_name(earlier: &Sentence, later: &Sentence, words: &[TimelineWord]) -> Option<usize> {
    (1..earlier.words.len()).find(|&k| {
        let (at, said) = &earlier.words[k];
        let capital = words[*at].text.trim_start().starts_with(char::is_uppercase);
        let before = words[earlier.words[k - 1].0].text.trim_end();
        let i = matches!(said.as_str(), "i" | "im" | "ive" | "id" | "ill");
        capital && !i && !content(said) && !before.ends_with(':') && !later.words.iter().any(|(_, word)| word == said)
    })
}

/// How a sentence lines up with the start of a longer one.
struct Match {
    short: usize,
    /// Words of the longer sentence the shorter one covers.
    end: usize,
    edits: usize,
    matched: usize,
    matched_letters: usize,
    /// Edits that change meaning: positions in the short and long sentence, and what differs.
    meaning: Vec<(Option<usize>, Option<usize>, &'static str)>,
    /// Content words said differently, not misheard: positions in the short and long sentence.
    /// They count as edits, and they make the pair one to review rather than a restart.
    swapped: Vec<(usize, usize)>,
    /// Content words of the short sentence the long one does not say.
    dropped: Vec<usize>,
    /// Content words of the long sentence the short one does not say, past its end too.
    unsaid: Vec<usize>,
}

impl Match {
    /// Mostly the same words: at most one edit per four words, besides those changing meaning.
    fn accepted(&self) -> bool {
        self.matched >= 2
            && self.matched_letters >= MIN_SHARED_LETTERS
            && self.edits - self.meaning.len() <= self.short / 4
    }

    /// Nothing the short sentence says is missing from the long one or said differently there.
    fn says_all_again(&self) -> bool {
        self.accepted() && self.meaning.is_empty() && self.swapped.is_empty() && self.dropped.is_empty()
    }
}

/// Aligns all of `short` with the best start of `long` by edits of whole words.
fn prefix_match(short: &[&str], long: &[&str]) -> Match {
    let (n, m) = (short.len(), long.len());
    // An unfinished attempt may stop inside its last word: "natoč" is the start of "natočit".
    let same = |i: usize, j: usize| {
        alike(short[i], long[j]) || (i + 1 == n && short[i].chars().count() >= 2 && long[j].starts_with(short[i]))
    };
    let mut cost = vec![vec![0usize; m + 1]; n + 1];
    cost[0] = (0..=m).collect();
    for (i, row) in cost.iter_mut().enumerate() {
        row[0] = i;
    }
    for i in 1..=n {
        for j in 1..=m {
            let step = usize::from(!same(i - 1, j - 1));
            cost[i][j] = (cost[i - 1][j - 1] + step).min(cost[i - 1][j] + 1).min(cost[i][j - 1] + 1);
        }
    }
    // The cheapest end, then the one closest to the short sentence's length, then the earlier.
    let end = (0..=m).min_by_key(|&j| (cost[n][j], j.abs_diff(n), j)).unwrap_or(0);
    // A content word the other sentence does not say. A stutter, "ukážu ukážu" repeating it right away,
    // loses nothing when the other sentence says it once.
    let missing = |words: &[&str], k: usize, other: &[&str]| {
        let stuttered = |next: Option<&&str>| next.is_some_and(|w| alike(w, words[k]));
        let stutter = stuttered(k.checked_sub(1).and_then(|p| words.get(p))) || stuttered(words.get(k + 1));
        content(words[k]) && !(stutter && other.iter().any(|w| alike(w, words[k])))
    };
    let mut found = Match {
        short: n,
        end,
        edits: cost[n][end],
        matched: 0,
        matched_letters: 0,
        meaning: Vec::new(),
        swapped: Vec::new(),
        dropped: Vec::new(),
        unsaid: (end..m).filter(|&j| missing(long, j, short)).collect(),
    };
    let (mut i, mut j) = (n, end);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 && same(i - 1, j - 1) && cost[i][j] == cost[i - 1][j - 1] {
            found.matched += 1;
            found.matched_letters += short[i - 1].chars().count();
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && j > 0 && cost[i][j] == cost[i - 1][j - 1] + 1 {
            if let Some(what) = meaning((short[i - 1], i - 1), (long[j - 1], j - 1)) {
                found.meaning.push((Some(i - 1), Some(j - 1), what));
            } else if content(short[i - 1]) && content(long[j - 1]) {
                found.swapped.push((i - 1, j - 1));
            } else if missing(short, i - 1, long) {
                found.dropped.push(i - 1);
            } else if missing(long, j - 1, short) {
                found.unsaid.push(j - 1);
            }
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && cost[i][j] == cost[i - 1][j] + 1 {
            if let Some(what) = lone_meaning(short[i - 1], i - 1) {
                found.meaning.push((Some(i - 1), None, what));
            } else if missing(short, i - 1, long) {
                found.dropped.push(i - 1);
            }
            i -= 1;
        } else {
            if let Some(what) = lone_meaning(long[j - 1], j - 1) {
                found.meaning.push((None, Some(j - 1), what));
            } else if missing(long, j - 1, short) {
                found.unsaid.push(j - 1);
            }
            j -= 1;
        }
    }
    found.meaning.reverse();
    found.swapped.reverse();
    found.dropped.reverse();
    found.unsaid.sort_unstable();
    found
}

fn content(token: &str) -> bool {
    token.chars().count() >= CONTENT_LETTERS
}

/// Words at these positions that differ in what they say rather than in how they were recognised.
fn meaning((a, at): (&str, usize), (b, bt): (&str, usize)) -> Option<&'static str> {
    if negated(a, b) { Some("negation") } else { lone_meaning(a, at).or(lone_meaning(b, bt)) }
}

/// A number or a negation said in only one of the sentences. A sentence that opens with "no" is
/// usually Czech "well", not a negation.
fn lone_meaning(token: &str, position: usize) -> Option<&'static str> {
    if numeric(token) {
        Some("number")
    } else if NEGATIONS.contains(&token) && !(token == "no" && position == 0) {
        Some("negation")
    } else {
        None
    }
}

fn numeric(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|c| c.is_ascii_digit())
}

/// "musí" and "nemusí", "je" and "není", "do" and "don't".
fn negated(a: &str, b: &str) -> bool {
    let one_way = |x: &str, y: &str| {
        x.strip_prefix("ne") == Some(y)
            || x.strip_suffix("nt") == Some(y)
            || matches!((x, y), ("neni", "je") | ("cant", "can") | ("wont", "will"))
    };
    one_way(a, b) || one_way(b, a)
}

/// The same word, allowing recognition errors: a letter in words of four to six letters, two in
/// longer ones ("stříhám" heard as "stvíchám"). Short words, numbers and negations must match.
fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (long, short) = (a.chars().count(), b.chars().count());
    let allowed = match long.min(short) {
        0..=3 => return false,
        4..=6 => 1,
        _ => 2,
    };
    if long.abs_diff(short) > allowed {
        return false;
    }
    // "nikdy" and "někdy" are a letter apart and mean the opposite.
    if numeric(a) || numeric(b) || negated(a, b) || NEGATIONS.contains(&a) || NEGATIONS.contains(&b) {
        return false;
    }
    let letters = |word: &str| word.chars().collect::<Vec<_>>();
    crate::distance(&letters(a), &letters(b)) <= allowed
}

fn attempts(members: &[usize], sentences: &[Sentence], words: &[TimelineWord], filler: &[bool]) -> Vec<Attempt> {
    members
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let s = &sentences[i];
            // Cut short: a later attempt goes on past where it stops, or an earlier one by two words or more, or by one
            // when this one breaks off inside a word.
            let short = members.iter().enumerate().any(|(l, &j)| {
                let found = prefix_match(&s.tokens(), &sentences[j].tokens());
                l != k
                    && found.accepted()
                    && sentences[j].words.len() - found.end >= if l > k || s.broken { 1 } else { 2 }
            });
            Attempt::new(words, filler, s.from, s.to, !short)
        })
        .collect()
}

fn text(words: &[TimelineWord], from: usize, to: usize) -> String {
    nuzky_engine::writing::join(words[from..=to].iter().map(|w| w.text.trim()))
}

/// The word without surrounding punctuation, as said.
fn bare(text: &str) -> &str {
    text.trim_matches(|c: char| !c.is_alphanumeric())
}

/// Lowercase letters and digits without diacritics, number words as digits.
pub fn token(text: &str) -> String {
    let token: String = text.chars().flat_map(char::to_lowercase).map(fold).filter(|c| c.is_alphanumeric()).collect();
    match NUMBERS.iter().find(|(word, _)| *word == token) {
        Some((_, digits)) => (*digits).to_owned(),
        None => token,
    }
}

fn fold(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ą' => 'a',
        'č' | 'ć' | 'ç' => 'c',
        'ď' => 'd',
        'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ę' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ľ' | 'ĺ' | 'ł' => 'l',
        'ň' | 'ń' | 'ñ' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' => 'o',
        'ř' | 'ŕ' => 'r',
        'š' | 'ś' => 's',
        'ť' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ž' | 'ź' | 'ż' => 'z',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes of sentences, each followed by its pause in microseconds, laid out back to back on
    /// the timeline as one clip per take. Words inside a sentence are 100 ms apart.
    fn timeline(takes: &[&[(&str, i64)]]) -> Vec<TimelineWord> {
        let mut words = Vec::new();
        let mut t = 300_000;
        for (take, sentences) in takes.iter().enumerate() {
            let source = t;
            for (sentence, pause) in sentences.iter() {
                for text in sentence.split(' ') {
                    words.push(TimelineWord {
                        start_us: t,
                        end_us: t + 280_000,
                        text: format!(" {text}"),
                        probability: 0.9,
                        clip_id: format!("clip-{take}"),
                        asset_id: format!("reel-{take}"),
                        source_start_us: t - source,
                    });
                    t += 380_000;
                }
                t += pause - 100_000;
            }
        }
        words
    }

    /// What Whisper large-v3-turbo-q5_0 recognised in tmp-test/reel-1..3.mp4, misheard words
    /// and full stops after unfinished attempts included.
    fn reel() -> Vec<TimelineWord> {
        timeline(&[
            &[
                ("Dneska vám ukážu, jak natočit.", 900_000),
                ("Dneska vám ukážu, jak natočit video.", 1_100_000),
                ("Dneska vám ukážu, jak natočit video za 10 minut.", 2_400_000),
                ("Ehm, nejdžív potřebujete dobrý mikrofon.", 800_000),
            ],
            &[
                ("Mikrofon vejte co nejblíž k puse.", 2_200_000),
                ("Jakoby, potom rešíte světlo z oka.", 900_000),
                ("Kamera musí stát.", 1_000_000),
                ("Kamera musí stát pevně na stativu.", 800_000),
            ],
            &[
                ("Prostě, hotové video nachrajte na Instagram a TikTok.", 2_600_000),
                ("Celé to zabere 10 minut.", 1_200_000),
                ("Napište mi do komentáře, co chcete vidět díšně.", 600_000),
            ],
        ])
    }

    fn texts(group: &RetakeGroup) -> Vec<(&str, bool)> {
        group.sentences.iter().map(|a| (a.text.as_str(), a.complete)).collect()
    }

    fn one(sentences: &[(&str, i64)]) -> Retakes {
        retakes(&timeline(&[sentences]), &HashMap::new())
    }

    #[test]
    fn the_reel_takes_give_two_restarted_sentences_and_three_leading_fillers() {
        let words = reel();
        let found = retakes(&words, &HashMap::new());
        assert_eq!(found.groups.len(), 2, "{found:#?}");
        assert_eq!(
            texts(&found.groups[0]),
            [
                ("Dneska vám ukážu, jak natočit.", false),
                ("Dneska vám ukážu, jak natočit video.", false),
                ("Dneska vám ukážu, jak natočit video za 10 minut.", true)
            ]
        );
        assert_eq!((found.groups[0].keep, &found.groups[0].delete), (2, &vec![[0, 4], [5, 10]]));
        assert_eq!(
            texts(&found.groups[1]),
            [("Kamera musí stát.", false), ("Kamera musí stát pevně na stativu.", true)]
        );
        assert_eq!((found.groups[1].keep, &found.groups[1].delete), (1, &vec![[37, 39]]));
        let fillers: Vec<_> = found.fillers.iter().map(|f| (f.from, f.to, f.text.as_str())).collect();
        assert_eq!(fillers, [(20, 20, "Ehm,"), (31, 31, "Jakoby,"), (46, 46, "Prostě,")]);
        assert!(found.review.is_empty(), "{:#?}", found.review);
        assert_eq!(found.suggested_delete, [[0, 10], [20, 20], [31, 31], [37, 39], [46, 46]]);
        let kept = &found.groups[0].sentences[2];
        assert_eq!((kept.from, kept.to, kept.start_us, kept.end_us), (11, 19, words[11].start_us, words[19].end_us));
    }

    #[test]
    fn a_whole_sentence_said_twice_keeps_the_second() {
        let found =
            one(&[("Kamera musí stát pevně na stativu.", 900_000), ("Kamera musí stát pevně na stativu.", 900_000)]);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(texts(&found.groups[0]).iter().map(|t| t.1).collect::<Vec<_>>(), [true, true]);
        assert_eq!((found.groups[0].keep, &found.groups[0].delete), (1, &vec![[0, 5]]));
    }

    /// The best take stays, not the last: a whole one, then the one without stumbles, then without pauses
    /// mid-sentence; between equal takes the latest.
    #[test]
    fn the_best_take_is_kept_and_says_why() {
        let kept = |found: &Retakes| found.groups.iter().map(|g| (g.keep, g.why.clone())).collect::<Vec<_>>();
        let clean = "Kamera musí stát pevně na stativu.";
        let found = one(&[(clean, 900_000), ("Kamera musí stát stát pevně na stativu.", 900_000)]);
        assert_eq!(kept(&found), [(0, "no filler words or stutters".to_owned())], "{found:#?}");
        assert_eq!(found.groups[0].sentences.iter().map(|a| a.stutters).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(found.suggested_delete, [[6, 12]]);
        let found = one(&[(clean, 900_000), ("Kamera musí, ehm, stát pevně na stativu.", 900_000)]);
        assert_eq!(kept(&found), [(0, "no filler words or stutters".to_owned())], "{found:#?}");
        assert_eq!(found.groups[0].sentences[1].fillers, 1);
        // A filler that opens a take goes cleanly before it, so it does not count against the take.
        let found = one(&[(clean, 900_000), ("Ehm, kamera musí stát pevně na stativu.", 900_000)]);
        assert_eq!(kept(&found), [(1, "latest of equal takes".to_owned())], "{found:#?}");
        // A whole take is better than a clean one that stops early.
        let found = one(&[("Kamera musí stát.", 900_000), ("Kamera musí stát stát pevně na stativu.", 900_000)]);
        assert_eq!(kept(&found), [(1, "only whole take".to_owned())], "{found:#?}");
        // A pause mid-sentence breaks a take up; one after a comma does not.
        let paused = |after: usize, text: &str| {
            let mut words = timeline(&[&[(clean, 900_000), (text, 900_000)]]);
            for w in &mut words[6 + after + 1..] {
                w.start_us += 350_000;
                w.end_us += 350_000;
            }
            retakes(&words, &HashMap::new())
        };
        let found = paused(2, clean);
        assert_eq!(kept(&found), [(0, "no pauses mid-sentence".to_owned())], "{found:#?}");
        assert_eq!(found.groups[0].sentences.iter().map(|a| a.pauses).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(kept(&paused(2, "Kamera musí stát, pevně na stativu.")), [(1, "latest of equal takes".to_owned())]);
    }

    #[test]
    fn an_unfinished_last_attempt_keeps_the_complete_one_before_it() {
        let found = one(&[
            ("Kamera musí stát pevně na stativu.", 900_000),
            ("Kamera musí stát.", 900_000),
            ("Celé to zabere deset minut.", 900_000),
        ]);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(
            texts(&found.groups[0]),
            [("Kamera musí stát pevně na stativu.", true), ("Kamera musí stát.", false)]
        );
        assert_eq!((found.groups[0].keep, &found.groups[0].delete), (0, &vec![[6, 8]]));
        // A last attempt only a word shorter is still complete: the creator's latest take stays.
        let found = one(&[
            ("Kamera musí stát pevně na stativu, jo.", 900_000),
            ("Kamera musí stát pevně na stativu.", 900_000),
        ]);
        assert_eq!(found.groups[0].keep, 1);
    }

    #[test]
    fn sentences_that_only_open_alike_are_not_retakes() {
        // The same opening several sentences later, and different sentences in a row.
        let found = one(&[
            ("Dneska vám ukážu, jak natočit video.", 900_000),
            ("Mikrofon dejte co nejblíž k puse.", 900_000),
            ("Potom řešíte světlo z okna.", 900_000),
            ("Dneska vám ukážu, jak natočit video.", 900_000),
            ("Dneska vám ukážu, jak ho sestříhat.", 900_000),
            ("Kamera musí stát pevně.", 900_000),
            ("Kamera musí mít dobré světlo.", 900_000),
            ("Tak jo.", 900_000),
            ("Tak jo, jdeme na to.", 900_000),
        ]);
        assert!(found.groups.is_empty(), "{:#?}", found.groups);
        assert!(found.review.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
    }

    #[test]
    fn a_negation_or_a_number_difference_is_named_and_not_deleted() {
        let found = one(&[
            ("Kamera nemusí stát na stativu.", 900_000),
            ("Kamera musí stát na stativu.", 900_000),
            ("Celé to zabere 10 minut.", 900_000),
            ("Celé to zabere 15 minut.", 900_000),
        ]);
        assert!(found.groups.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
        let reasons: Vec<&str> = found.review.iter().map(|r| r.reason.as_str()).collect();
        assert_eq!(
            reasons,
            [
                "a negation differs: the earlier says \"nemusí\", the later \"musí\"",
                "a number differs: the earlier says \"10\", the later \"15\""
            ]
        );
        assert_eq!(found.review[1].sentences.iter().map(|a| a.from).collect::<Vec<_>>(), [10, 15]);
        // A negation the later attempt adds, and the same number written as a word.
        let found = one(&[("I do want to show it.", 900_000), ("I do not want to show it.", 900_000)]);
        assert_eq!(found.review.len(), 1, "{found:#?}");
        assert!(found.review[0].reason.contains("the earlier says nothing, the later \"not\""), "{found:#?}");
        let found = one(&[("Celé to zabere deset minut.", 900_000), ("Celé to zabere 10 minut.", 900_000)]);
        assert_eq!((found.groups.len(), found.review.len()), (1, 0), "{found:#?}");
    }

    /// Recognition writes an ellipsis at a pause too: what the speaker goes on with keeps its beginning.
    #[test]
    fn words_that_trail_off_go_only_when_they_are_said_again() {
        let found = one(&[
            ("KDE's window manager is going to have...", 1_000_000),
            ("Wayland support, I might be wrong about that.", 900_000),
            ("Whatever, I'll just...", 700_000),
            ("I'll just go live on your couch.", 900_000),
        ]);
        assert_eq!(found.suggested_delete, [[16, 17]], "{found:#?}");
        assert_eq!(reviewed(&found), [(TRAILS_OFF, vec![[0, 6], [7, 14]])]);
    }

    /// Several attempts recognition wrote as one sentence do not win over the clean one for being longer.
    #[test]
    fn a_whole_take_wins_over_two_broken_ones_written_as_one_sentence() {
        let found = one(&[
            ("And the same glaring contrasts between Ingen-", 900_000),
            (
                "and the same glaring contrasts between indi indigence And the same glaring contrasts between i-",
                1_000_000,
            ),
            ("and the same glaring contrasts between indigence and luxu-", 1_600_000),
            ("And the same glaring contrasts between indigence and luxury.", 900_000),
        ]);
        assert_eq!(found.groups.len(), 1, "{found:#?}");
        assert_eq!(found.suggested_delete, [[0, 30]], "{found:#?}");
    }

    /// Three attempts in one sentence with the last the shortest, and a last one that breaks off inside a word.
    #[test]
    fn the_whole_take_stays_when_the_last_one_is_shorter() {
        let found = one(&[("Dneska vám ukážu jak natočit, dneska vám ukážu jak natočit, dneska vám ukážu.", 900_000)]);
        assert!(!found.suggested_delete.iter().any(|&[a, b]| a == 0 && b >= 12), "{found:#?}");
        let found = one(&[
            ("Dneska vám ukážu kameru.", 900_000),
            ("Dneska vám ukážu kame-", 900_000),
            ("Mikrofon dejte k puse.", 900_000),
        ]);
        assert_eq!(found.suggested_delete, [[4, 7]], "{found:#?}");
        let found = one(&[("Dneska vám ukážu kameru…", 900_000), ("Dneska vám ukážu kamer-", 900_000)]);
        assert_eq!(found.suggested_delete, [[4, 7]], "{found:#?}");
        let found = one(&[
            ("Dneska vám ukážu kameru…", 700_000),
            ("Ehm…", 700_000),
            ("Dneska vám, ehm, ukážu kameru.", 900_000),
            ("Mikrofon dejte blízko.", 900_000),
        ]);
        assert!(!found.suggested_delete.iter().any(|cut| cut[0] == 0), "{found:#?}");
        assert!(found.said_again().iter().all(|slip| slip.from > 0), "nor is it called given up: {found:#?}");
        let found = one(&[
            ("Dneska vám ukážu kameru,", 700_000),
            ("Dneska vám, ehm, ukážu kameru,", 700_000),
            ("a taky mikrofon.", 900_000),
        ]);
        assert_eq!(found.groups[0].delete, [[4, 8]], "{found:#?}");
        assert_eq!(found.said_again().iter().map(|s| s.from).collect::<Vec<_>>(), [4], "{found:#?}");
        let found =
            one(&[("Kamera musí stát pevně na stativu.", 900_000), ("Kamera musí stát na stativu ven-", 900_000)]);
        assert!(found.suggested_delete.is_empty(), "{found:#?}");
        let found = one(&[("Tohle auto automaticky brzdí.", 900_000), ("Tohle automaticky brzdí samo.", 900_000)]);
        assert!(found.suggested_delete.is_empty(), "{found:#?}");
    }

    #[test]
    fn a_short_sentence_said_twice_a_question_and_a_later_word_of_its_own_are_not_cut() {
        for sentences in [
            [("This is much.", 900_000), ("This is much.", 900_000)],
            [("They didn't go to L.A.", 900_000), ("They didn't go to San Francisco.", 900_000)],
            [("It is unit seven.", 900_000), ("What is unit seven?", 900_000)],
            [
                ("The nerve for the posterior third It's the big long word.", 1_200_000),
                ("The nerve for the posterior third is the glostopharyngeal.", 900_000),
            ],
        ] {
            let found = one(&sentences);
            assert!(found.suggested_delete.is_empty(), "{found:#?}");
        }
    }

    /// Nearly the same sentences that say different things are for review, never deleted.
    #[test]
    fn a_different_word_or_a_sometimes_for_a_never_is_reviewed_not_deleted() {
        let found = one(&[
            ("Tohle se nikdy nepovede.", 900_000),
            ("Tohle se někdy nepovede.", 900_000),
            ("Teď ukážu nastavení mikrofonu.", 900_000),
            ("Teď ukážu nastavení kamery.", 900_000),
        ]);
        assert!(found.groups.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
        let reasons: Vec<&str> = found.review.iter().map(|r| r.reason.as_str()).collect();
        assert_eq!(
            reasons,
            [
                "a negation differs: the earlier says \"nikdy\", the later \"někdy\"",
                "a word differs: the earlier says \"mikrofonu\", the later \"kamery\""
            ]
        );
        // An attempt that stops inside its last word is still the start of the next one.
        let found = one(&[("Dneska vám ukážu, jak natoč", 900_000), ("Dneska vám ukážu, jak natočit video.", 900_000)]);
        assert_eq!((found.groups.len(), found.groups[0].keep), (1, 1), "{found:#?}");
        // A word only the earlier complete attempt says, in its middle or as its last word.
        for (earlier, later, word) in [
            ("Použijte ten malý klopový mikrofon venku.", "Použijte ten malý mikrofon venku.", "klopový"),
            ("Použijte ten malý klopový mikrofon.", "Použijte ten malý mikrofon na rozhovory.", "klopový"),
            ("Použijte ten malý mikrofon venku.", "Použijte ten malý mikrofon.", "venku"),
        ] {
            let found = one(&[(earlier, 900_000), (later, 900_000)]);
            assert!(found.groups.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
            let reasons: Vec<&str> = found.review.iter().map(|r| r.reason.as_str()).collect();
            assert_eq!(reasons, [format!("only the earlier says \"{word}\"")], "{found:#?}");
        }
        // A word stuttered twice is said by the later attempt too: still a retake.
        let found = one(&[
            ("Dneska vám ukážu ukážu jak natočit video.", 900_000),
            ("Dneska vám ukážu jak natočit video.", 900_000),
        ]);
        assert!(found.review.is_empty(), "{found:#?}");
        assert_eq!((found.groups.len(), found.groups[0].keep), (1, 1), "{found:#?}");
        // The same word said again elsewhere is no stutter: "malý pokoj" is lost.
        let found = one(&[
            ("Použijte malý mikrofon jen pro malý pokoj bez ozvěny.", 900_000),
            ("Použijte malý mikrofon jen pro pokoj bez ozvěny.", 900_000),
        ]);
        let reasons: Vec<&str> = found.review.iter().map(|r| r.reason.as_str()).collect();
        assert_eq!(reasons, ["only the earlier says \"malý\""], "{found:#?}");
        // A stuttered word the later attempt leaves out altogether is lost too.
        let found = one(&[
            ("Tenhle malý mikrofon můžete používat venku venku i bez ochrany.", 900_000),
            ("Tenhle malý mikrofon můžete používat i bez ochrany.", 900_000),
        ]);
        assert!(found.groups.is_empty() && found.review.len() == 1, "{found:#?}");
        assert!(found.review[0].reason.contains("only the earlier says \"venku\""), "{found:#?}");
    }

    /// Recognition often puts no full stop between attempts said in one breath. Only an attempt
    /// the next one says all of again is given up; one that goes on differently is for review.
    #[test]
    fn restarts_inside_one_sentence_keep_the_last_attempt() {
        let found = one(&[
            ("Co mi třeba přijde je, co mi třeba přijde je, že má dobrý zvuk.", 900_000),
            (
                "Protože jsem si uvědomil, že jsem měl Protože jsem si uvědomil, že jsem měl malý Protože jsem si uvědomil, že mi zmizela úzkost.",
                900_000,
            ),
            ("Ptám se, jestli s ním pracuješ, jestli tě baví, jestli za něj platíš.", 900_000),
            ("Mám rád černou kávu a mám rád černou čokoládu.", 900_000),
        ]);
        let groups: Vec<_> = found.groups.iter().map(|g| (texts(g), g.keep, g.delete.clone())).collect();
        assert_eq!(groups.len(), 2, "{groups:#?}");
        assert_eq!(
            groups[0].0,
            [("Co mi třeba přijde je,", false), ("co mi třeba přijde je, že má dobrý zvuk.", true)]
        );
        assert_eq!((groups[0].1, &groups[0].2), (1, &vec![[0, 4]]));
        assert_eq!(
            groups[1].0,
            [
                ("Protože jsem si uvědomil, že jsem měl", false),
                ("Protože jsem si uvědomil, že jsem měl malý Protože jsem si uvědomil, že mi zmizela úzkost.", true)
            ]
        );
        assert_eq!(found.suggested_delete, [[0, 4], [14, 20]], "{found:#?}");
        let reviewed: Vec<Vec<&str>> =
            found.review.iter().map(|r| r.sentences.iter().map(|a| a.text.as_str()).collect()).collect();
        // A word said only in the earlier attempt keeps it for review too.
        let dropped = one(&[("Použijte ten malý klopový mikrofon, použijte ten malý mikrofon.", 900_000)]);
        assert!(dropped.groups.is_empty() && dropped.suggested_delete.is_empty(), "{dropped:#?}");
        assert_eq!(dropped.review.len(), 1, "{dropped:#?}");
        assert_eq!(
            reviewed,
            [
                vec!["Protože jsem si uvědomil, že jsem měl malý", "Protože jsem si uvědomil, že mi zmizela úzkost."],
                vec!["Mám rád černou kávu a", "mám rád černou čokoládu."]
            ]
        );
    }

    fn reviewed(found: &Retakes) -> Vec<(&str, Vec<[usize; 2]>)> {
        found.review.iter().map(|r| (r.reason.as_str(), r.sentences.iter().map(|a| [a.from, a.to]).collect())).collect()
    }

    /// A repeated clause adds a review pair and deletes nothing that was not deleted without it.
    #[test]
    fn a_repeated_end_of_a_sentence_deletes_nothing_more() {
        // The clause trails off, but the sentence after it says less, so the stand is said only here.
        let found = one(&[
            ("Teď ukážu nastavení, kamera musí stát pevně na stativu…", 900_000),
            ("Kamera musí stát pevně.", 900_000),
        ]);
        assert!(found.suggested_delete.is_empty(), "{found:#?}");
        assert_eq!(reviewed(&found), [("repeats the end of the previous sentence", vec![[3, 8], [9, 12]])]);
        // The second sentence is already an attempt of the first: one attempt removed, no second report.
        let found = one(&[
            ("Teď ukážu nastavení, kamera musí stát pevně na stativu.", 900_000),
            ("Teď ukážu nastavení, kamera musí stát pevně.", 900_000),
            ("Kamera musí stát pevně.", 900_000),
        ]);
        assert_eq!(found.groups.iter().map(|g| g.delete.clone()).collect::<Vec<_>>(), [vec![[9, 15]]]);
        assert_eq!(found.suggested_delete, [[9, 15]], "{found:#?}");
        assert!(found.review.is_empty(), "{found:#?}");
        // A sentence already in a review pair is not reported again for its last clause.
        let found = one(&[
            ("Teď ukážu nastavení, kamera musí stát pevně na stativu.", 900_000),
            ("Teď ukážu nastavení, kamera nemusí stát pevně na stativu.", 900_000),
            ("Kamera nemusí stát pevně na stativu.", 900_000),
        ]);
        assert!(found.suggested_delete.is_empty(), "{found:#?}");
        assert_eq!(reviewed(&found).iter().map(|r| r.1.clone()).collect::<Vec<_>>(), [vec![[0, 8], [9, 17]]]);
        // The second sentence qualifies the claim the first one rejects: both stay whole.
        let qualified = ("Kamera musí stát pevně na stativu jen při dlouhé expozici.", 900_000);
        let found = one(&[("Nevěř tomu, že kamera musí stát pevně na stativu.", 900_000), qualified]);
        assert!(found.groups.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
        assert_eq!(found.review.len(), 1, "{found:#?}");
        let found =
            one(&[("Spousta lidí na internetu tvrdí, že kamera musí stát pevně na stativu.", 900_000), qualified]);
        assert!(found.groups.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
        assert_eq!(reviewed(&found), [("repeats the end of the previous sentence", vec![[5, 11], [12, 21]])]);
    }

    /// A filler said straight into the word after it, or straight after the word before it, cannot be cut without a
    /// piece of that word, so it stays; one with a little silence on both sides goes, and a neighbour that goes with it
    /// needs no silence.
    #[test]
    fn a_filler_without_silence_next_to_a_word_it_leaves_is_not_cut() {
        let words = |gaps: [i64; 3]| {
            let mut t = 0;
            ["Kamera", "ehm", "stojí", "pevně."]
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    t += if i == 0 { 0 } else { gaps[i - 1] };
                    let word = TimelineWord {
                        start_us: t,
                        end_us: t + 300_000,
                        text: (*text).into(),
                        probability: 0.9,
                        clip_id: "clip".into(),
                        asset_id: "take".into(),
                        source_start_us: t,
                    };
                    t += 300_000;
                    word
                })
                .collect::<Vec<_>>()
        };
        let cut = |gaps| retakes(&words(gaps), &HashMap::new()).suggested_delete;
        assert_eq!(cut([CLEAN_CUT_GAP_US, CLEAN_CUT_GAP_US, 100_000]), [[1, 1]]);
        assert!(cut([CLEAN_CUT_GAP_US, CLEAN_CUT_GAP_US - 1, 100_000]).is_empty());
        assert!(cut([0, 200_000, 100_000]).is_empty());
        assert!(retakes(&words([200_000, 0, 100_000]), &HashMap::new()).fillers.is_empty());

        let mut glued = words([200_000, 0, 100_000]);
        glued[2].clip_id = "next".into();
        assert_eq!(retakes(&glued, &HashMap::new()).suggested_delete, [[1, 1]], "a cut is there already");
    }

    #[test]
    fn what_is_said_only_between_or_before_the_attempts_stays() {
        for middle in ["Kameru Sony.", "Mikrofon Rode.", "To nejde."] {
            let found = one(&[
                ("Dneska si ukážeme kameru.", 900_000),
                (middle, 900_000),
                ("Dneska si ukážeme kameru a stativ na cesty.", 900_000),
            ]);
            assert!(!found.suggested_delete.iter().any(|&[a, b]| a <= 5 && 4 <= b), "{middle}: {found:#?}");
        }
        let found = one(&[
            ("Dneska vám ukážu mikrofon, který používám rok.", 900_000),
            ("Dneska vám ukážu mikrofon.", 900_000),
            ("Ukážu mikrofon.", 900_000),
            ("Dneska vám ukážu mikrofon a kameru Sony na cesty.", 900_000),
        ]);
        assert!(!found.suggested_delete.iter().any(|&[a, _]| a <= 6), "{found:#?}");
    }

    /// An interview: the host gives a question up, the guest speaks, and the host begins again.
    #[test]
    fn a_sentence_begun_again_after_someone_else_spoke_is_listed_whole() {
        let guest = ("Yes, and we are happy to hear from you.", 900_000);
        let again = ("Now, you just returned from CAVES, a training program in Europe.", 900_000);
        let found = one(&[("You've just returned from CAVE, the training pro...", 900_000), guest, again]);
        assert!(found.suggested_delete.is_empty(), "{found:#?}");
        assert_eq!(reviewed(&found), [(INTERRUPTED, vec![[0, 7], [17, 27]])]);
        assert_eq!(found.said_again().iter().map(|f| (f.from, f.to)).collect::<Vec<_>>(), [(0, 7)]);
        let other = ("Now, you just bought a new camera for the studio.", 900_000);
        let found = one(&[("You've just returned from CAVE, the training pro...", 900_000), guest, other]);
        assert!(found.review.iter().all(|r| r.reason != INTERRUPTED), "{found:#?}");

        let found = one(&[
            ("Minulý týden v pátek vyšla…", 900_000),
            ("GPT-63 Astra…", 900_000),
            ("Astra a lidi.", 900_000),
            ("Minulý týden v pátek vyšla GPT-63 Astra a lidi jásali.", 900_000),
        ]);
        assert_eq!(found.review.iter().map(|r| r.sentences.len()).max(), Some(4), "{found:#?}");
        let found = one(&[("We went down and we lived there for, I slept there five nights.", 900_000)]);
        assert_eq!(reviewed(&found), [(STOPS_SHORT, vec![[3, 7], [8, 12]])]);
        let found =
            one(&[("And perform the mission.", 900_000), ("And the mission was to explore the cave.", 900_000)]);
        assert!(found.review.is_empty() && found.suggested_delete.is_empty(), "{found:#?}");
    }

    /// Recognition ends a sentence at a pause, so the pieces between two attempts can say the opposite of the last one.
    #[test]
    fn a_piece_with_another_number_or_without_the_negation_stays() {
        for (first, middle, last) in [
            (
                "Tenhle mikrofon stojí jen",
                "stojí jen 5 tisíc korun.",
                "Tenhle mikrofon stojí jen 3 tisíc korun a hraje skvěle.",
            ),
            (
                "This camera is",
                "this camera is good for beginners.",
                "This camera is not good for beginners but professionals love it.",
            ),
            (
                "With this app you",
                "you have no limit on length.",
                "With this app you have a limit on length and it costs money.",
            ),
            (
                "Honestly this is",
                "is worth the money.",
                "Honestly this is not worth the money unless you film every day.",
            ),
            ("In this video I", "I use a tripod.", "In this video I never use a tripod because it takes too long."),
            (
                "This camera is",
                "good for beginners.",
                "This camera is not good for beginners but professionals love it.",
            ),
            (
                "For this video you",
                "you need a big light.",
                "For this video you don't need a big light because the window is enough.",
            ),
            ("Na tohle video", "velké světlo.", "Na tohle video nepotřebuješ velké světlo a stačí ti okno."),
            ("This lens costs", "hundred dollars.", "This lens costs 3 hundred dollars and it is worth it."),
            ("Tenhle týden", "vyšla GPT-6.", "Tenhle týden vyšla GPT-62 a lidi jsou nadšení."),
        ] {
            let found = one(&[(first, 900_000), (middle, 900_000), (last, 900_000)]);
            let (from, to) = (first.split(' ').count(), first.split(' ').count() + middle.split(' ').count() - 1);
            assert!(!found.suggested_delete.iter().any(|&[a, b]| a <= to && from < b), "{middle}: {found:#?}");
        }
    }
}
