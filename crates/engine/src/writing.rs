//! How languages write words and sentences. Chinese and Japanese put no spaces between words: Nuzky takes such text
//! by its phrases, a few characters a reader takes in at once, wherever it takes other text by its words. Where they end
//! is told by the models of BudouX (<https://github.com/google/budoux>, Apache-2.0, `assets/phrases`).

use std::collections::HashMap;
use std::sync::OnceLock;

/// Chinese characters and kana, with their punctuation: writing that puts no spaces between words.
pub fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{2e80}'..='\u{312f}' | '\u{31a0}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{ff01}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

/// Whether a space stands between two words said after each other.
pub fn spaced(before: &str, after: &str) -> bool {
    let (Some(last), Some(first)) = (before.chars().next_back(), after.chars().next()) else { return false };
    !is_cjk(last) && !is_cjk(first)
}

/// Words as they are written after each other, with spaces only where their writing has them.
pub fn join<S: AsRef<str>>(words: impl IntoIterator<Item = S>) -> String {
    let mut text = String::new();
    for word in words {
        let word = word.as_ref();
        if spaced(&text, word) {
            text.push(' ');
        }
        text.push_str(word);
    }
    text
}

/// The words of `text`, and its phrases where it is written without spaces. Joined again they are the same text, but for
/// the spaces at its ends and repeated ones.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().flat_map(|word| {
        let mut from = 0;
        let ends = phrase_ends(word).into_iter().chain([word.len()]);
        ends.map(move |end| &word[std::mem::replace(&mut from, end)..end])
    })
}

/// Chinese `text` in simplified characters. Whisper writes some sentences in traditional ones, in one video too; most
/// traditional characters have one simplified form, by OpenCC (<https://github.com/BYVoid/OpenCC>, Apache-2.0).
pub fn simplified(text: &str) -> String {
    static FORMS: OnceLock<HashMap<char, char>> = OnceLock::new();
    let forms = FORMS.get_or_init(|| {
        let pairs: Vec<char> = include_str!("../../../assets/phrases/simplified.txt").trim_end().chars().collect();
        pairs.as_chunks::<2>().0.iter().map(|&[traditional, simplified]| (traditional, simplified)).collect()
    });
    text.chars().map(|c| *forms.get(&c).unwrap_or(&c)).collect()
}

/// How many letters as wide as the Latin ones `text` is about: a Chinese or Japanese one takes the place of two.
pub fn letters_wide(text: &str) -> usize {
    text.chars().map(|c| if continues(c) { 0 } else { 1 + usize::from(is_cjk(c)) }).sum()
}

/// `text` without the quotes and brackets that close it.
pub fn closed(text: &str) -> &str {
    text.trim_end()
        .trim_end_matches(['"', '\'', '”', '“', '’', '»', '«', ')', ']', '」', '』', '）', '］', '】', '》', '〉'])
}

/// A full stop, a question or exclamation mark or an ellipsis ends `text`, perhaps inside quotes or brackets.
pub fn ends_sentence(text: &str) -> bool {
    closed(text).ends_with(['.', '!', '?', '…', '。', '！', '？', '．', '｡', '؟', '۔', '।', '॥', '։', '።', '។', '။'])
}

/// A comma, a colon or a dash ends `text`.
pub fn ends_clause(text: &str) -> bool {
    closed(text).ends_with([',', ';', ':', '–', '—', '、', '，', '；', '：', '،', '؛'])
}

type Scores = HashMap<String, i32>;

struct Model {
    groups: HashMap<String, Scores>,
    total: i32,
}

impl Model {
    fn of(text: &str) -> Option<&'static Self> {
        static MODELS: [OnceLock<Model>; 2] = [const { OnceLock::new() }; 2];
        let kana = |c| matches!(c, '\u{3041}'..='\u{30ff}');
        let (at, json) = if text.chars().any(kana) {
            (0, include_str!("../../../assets/phrases/ja.json"))
        } else if text.chars().any(is_cjk) {
            (1, include_str!("../../../assets/phrases/zh.json"))
        } else {
            return None;
        };
        Some(MODELS[at].get_or_init(|| {
            let groups: HashMap<String, Scores> = serde_json::from_str(json).expect("a bundled phrase model is valid");
            let total = groups.values().flat_map(HashMap::values).sum();
            Model { groups, total }
        }))
    }

    fn score(&self, group: &str, part: &str) -> i32 {
        self.groups.get(group).and_then(|scores| scores.get(part)).copied().unwrap_or(0)
    }
}

/// Where the phrases of `text`, which holds no spaces, end, in bytes and without its own end.
pub fn phrase_ends(text: &str) -> Vec<usize> {
    let Some(model) = Model::of(text) else { return Vec::new() };
    let at: Vec<(usize, char)> = text.char_indices().collect();
    let part = |from: isize, len: usize| -> &str {
        let Ok(from) = usize::try_from(from) else { return "" };
        if from + len > at.len() {
            return "";
        }
        &text[at[from].0..at.get(from + len).map_or(text.len(), |(byte, _)| *byte)]
    };
    let ends = (1..at.len()).filter(|&i| {
        let (before, c) = (at[i - 1].1, at[i].1);
        if continues(c) || opens(before) || closes(c) || !is_cjk(before) && !is_cjk(c) {
            return false;
        }
        let i = i as isize;
        let found = model.score("UW1", part(i - 3, 1))
            + model.score("UW2", part(i - 2, 1))
            + model.score("UW3", part(i - 1, 1))
            + model.score("UW4", part(i, 1))
            + model.score("UW5", part(i + 1, 1))
            + model.score("UW6", part(i + 2, 1))
            + model.score("BW1", part(i - 2, 2))
            + model.score("BW2", part(i - 1, 2))
            + model.score("BW3", part(i, 2))
            + model.score("TW1", part(i - 3, 3))
            + model.score("TW2", part(i - 2, 3))
            + model.score("TW3", part(i - 1, 3))
            + model.score("TW4", part(i, 3));
        2 * found > model.total
    });
    ends.map(|i| at[i].0).collect()
}

/// A mark drawn on the letter before it.
pub fn continues(c: char) -> bool {
    matches!(c,
        '\u{300}'..='\u{36f}' | '\u{200c}' | '\u{200d}' | '\u{3099}' | '\u{309a}' | '\u{fe00}'..='\u{fe0f}' | '\u{ff9e}' | '\u{ff9f}')
}

pub fn opens(c: char) -> bool {
    matches!(c, '(' | '[' | '“' | '‘' | '「' | '『' | '（' | '［' | '【' | '《' | '〈' | '〔')
}

/// What no line of Chinese or Japanese begins with.
pub fn closes(c: char) -> bool {
    matches!(
        c,
        ')' | ']'
            | '.'
            | ','
            | '!'
            | '?'
            | ':'
            | ';'
            | '%'
            | '”'
            | '’'
            | '…'
            | '、'
            | '。'
            | '」'
            | '』'
            | '）'
            | '］'
            | '】'
            | '》'
            | '〉'
            | '〕'
            | '，'
            | '．'
            | '！'
            | '？'
            | '：'
            | '；'
            | '％'
            | '・'
            | 'ー'
            | 'ゝ'
            | '々'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'っ'
            | 'ゃ'
            | 'ゅ'
            | 'ょ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ッ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_without_spaces_falls_into_phrases_that_join_into_the_same_text() {
        let split = |text| words(text).collect::<Vec<_>>();
        assert_eq!(split("今日は天気です。"), ["今日は", "天気です。"]);
        assert_eq!(split("Nuzkyで動画を編集します"), ["Nuzkyで", "動画を", "編集します"]);
        assert_eq!(split("今天是晴天。"), ["今天", "是", "晴天。"]);
        assert_eq!(split("Dobrý den, to je 70 %"), ["Dobrý", "den,", "to", "je", "70", "%"]);
        assert_eq!(simplified("這是一個篇章的結束"), "这是一个篇章的结束");
        for text in ["今日はNuzkyで70本の動画を編集します。", "안녕하세요 여러분", "مرحبا بالعالم"]
        {
            assert_eq!(join(words(text)), text);
        }
    }
}
