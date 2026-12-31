//! Writes the tables of the Blood package `nz.unicode` and the answers its tests compare with, both from the Rust
//! crates and the standard library that Nuzky uses. Run it with `build.sh`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use std::path::Path;

use unicode_bidi::{BidiClass, BidiDataSource, BidiInfo, HardcodedBidiData, bidi_class};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{canonical_combining_class, compose, is_combining_mark};
use unicode_script::UnicodeScript;
pub use whatlang::Lang;
use whatlang::Script;

#[allow(dead_code, unused_imports)]
mod linebreak {
    include!(concat!(env!("CRATES"), "/unicode-linebreak-0.1.5/src/shared.rs"));
    include!(concat!(env!("CRATES"), "/unicode-linebreak-0.1.5/src/tables.rs"));
    pub fn pairs() -> &'static [[u8; 44]; 53] {
        &PAIR_TABLE
    }
}

mod trigrams {
    pub struct Trigram(pub char, pub char, pub char);
    pub mod profiles {
        include!(concat!(env!("CRATES"), "/whatlang-0.18.0/src/trigrams/profiles.rs"));
    }
}

const GENERATED: &str = "// Written by reference/reference.rs. Do not edit.\n";

fn all() -> impl Iterator<Item = char> {
    (0..=0x10ffff_u32).filter_map(char::from_u32)
}

fn main() {
    let package = std::env::args().nth(1).expect("the folder of the package");
    let package = Path::new(&package);
    let tables = package.join("tables");
    let write = |name: &str, text: String| std::fs::write(tables.join(name), text).unwrap();
    write("char.blood", char_tables());
    write("normalization.blood", normalization_tables());
    write("linebreak.blood", linebreak_tables());
    write("bidi.blood", bidi_tables());
    write("script.blood", script_tables());
    write("whatlang.blood", whatlang_tables());
    std::fs::write(package.join("answers_tests.blood"), answers()).unwrap();
}

fn array<T: std::fmt::Display>(out: &mut String, visible: &str, name: &str, kind: &str, items: &[T]) {
    writeln!(out, "{visible} const {name}: [{kind}; {}] = [", items.len()).unwrap();
    let mut line = String::from("   ");
    for item in items {
        let item = item.to_string();
        if line.len() + item.len() + 2 > 120 {
            writeln!(out, "{line}").unwrap();
            line = String::from("   ");
        }
        write!(line, " {item},").unwrap();
    }
    writeln!(out, "{line}\n]").unwrap();
}

fn two_stage_table(out: &mut String, name: &str, rest: u16, value: impl Fn(u32) -> u16) {
    let values: Vec<u16> = (0..=0x10ffff).map(value).collect();
    let used = values.iter().rposition(|&v| v != rest).unwrap() + 1;
    let wide = |v: &[u16]| if v.iter().any(|&v| v > 255) { ("u16", 2) } else { ("u8", 1) };
    let built = (3..=9).map(|shift| {
        let size = 1 << shift;
        let mut blocks: HashMap<&[u16], u16> = HashMap::new();
        let (mut index, mut data) = (Vec::new(), Vec::new());
        for block in values[..used.next_multiple_of(size)].chunks(size) {
            let next = blocks.len() as u16;
            index.push(*blocks.entry(block).or_insert_with(|| {
                data.extend_from_slice(block);
                next
            }));
        }
        (index.len() * wide(&index).1 + data.len() * wide(&data).1, shift, index, data)
    });
    let (_, shift, index, data) = built.min_by_key(|t| t.0).unwrap();
    writeln!(out, "priv const {name}_SHIFT: u32 = {shift}").unwrap();
    writeln!(out, "priv const {name}_END: u32 = {}", index.len() << shift).unwrap();
    array(out, "priv", &format!("{name}_INDEX"), wide(&index).0, &index);
    array(out, "priv", &format!("{name}_DATA"), wide(&data).0, &data);
}

fn quoted(text: impl IntoIterator<Item = char>) -> String {
    let mut out = String::from("\"");
    for c in text {
        assert!(!"\"\\$\n".contains(c));
        out.push(c);
    }
    out + "\""
}

const ALPHABETIC: u16 = 1;
const NUMERIC: u16 = 2;
const LOWERCASE: u16 = 4;
const UPPERCASE: u16 = 8;
const CASED: u16 = 16;
const CASE_IGNORABLE: u16 = 32;
const COMBINING_MARK: u16 = 64;

/// What `str::to_lowercase` sees around a final sigma, which the standard library does not make public.
fn sigma_context(c: char) -> u16 {
    let is_final = |before: String| (before + "Σ").to_lowercase().ends_with('ς');
    match (is_final(c.to_string()), is_final(format!("a{c}"))) {
        (true, _) => CASED,
        (false, true) => CASE_IGNORABLE,
        (false, false) => 0,
    }
}

fn char_tables() -> String {
    let mut out = format!("{GENERATED}namespace nz.unicode.char\n\n");
    two_stage_table(&mut out, "FLAGS", 0, |c| {
        char::from_u32(c).map_or(0, |c| {
            let bit = |is: bool, bit: u16| if is { bit } else { 0 };
            bit(c.is_alphabetic(), ALPHABETIC)
                | bit(c.is_numeric(), NUMERIC)
                | bit(c.is_lowercase(), LOWERCASE)
                | bit(c.is_uppercase(), UPPERCASE)
                | bit(is_combining_mark(c), COMBINING_MARK)
                | sigma_context(c)
        })
    });
    let one = |c: char, mut to: Box<dyn Iterator<Item = char>>| match (to.next(), to.next()) {
        (Some(to), None) => Some(to as i32 - c as i32),
        _ => None,
    };
    let deltas = |c: char| (one(c, Box::new(c.to_lowercase())), one(c, Box::new(c.to_uppercase())));
    let known: BTreeSet<_> = all().map(deltas).filter(|&d| d != (Some(0), Some(0))).collect();
    let known: Vec<_> = std::iter::once((Some(0), Some(0))).chain(known).collect();
    let place: HashMap<_, _> = known.iter().enumerate().map(|(i, d)| (*d, i as u16)).collect();
    two_stage_table(&mut out, "CASE", 0, |c| char::from_u32(c).map_or(0, |c| place[&deltas(c)]));
    let shown: Vec<_> = known.iter().map(|(l, u)| format!("({}, {})", l.unwrap_or(0), u.unwrap_or(0))).collect();
    array(&mut out, "priv", "CASE_DELTAS", "(i32, i32)", &shown);
    let several = |to: &dyn Fn(char) -> String| -> Vec<String> {
        let long = all().map(|c| (c, to(c))).filter(|(_, to)| to.chars().count() > 1);
        long.map(|(c, to)| format!("({:#x}, {})", c as u32, quoted(to.chars()))).collect()
    };
    array(&mut out, "priv", "LOWER_SEVERAL", "(u32, str)", &several(&|c| c.to_lowercase().collect()));
    array(&mut out, "priv", "UPPER_SEVERAL", "(u32, str)", &several(&|c| c.to_uppercase().collect()));
    out
}

fn normalization_tables() -> String {
    let mut out = format!("{GENERATED}namespace nz.unicode\n\n");
    two_stage_table(&mut out, "COMBINING_CLASS", 0, |c| {
        char::from_u32(c).map_or(0, |c| canonical_combining_class(c).into())
    });
    let hangul = |c: char| ('\u{ac00}'..='\u{d7a3}').contains(&c);
    let nfd = |c: char| c.nfd().collect::<Vec<_>>();
    let nfkd = |c: char| c.nfkd().collect::<Vec<_>>();
    let mut pool = vec![0_u32];
    let mut places: HashMap<Vec<char>, u16> = HashMap::new();
    let mut place = |to: Vec<char>| {
        *places.entry(to.clone()).or_insert_with(|| {
            let at = pool.len().try_into().unwrap();
            pool.push(to.len() as u32);
            pool.extend(to.iter().map(|&c| c as u32));
            at
        })
    };
    let (mut canonical, mut compatible) = (HashMap::new(), HashMap::new());
    let mut pairs = Vec::new();
    for c in all().filter(|&c| !hangul(c)) {
        let (canon, compat) = (nfd(c), nfkd(c));
        if canon != [c] {
            canonical.insert(c as u32, place(canon.clone()));
        }
        if compat != canon {
            compatible.insert(c as u32, place(compat));
        }
        if canon.len() > 1 && canon.iter().copied().nfc().eq([c]) {
            let (last, start) = canon.split_last().unwrap();
            let start: Vec<char> = start.iter().copied().nfc().collect();
            assert_eq!(compose(start[0], *last), Some(c));
            pairs.push((start[0] as u32, *last as u32, c as u32));
        }
    }
    two_stage_table(&mut out, "CANONICAL", 0, |c| canonical.get(&c).copied().unwrap_or(0));
    two_stage_table(&mut out, "COMPATIBLE", 0, |c| compatible.get(&c).copied().unwrap_or(0));
    array(&mut out, "priv", "DECOMPOSED", "u32", &pool);
    pairs.sort();
    let shown: Vec<_> = pairs.iter().map(|(a, b, c)| format!("({a}, {b}, {c})")).collect();
    array(&mut out, "priv", "COMPOSED", "(u32, u32, u32)", &shown);
    out
}

fn linebreak_tables() -> String {
    let mut out = format!("{GENERATED}namespace nz.unicode.linebreak\n\n");
    two_stage_table(&mut out, "BREAK_CLASS", unicode_linebreak::BreakClass::Unknown as u16, |c| {
        unicode_linebreak::break_property(c) as u16
    });
    array(&mut out, "priv", "PAIR_TABLE", "u8", linebreak::pairs().as_flattened());
    out
}

fn bracket(c: char) -> Option<(char, bool)> {
    HardcodedBidiData.bidi_matched_opening_bracket(c).map(|found| (found.opening, found.is_open))
}

fn bidi_tables() -> String {
    let mut out = format!("{GENERATED}namespace nz.unicode.bidi\n\n");
    two_stage_table(&mut out, "BIDI_CLASS", BidiClass::L as u16, |c| {
        char::from_u32(c).map_or(BidiClass::L, bidi_class) as u16
    });
    let brackets = all().filter_map(|c| bracket(c).map(|(opening, is_open)| (c as u32, opening as u32, is_open)));
    let brackets: Vec<_> = brackets.map(|b| format!("({}, {}, {})", b.0, b.1, b.2)).collect();
    array(&mut out, "priv", "BRACKETS", "(u32, u32, bool)", &brackets);
    out
}

fn script_tables() -> String {
    let mut out = format!("{GENERATED}namespace nz.unicode.script\n\n");
    let mut names = BTreeMap::new();
    for c in all() {
        names.insert(format!("{:?}", c.script()), c.script());
    }
    let names: Vec<_> = names.into_keys().collect();
    out.push_str("/// The `Script` property of a character, as the crate `unicode-script` names it.\n");
    array_of_variants(&mut out, "Script", &names);
    let place: HashMap<_, _> = names.iter().enumerate().map(|(i, name)| (name.clone(), i as u16)).collect();
    two_stage_table(&mut out, "SCRIPT", place["Unknown"], |c| {
        char::from_u32(c).map_or(place["Unknown"], |c| place[&format!("{:?}", c.script())])
    });
    let shown: Vec<_> = names.iter().map(|name| format!(".{name}")).collect();
    array(&mut out, "priv", "SCRIPTS", "Script", &shown);
    out
}

fn array_of_variants(out: &mut String, name: &str, variants: &[String]) {
    writeln!(out, "@derive(Copy, Eq, std.Hash, Show)\npub enum {name} {{").unwrap();
    for variant in variants {
        writeln!(out, "    {variant},").unwrap();
    }
    out.push_str("}\n\n");
}

fn whatlang_tables() -> String {
    use trigrams::profiles::{ARABIC_LANGS, CYRILLIC_LANGS, DEVANAGARI_LANGS, HEBREW_LANGS, LATIN_LANGS};
    let mut out = format!("{GENERATED}namespace nz.unicode.whatlang\n\n");
    let langs: Vec<_> = Lang::all().iter().map(|lang| format!("{lang:?}")).collect();
    out.push_str("/// A language the detector knows, by its ISO 639-3 code.\n");
    array_of_variants(&mut out, "Lang", &langs);
    out.push_str(
        "/// The English name of the language.\npub fn Lang.eng_name(lang: Lang) -> str {\n    match lang {\n",
    );
    for lang in Lang::all() {
        writeln!(out, "        .{lang:?} => {},", quoted(lang.eng_name().chars())).unwrap();
    }
    out.push_str("    }\n}\n\n");
    for (name, script, list) in [
        ("LATIN", Script::Latin, LATIN_LANGS),
        ("CYRILLIC", Script::Cyrillic, CYRILLIC_LANGS),
        ("ARABIC", Script::Arabic, ARABIC_LANGS),
        ("DEVANAGARI", Script::Devanagari, DEVANAGARI_LANGS),
        ("HEBREW", Script::Hebrew, HEBREW_LANGS),
    ] {
        let list: Vec<_> = script.langs().iter().map(|lang| list.iter().find(|(l, _)| l == lang).unwrap()).collect();
        let profiles: Vec<_> = list
            .iter()
            .map(|(lang, trigrams)| {
                assert_eq!(trigrams.len(), 300, "{lang:?}");
                format!("(.{lang:?}, {})", quoted(trigrams.iter().flat_map(|t| [t.0, t.1, t.2])))
            })
            .collect();
        array(&mut out, "priv", &format!("{name}_PROFILES"), "(Lang, str)", &profiles);
    }
    out
}

struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn byte(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    fn text(&mut self, text: &str) {
        text.bytes().for_each(|b| self.byte(b));
        self.byte(0xff);
    }
    fn number(&mut self, number: u64) {
        number.to_le_bytes().into_iter().for_each(|b| self.byte(b));
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % limit
    }
    fn text(&mut self, ranges: &[(u32, u32)], longest: u64) -> String {
        let count = self.below(longest + 1);
        (0..count)
            .filter_map(|_| {
                let (from, to) = ranges[self.below(ranges.len() as u64) as usize];
                char::from_u32(from + self.below(u64::from(to - from) + 1) as u32)
            })
            .collect()
    }
}

const NORMALIZED: &[(u32, u32)] = &[
    (0x61, 0x7a),
    (0x300, 0x345),
    (0x300, 0x36f),
    (0xc0, 0x17f),
    (0x1e00, 0x1fff),
    (0x1100, 0x11ff),
    (0xac00, 0xd7a3),
    (0x591, 0x5ea),
    (0x610, 0x65f),
    (0x900, 0x9ff),
    (0xe30, 0xeff),
    (0xf40, 0xfbc),
    (0x2100, 0x21ff),
    (0x3040, 0x30ff),
    (0x3300, 0x33ff),
    (0xf900, 0xfb4f),
    (0xfb50, 0xffef),
    (0x11300, 0x11357),
    (0x1d15e, 0x1d1ff),
    (0, 0x10ffff),
];
const CASED_TEXT: &[(u32, u32)] = &[
    (0x41, 0x5a),
    (0x3a3, 0x3a3),
    (0x3a3, 0x3a3),
    (0x3a3, 0x3a3),
    (0x20, 0x3a),
    (0xad, 0xad),
    (0xc0, 0x24f),
    (0x300, 0x36f),
    (0x370, 0x52f),
    (0x1c80, 0x1cbf),
    (0x1e00, 0x1fff),
    (0x2160, 0x24ff),
    (0xa640, 0xa7ff),
    (0xfb00, 0xfb17),
    (0x10400, 0x104ff),
    (0, 0x10ffff),
];
const BROKEN: &[(u32, u32)] = &[
    (0x20, 0x20),
    (0x20, 0x7e),
    (0x30, 0x39),
    (0x61, 0x7a),
    (0x9, 0xd),
    (0x85, 0xff),
    (0x300, 0x36f),
    (0x5be, 0x5ea),
    (0xe01, 0xe5b),
    (0x1100, 0x11ff),
    (0x2000, 0x206f),
    (0x200b, 0x200d),
    (0x20a0, 0x20cf),
    (0x3000, 0x30ff),
    (0x4e00, 0x4e20),
    (0xac00, 0xac40),
    (0xff01, 0xff9f),
    (0x1f1e6, 0x1f1ff),
    (0x1f3fb, 0x1f3ff),
    (0x1f440, 0x1f4ff),
    (0, 0x10ffff),
];
const DIRECTED: &[(u32, u32)] = &[
    (0x61, 0x7a),
    (0x30, 0x39),
    (0x20, 0x20),
    (0x21, 0x2f),
    (0x28, 0x29),
    (0x5b, 0x5d),
    (0x9, 0xd),
    (0xa0, 0xad),
    (0x300, 0x30f),
    (0x5d0, 0x5ea),
    (0x5d0, 0x5ea),
    (0x5b0, 0x5c7),
    (0x600, 0x64a),
    (0x627, 0x64a),
    (0x660, 0x669),
    (0x6f0, 0x6f9),
    (0x200b, 0x200f),
    (0x2028, 0x202e),
    (0x202a, 0x202e),
    (0x2066, 0x2069),
    (0x2066, 0x2069),
    (0x20a0, 0x20bf),
    (0x2329, 0x232a),
    (0x3008, 0x3011),
    (0x10a00, 0x10a40),
    (0x1e900, 0x1e95f),
    (0, 0x10ffff),
];

const SAID: &[&str] = &[
    "Dneska vám ukážu nové místo kousek od centra, kam jsme vzali celou rodinu na oběd.",
    "Dnes jsme nasli uplne nove misto kousek od centra a hned jsme tam vzali celou rodinu.",
    "Today I will show you a new place near the centre where we took the whole family for lunch.",
    "Dnes vám ukážem nové miesto neďaleko centra, kam sme vzali celú rodinu na obed.",
    "Heute zeige ich euch einen Ort in der Nähe des Zentrums, den fast niemand kennt.",
    "Aujourd'hui je vous montre un nouvel endroit près du centre où nous avons déjeuné.",
    "Hoy os enseño un sitio nuevo cerca del centro donde comimos con toda la familia mañana.",
    "Hoje vou mostrar um lugar novo perto do centro onde não levámos a família para almoçar.",
    "Oggi vi mostro un posto nuovo vicino al centro dove abbiamo portato tutta la famiglia perché è così.",
    "Dzisiaj pokażę wam nowe miejsce blisko centrum, gdzie zabraliśmy całą rodzinę na obiad.",
    "Danes vam bom pokazal nov kraj blizu središča, kamor smo peljali vso družino na kosilo.",
    "Danas ću vam pokazati novo mjesto blizu centra gdje smo odveli cijelu obitelj na ručak.",
    "Ma mutatok nektek egy új helyet a központ közelében, ahová az egész családot elvittük.",
    "Astăzi vă arăt un loc nou lângă centru unde am dus toată familia la prânz.",
    "Bugün size merkeze yakın, bütün aileyi öğle yemeğine götürdüğümüz yeni bir yer göstereceğim.",
    "Idag ska jag visa er ett nytt ställe nära centrum där vi åt lunch med hela familjen.",
    "I dag vil jeg vise jer et nyt sted tæt på centrum, hvor vi spiste frokost på søndag.",
    "Tänään näytän teille uuden paikan lähellä keskustaa, jonne veimme koko perheen lounaalle.",
    "Vandaag laat ik jullie een nieuwe plek zien dicht bij het centrum waar we hebben geluncht.",
    "Hôm nay tôi sẽ chỉ cho các bạn một địa điểm mới gần trung tâm nơi chúng tôi ăn trưa.",
    "Hari ini saya akan menunjukkan tempat baru di dekat pusat kota tempat kami makan siang.",
    "Šiandien parodysiu jums naują vietą netoli centro, kur nusivežėme visą šeimą pietų.",
    "Šodien es jums parādīšu jaunu vietu netālu no centra, kur aizvedām visu ģimeni.",
    "Täna näitan teile uut kohta kesklinna lähedal, kuhu viisime terve pere lõunale.",
    "Hodiaŭ mi montros al vi novan lokon proksime de la centro, kie ni ĉiuj tagmanĝis.",
    "Сегодня я покажу вам новое место рядом с центром, куда мы привезли всю семью на обед.",
    "Сьогодні я покажу вам нове місце біля центру, куди ми привезли всю родину на обід.",
    "Сёння я пакажу вам новае месца каля цэнтра, куды мы прывезлі ўсю сям'ю на абед.",
    "Днес ще ви покажа ново място близо до центъра, където заведохме цялото семейство на обяд.",
    "Данас ћу вам показати ново место близу центра где смо одвели целу породицу на ручак.",
    "Денес ќе ви покажам ново место блиску до центарот каде што го однесовме целото семејство.",
    "Σήμερα θα σας δείξω ένα νέο μέρος κοντά στο κέντρο όπου φάγαμε με όλη την οικογένεια.",
    "היום אראה לכם מקום חדש ליד המרכז שלקחנו אליו את כל המשפחה לארוחת צהריים",
    "הייַנט וועל איך אייַך ווייַזן אַ נייַעם אָרט לעבן דעם צענטער",
    "سأريكم اليوم مكانا جديدا بالقرب من المركز حيث أخذنا العائلة كلها لتناول الغداء",
    "امروز جای جدیدی نزدیک مرکز شهر به شما نشان می دهم که همه خانواده را به ناهار بردیم",
    "آج میں آپ کو مرکز کے قریب ایک نئی جگہ دکھاؤں گا جہاں ہم پورے خاندان کو لے گئے",
    "आज मैं आपको केंद्र के पास एक नई जगह दिखाऊंगा जहाँ हम पूरे परिवार को ले गए",
    "आज मी तुम्हाला केंद्राजवळ एक नवीन जागा दाखवणार आहे जिथे आम्ही जेवलो",
    "आज म तपाईंलाई केन्द्र नजिकै एउटा नयाँ ठाउँ देखाउनेछु जहाँ हामीले खाना खायौं",
    "今天 我 给 大家 看 市中心 附近 的 一个 新 地方",
    "今日は 中心部の 近くに ある 新しい 場所を 見せます カメラ",
    "오늘은 시내 근처에 있는 새로운 곳을 보여 드리겠습니다",
    "วันนี้ ผมจะ พาไป ดู ที่ใหม่ ใกล้ ใจกลาง เมือง",
    "დღეს გაჩვენებთ ახალ ადგილს ცენტრთან ახლოს",
    "Այսօր ձեզ ցույց կտամ մի նոր վայր կենտրոնի մոտ",
    "ዛሬ ከመሃል አጠገብ አዲስ ቦታ አሳያችኋለሁ",
    "iPhone 17 Pro Max versus Samsung Galaxy S26 Ultra, 4K 60 fps!",
    "a i o ok hm ne jo by to é ü ß ж ы 1 2 3 ...",
];

const BLOCK: u32 = 0x1000;
const BATCHES: u64 = 64;

fn blocks(out: &mut String, name: &str, answer: impl Fn(&mut Fnv1a, char)) {
    let hashes: Vec<_> = (0..0x110000 / BLOCK)
        .map(|block| {
            let mut hash = Fnv1a::new();
            (block * BLOCK..(block + 1) * BLOCK).filter_map(char::from_u32).for_each(|c| answer(&mut hash, c));
            format!("{:#x}", hash.0)
        })
        .collect();
    array(out, "pub", name, "u64", &hashes);
}

fn batches(out: &mut String, name: &str, count: u64, answer: impl Fn(&mut Fnv1a, &mut SplitMix64)) {
    let hashes: Vec<_> = (0..BATCHES)
        .map(|batch| {
            let (mut hash, mut random) = (Fnv1a::new(), SplitMix64(batch));
            (0..count).for_each(|_| answer(&mut hash, &mut random));
            format!("{:#x}", hash.0)
        })
        .collect();
    array(out, "pub", name, "u64", &hashes);
}

fn detected(hash: &mut Fnv1a, text: &str) {
    match whatlang::detect(text) {
        Some(found) => {
            hash.text(found.lang().eng_name());
            hash.text(found.script().name());
            hash.number(found.confidence().to_bits());
        }
        None => hash.byte(0),
    }
}

fn answers() -> String {
    let mut out = format!("{GENERATED}namespace nz.unicode.answers\n\n");
    for (name, ranges) in
        [("NORMALIZED", NORMALIZED), ("CASED_TEXT", CASED_TEXT), ("BROKEN", BROKEN), ("DIRECTED", DIRECTED)]
    {
        let ranges: Vec<_> = ranges.iter().map(|(from, to)| format!("({from:#x}, {to:#x})")).collect();
        array(&mut out, "pub", name, "(u32, u32)", &ranges);
    }
    array(&mut out, "pub", "SAID", "str", &SAID.iter().map(|said| quoted(said.chars())).collect::<Vec<_>>());
    blocks(&mut out, "CHARS", |hash, c| {
        let is = [
            c.is_alphabetic(),
            c.is_numeric(),
            c.is_lowercase(),
            c.is_uppercase(),
            c.is_alphanumeric(),
            c.is_whitespace(),
            c.is_control(),
            is_combining_mark(c),
        ];
        hash.byte(is.iter().enumerate().map(|(i, &is)| u8::from(is) << i).sum());
    });
    blocks(&mut out, "CASES", |hash, c| {
        hash.text(&c.to_lowercase().to_string());
        hash.text(&c.to_uppercase().to_string());
    });
    batches(&mut out, "CASED_TEXTS", 200, |hash, random| {
        let text = random.text(CASED_TEXT, 12);
        hash.text(&text.to_lowercase());
        hash.text(&text.to_uppercase());
    });
    blocks(&mut out, "TRIMMED", |hash, c| {
        let text = format!("{c} a{c}b {c}");
        hash.text(text.trim());
        hash.text(text.trim_start());
        hash.text(text.trim_end());
        text.split_whitespace().for_each(|word| hash.text(word));
    });
    let normalized = |hash: &mut Fnv1a, text: &str| {
        hash.text(&text.nfd().to_string());
        hash.text(&text.nfkd().to_string());
        hash.text(&text.nfc().to_string());
        hash.text(&text.nfkc().to_string());
    };
    blocks(&mut out, "NORMAL_FORMS", |hash, c| normalized(hash, &c.to_string()));
    batches(&mut out, "NORMAL_TEXTS", 200, |hash, random| normalized(hash, &random.text(NORMALIZED, 12)));
    let broken = |hash: &mut Fnv1a, text: &str| {
        for (at, kind) in unicode_linebreak::linebreaks(text) {
            hash.number(at as u64);
            hash.byte(u8::from(kind == unicode_linebreak::BreakOpportunity::Mandatory));
        }
    };
    blocks(&mut out, "BREAK_CLASSES", |hash, c| {
        hash.byte(unicode_linebreak::break_property(c as u32) as u8);
        broken(hash, &format!("a{c}b 1{c}2"));
    });
    batches(&mut out, "BROKEN_TEXTS", 200, |hash, random| broken(hash, &random.text(BROKEN, 24)));
    blocks(&mut out, "BIDI_CLASSES", |hash, c| {
        hash.byte(bidi_class(c) as u8);
        if let Some((opening, is_open)) = bracket(c) {
            hash.number(opening as u64);
            hash.byte(u8::from(is_open));
        }
    });
    batches(&mut out, "DIRECTED_TEXTS", 400, |hash, random| {
        let text = random.text(DIRECTED, 40);
        for level in [None, Some(unicode_bidi::Level::ltr()), Some(unicode_bidi::Level::rtl())] {
            let info = BidiInfo::new(&text, level);
            for paragraph in &info.paragraphs {
                hash.number(paragraph.range.start as u64);
                hash.number(paragraph.range.end as u64);
                hash.byte(paragraph.level.number());
            }
            info.levels.iter().for_each(|level| hash.byte(level.number()));
            info.original_classes.iter().for_each(|&class| hash.byte(class as u8));
        }
    });
    blocks(&mut out, "SCRIPT_NAMES", |hash, c| hash.text(&format!("{:?}", c.script())));
    blocks(&mut out, "DETECTED_CHARS", |hash, c| detected(hash, &c.to_string()));
    batches(&mut out, "DETECTED_TEXTS", 100, |hash, random| {
        let mut text = String::new();
        for _ in 0..random.below(4) + 1 {
            let words: Vec<_> = SAID[random.below(SAID.len() as u64) as usize].split(' ').collect();
            for _ in 0..random.below(12) + 1 {
                text.push_str(words[random.below(words.len() as u64) as usize]);
                text.push(' ');
            }
        }
        detected(hash, &text);
    });
    out
}
