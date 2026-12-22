//! Which words belong together on screen: how much a caption loses when it ends between two words. A preposition holds
//! on to its noun, a number to its unit, a negation to its verb and a Czech enclitic to the word before it, while a
//! comma, a pause or a new clause is where a reader expects the next caption.

use crate::Word;

/// The language whose small words are known. Any other is split by punctuation, pauses and short words alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    /// Czech and Slovak, whose small words work alike.
    Czech,
    Other,
}

/// What a small word does to the words around it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Says nothing without the next word: "to", "my", "not", "v", "každý".
    Leads,
    /// Starts a clause: "because", "že".
    Opens,
    /// The subject before its verb: "I", "já".
    Subject,
    /// A verb that needs another: "have", "will", "můžu".
    Helps,
    /// Leans on the word before it: "ago", "se", "jsem".
    Follows,
    /// Colours the word after it: "really", "úplně".
    Modifies,
    Plain,
}

const LEADS_TO_NEXT: i32 = 160;
/// A preposition before "the" or "můj": the break before the noun is the worse one.
const LEADS_TO_SMALL: i32 = 90;
const OPENS_NEXT: i32 = 160;
const SUBJECT_AND_VERB: i32 = 110;
const HELPS_NEXT: i32 = 60;
const MODIFIES_NEXT: i32 = 70;
const LEANS_BACK: i32 = 110;
const NUMBER_AND_UNIT: i32 = 260;
/// Inside "10 až 15 procent", on top of what else holds the words together: only a limit of words or characters parts it,
/// and then the number still stays with its unit.
const RANGE: i32 = 1_000;
const NAME: i32 = 130;
const SHORT_WORD: i32 = 60;
const PLAIN: i32 = 20;
const BEFORE_CLAUSE: i32 = -35;
const AFTER_COMMA: i32 = -90;
const BEFORE_UNMARKED_SENTENCE: i32 = -120;
const BEFORE_CAPITAL: i32 = -20;
/// A pause of 10 ms takes a point off, up to this many.
const MOST_FOR_PAUSE: i64 = 45;
/// From here on a capital after a pause starts a sentence rather than a name.
const LONG_PAUSE: i32 = 30;

const ENGLISH: [(Role, &str); 6] = [
    (
        Role::Leads,
        "a an the my your his our their its this these those some any every each no not of in on at to for from with by \
         about into onto over under between through during without within against before after as than per via like zero one two three four five six seven eight nine ten twenty fifty hundred \
         thousand million few many much another other same whole first last next best new old big small good bad great \
         little own right-hand mr mrs don't doesn't didn't won't can't couldn't wouldn't shouldn't isn't aren't wasn't \
         weren't haven't hasn't hadn't cannot",
    ),
    (
        Role::Opens,
        "and but or so because if when while where who which what why how that although since until unless whether",
    ),
    (
        Role::Subject,
        "i you he she it we they there i'm i've i'll i'd you're you've you'll you'd he's she's it's it'll we're we've \
         we'll we'd they're they've they'll they'd that's there's here's what's let's",
    ),
    (
        Role::Helps,
        "is are was were am be been have has had do does did will would can could should must may might gonna wanna \
         going want need get got make",
    ),
    (Role::Follows, "ago too me him her them us enough myself yourself itself themselves"),
    (Role::Modifies, "very really most more only just even never always still quite pretty almost"),
];

const CZECH: [(Role, &str); 6] = [
    (
        Role::Leads,
        "v ve na do z ze s k ke ku o u po při pro za před přes bez od ode podle kolem okolo mezi nad pod proti kvůli díky \
         během místo skrz včetně vedle mimo kromě vůči můj moje mého mém mou moji mých mým tvůj tvoje tvou svůj svoje \
         svou svého svých svému svým náš naše naší našich našem váš vaše vaší vašich jeho její jejich ten ta to toho tomu \
         tom té tu těch těm tento tato toto tenhle tahle tohle tyhle každý každá každé každou nějaký nějaká nějaké \
         nějakou žádný žádná žádné žádnou jeden jedna jedno jednu dva dvě tři čtyři pět šest sedm osm devět deset sto \
         tisíc milion pár ne ani celý celá celé celou první další poslední nový nová nové velký velká velké dobrý dobrá dobré \
         pre cez podľa medzi môj moja nie",
    ),
    (
        Role::Opens,
        "a i ale že aby když protože nebo jestli jestliže pokud kdyby zda než co kdo kde kdy kam kudy jak jaký jaká jaké \
         proč který která které kteří kterou kterého kterých kterým takže tak proto potom pak jako až dokud přestože \
         keď pretože lebo alebo ako čo prečo ktorý ktorá ktoré ktorí",
    ),
    (Role::Subject, "já ty on ona ono my vy oni ja ony"),
    (
        Role::Helps,
        "je jsou byl byla bylo byli bude budu budeš budeme budete budou mám máš má máme máte mají měl měla měli můžu můžeš \
         může můžeme můžete mohou musím musíš musí musíme musíte chci chceš chce chceme chcete není nejsem nejsou nemám \
         nemáš nemá nemáme nemůžu nemůžeš nemůže nemusím nemusíš nemusí nechci nebyl nebyla nebylo nebude nebudu začal \
         začala jde sú môžem môžeš môže",
    ),
    (
        Role::Follows,
        "se si jsem jsi jsme jste bych bys by bychom byste mi ti mu ho ji jí mě tě nás vás nám vám jim li totiž však prý \
         sis ses sa som sme ste",
    ),
    (
        Role::Modifies,
        "nikdy vždy mnohem velmi úplně fakt opravdu příliš docela strašně hrozně jen jenom pouze víc více nejvíc méně nejen \
         pořád skoro hodně moc veľmi",
    ),
];

/// Pairs that read as one word whatever their own words do.
const PAIRS: &str = "kind of|sort of|lot of|because of|out of|instead of|such as|each other|right now|as well|you know|\
                     i mean|so much|so many|as much|as many|at all|no one|se mnou|se sebou|a tak|tak jo|co nejvíc|co nejvíce";

const WEAK_ENGLISH: &str = "probably maybe actually basically literally obviously definitely certainly perhaps anyway well \
     okay yeah yes today here then again also somehow someone somebody something somewhere everyone everybody everything \
     anyone anybody anything thing things stuff people guys whatever kind sort feel feels feeling felt think thinks \
     thinking thought know knows knowing knew wonder wondering wondered mean means said says saying tell telling talk \
     talking look looks looking come comes coming goes went gone doing done making made take takes taking took give \
     gives giving gave keep keeps keeping kept start started trying tried paying getting walk being having around above \
     below along together almost already later since";

const WEAK_CZECH: &str = "třeba možná asi vlastně prostě určitě samozřejmě nějak někdo něco někde někdy někoho nikdo nikoho \
     všichni všechno všechny všem každopádně tady tam teď teďka dneska dnes včera zase znovu potom později trochu trošku \
     jasně dobře dobrý jinak jenže hlavně právě stejně zatím věc věci lidi lidé lidí člověk myslím myslíš myslel říct \
     říkám říká říkal řekl řekla vím víš víte vědět dělat dělám dělá dělal udělat udělal jít jdeme šel přišel vypadá \
     mohli mohl mohla měli chtěl chtěla dát dal dala vzít vzal nechat začít takhle takový taková takové tím tomhle";

const DASHES: [&str; 3] = ["-", "–", "—"];

fn core(text: &str) -> String {
    text.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().replace('’', "'")
}

fn role_in(lists: &[(Role, &str)], word: &str) -> Role {
    lists.iter().find(|(_, list)| list.split_whitespace().any(|w| w == word)).map_or(Role::Plain, |(role, _)| *role)
}

fn starts_upper(text: &str) -> bool {
    text.trim_start_matches(|c: char| !c.is_alphanumeric()).starts_with(char::is_uppercase)
}

fn has_digit(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit())
}

pub(crate) fn ends_sentence(text: &str) -> bool {
    closed(text).ends_with(['.', '!', '?', '…'])
}

fn ends_clause(text: &str) -> bool {
    closed(text).ends_with([',', ';', ':', '–', '—'])
}

fn closes(text: &str) -> bool {
    ends_sentence(text) || ends_clause(text) && !DASHES.contains(&text.trim())
}

fn closed(text: &str) -> &str {
    text.trim_end().trim_end_matches(['"', '\'', '”', '“', '’', '»', '«', ')', ']'])
}

impl Language {
    /// The language of `texts`, known by its small words, which make up a third and more of ordinary speech.
    pub fn of<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        let (mut words, mut english, mut czech) = (0, 0, 0);
        for word in texts.flat_map(str::split_whitespace).map(core) {
            words += 1;
            english += usize::from(role_in(&ENGLISH, &word) != Role::Plain);
            czech += usize::from(role_in(&CZECH, &word) != Role::Plain);
        }
        match (english.max(czech) * 5 >= words.max(1), english >= czech) {
            (false, _) => Self::Other,
            (true, true) => Self::English,
            (true, false) => Self::Czech,
        }
    }

    fn role(self, word: &str) -> Role {
        match self {
            Self::English => role_in(&ENGLISH, word),
            Self::Czech => role_in(&CZECH, word),
            Self::Other => Role::Plain,
        }
    }

    /// Whether `text` names a number worth remembering, unlike "one" or "dva".
    pub(crate) fn is_number(self, text: &str) -> bool {
        let numbers = match self {
            Self::English => {
                "zero three four five six seven eight nine ten twenty thirty forty fifty hundred thousand million billion"
            }
            Self::Czech => {
                "nula nulu tři čtyři pět šest sedm osm devět deset dvacet třicet padesát sto tisíc milion milionů miliarda"
            }
            Self::Other => "",
        };
        numbers.split_whitespace().any(|n| n == core(text))
    }

    /// The ranges and choices of numbers in `texts` as inclusive runs of words, from the first number to the unit after
    /// the last: "10 až 15 procent", "od pěti do 10 minut" from "pěti", "two or three days", "between 5 and 10".
    pub(crate) fn number_ranges(self, texts: &[&str]) -> Vec<(usize, usize)> {
        let counts = match self {
            Self::English => {
                "one two eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen sixty seventy \
                 eighty ninety"
            }
            Self::Czech => {
                "jeden jedna jedno jednu dva dvě dvou tří čtyř pěti šesti sedmi osmi devíti deseti jedenáct dvanáct třináct \
                 čtrnáct patnáct patnácti šestnáct sedmnáct osmnáct devatenáct šedesát sedmdesát osmdesát devadesát stě \
                 dvaceti třiceti čtyřicet padesáti sta set stovky tisíce tisíců miliony milióny"
            }
            Self::Other => "",
        };
        let number = |i: usize| {
            texts.get(i).is_some_and(|text| {
                let word = core(text);
                text.trim_start().starts_with(|c: char| !c.is_alphabetic()) && has_digit(text)
                    || !word.is_empty() && (self.is_number(text) || counts.split_whitespace().any(|n| n == word))
            })
        };
        let last_of =
            |from: usize| (from..texts.len()).take_while(|&i| number(i) && (i == from || !closes(texts[i - 1]))).last();
        let joins = |first: usize, i: usize| {
            let Some(text) = texts.get(i) else { return false };
            let before = first.checked_sub(1).map(|i| core(texts[i])).unwrap_or_default();
            match (self, core(text).as_str()) {
                (_, "") => DASHES.contains(&text.trim()),
                (Self::English, "to" | "or") | (Self::Czech, "až" | "nebo" | "či" | "alebo") => true,
                (Self::English, "and") => before == "between",
                (Self::Czech, "do") => before == "od",
                (Self::Czech, "a") => before == "mezi",
                _ => false,
            }
        };
        let mut ranges = Vec::new();
        let mut i = 0;
        while i < texts.len() {
            let Some(first) = last_of(i) else {
                i += 1;
                continue;
            };
            let end = (!closes(texts[first]) && joins(i, first + 1)).then(|| last_of(first + 2)).flatten();
            let Some(end) = end else {
                i = first + 1;
                continue;
            };
            let unit = !closes(texts[end])
                && texts.get(end + 1).is_some_and(|text| match core(text).as_str() {
                    "" => ["%", "€", "$", "°"].contains(&text.trim_end_matches(['.', ',', '!', '?'])),
                    word => self.role(word) == Role::Plain,
                });
            ranges.push((i, end + usize::from(unit)));
            i = end + 1 + usize::from(unit);
        }
        ranges
    }

    /// Whether `text` inside a sentence reads as a name: a capital, in a language that gives one to few other words there.
    pub(crate) fn is_name(self, text: &str) -> bool {
        self != Self::Other
            && starts_upper(text)
            && core(text).chars().count() > 1
            && !self.is_weak(text)
            && !core(text).starts_with("i'")
    }

    /// Whether `text` says too little to stand out in a caption, however loud: a small word or one that only fills or
    /// softens a sentence.
    pub(crate) fn is_weak(self, text: &str) -> bool {
        let word = core(text);
        let weak = match self {
            Self::English => WEAK_ENGLISH,
            Self::Czech => WEAK_CZECH,
            Self::Other => "",
        };
        self.role(&word) != Role::Plain || weak.split_whitespace().any(|w| w == word)
    }
}

/// What ending a caption after each word but the last costs: below zero is a good place, 100 and more a bad one.
/// `cuts` are the times the picture was cut at, where a pause may have gone.
pub(crate) fn break_costs(words: &[&Word], cuts: &[i64], language: Language) -> Vec<i32> {
    let cores: Vec<String> = words.iter().map(|w| core(&w.text)).collect();
    let mut roles: Vec<Role> = cores.iter().map(|w| language.role(w)).collect();
    let mut part_of_name = vec![false; words.len()];
    for i in 1..words.len() {
        let before = words[i - 1].text.trim();
        part_of_name[i] =
            has_digit(&words[i].text) && roles[i - 1] == Role::Plain && before.contains(char::is_uppercase);
        if has_digit(before) && starts_upper(&words[i].text) && !ends_sentence(before) {
            roles[i] = Role::Plain;
        }
    }
    let mut costs = Vec::with_capacity(words.len());
    let mut clause_open = true;
    for i in 0..words.len().saturating_sub(1) {
        let (word, next) = (words[i].text.trim(), words[i + 1].text.trim());
        let (role, next_role) = (roles[i], roles[i + 1]);
        clause_open = role == Role::Opens || (role == Role::Follows && clause_open);
        let cut = cuts.iter().any(|&at| words[i].start_us < at && at <= words[i + 1].start_us);
        let gap = if cut { MOST_FOR_PAUSE } else { (words[i + 1].start_us - words[i].end_us) / 10_000 };
        let pause = gap.clamp(0, MOST_FOR_PAUSE) as i32;
        let small = next_role != Role::Plain;
        let last = i + 2 == words.len() || ends_clause(next);
        let pair = PAIRS.split('|').any(|p| p.split_once(' ') == Some((&cores[i], &cores[i + 1])));
        let cost = if ends_clause(word) {
            AFTER_COMMA
        } else if has_digit(word) && !small && (!part_of_name[i] || starts_upper(next)) {
            NUMBER_AND_UNIT
        } else if starts_upper(next)
            && !cores[i + 1].starts_with("i'")
            && cores[i + 1] != "i"
            && (small || (pause >= LONG_PAUSE && role != Role::Leads && !starts_upper(word)))
        {
            BEFORE_UNMARKED_SENTENCE
        } else if pair {
            LEADS_TO_NEXT
        } else if next_role == Role::Follows || (last && small && role != Role::Leads && next_role != Role::Opens) {
            LEANS_BACK
        } else if part_of_name[i + 1] {
            NUMBER_AND_UNIT
        } else if role == Role::Plain && !small && word.contains(char::is_uppercase) && starts_upper(next) {
            NAME
        } else {
            match role {
                Role::Leads if cores[i + 1] == "of" => PLAIN,
                Role::Leads | Role::Opens if small => LEADS_TO_SMALL,
                Role::Leads => LEADS_TO_NEXT,
                Role::Opens => OPENS_NEXT,
                Role::Follows if clause_open => SUBJECT_AND_VERB,
                _ if next_role == Role::Opens => BEFORE_CLAUSE,
                Role::Subject => SUBJECT_AND_VERB,
                Role::Helps => HELPS_NEXT,
                Role::Modifies if small => PLAIN,
                Role::Modifies => MODIFIES_NEXT,
                Role::Plain if language == Language::Other && !has_digit(word) && cores[i].chars().count() <= 3 => {
                    SHORT_WORD
                }
                Role::Follows | Role::Plain if small => PLAIN / 2,
                Role::Follows | Role::Plain if starts_upper(next) && !starts_upper(word) => BEFORE_CAPITAL,
                Role::Follows | Role::Plain => PLAIN,
            }
        };
        costs.push(cost - pause);
    }
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    for (first, last) in language.number_ranges(&texts) {
        for cost in &mut costs[first..last] {
            *cost += RANGE;
        }
    }
    costs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_of_numbers_runs_from_the_first_to_the_unit() {
        let found = |language: Language, text: &str| -> Vec<String> {
            let words: Vec<&str> = text.split_whitespace().collect();
            language.number_ranges(&words).iter().map(|&(a, b)| words[a..=b].join(" ")).collect()
        };
        for (text, ranges) in [
            ("ušetříte 10 až 15 procent nákladů", vec!["10 až 15 procent"]),
            ("trvá to od 5 do 10 minut.", vec!["5 do 10 minut."]),
            ("vyjde to na 10 000 až 15 000 korun a dost", vec!["10 000 až 15 000 korun"]),
            ("za dva nebo tři dny", vec!["dva nebo tři dny"]),
            ("mezi 5 a 10 lidmi", vec!["5 a 10 lidmi"]),
            ("stojí dva nebo tři tisíce korun", vec!["dva nebo tři tisíce korun"]),
            ("10 – 15 procent", vec!["10 – 15 procent"]),
            ("stálo to 10, až 15 lidí přišlo", vec![]),
            ("mám 3 psy a 2 kočky", vec![]),
            ("zhruba 10 až 15 % nákladů", vec!["10 až 15 %"]),
            ("za dvě stě až tři sta korun", vec!["dvě stě až tři sta korun"]),
            ("jdu do 10 obchodů", vec![]),
        ] {
            assert_eq!(found(Language::Czech, text), ranges, "{text}");
        }
        for (text, ranges) in [
            ("it takes 10 to 15 percent of it", vec!["10 to 15 percent"]),
            ("two or three days later", vec!["two or three days"]),
            ("about fifteen to twenty minutes", vec!["fifteen to twenty minutes"]),
            ("between 5 and 10 people came", vec!["5 and 10 people"]),
            ("I have 5 and 10 is enough", vec![]),
            ("I went to 3 shops", vec![]),
            ("I need 20 to do it", vec![]),
        ] {
            assert_eq!(found(Language::English, text), ranges, "{text}");
        }
    }
}
