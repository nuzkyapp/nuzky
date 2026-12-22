//! The pictures a scene draws by name: Phosphor Icons (assets/icons), each an outline and the area it encloses.

use std::collections::HashMap;
use std::io::Read;
use std::sync::LazyLock;

const PACK: &[u8] = include_bytes!("../../../../assets/icons/icons.zst");
/// The side of the box an icon's paths are drawn in.
pub const SIDE: f32 = 256.0;

pub struct Icon {
    pub name: &'static str,
    words: Vec<&'static str>,
    pub outline: &'static str,
    pub area: &'static str,
}

static ICONS: LazyLock<Vec<Icon>> = LazyLock::new(|| {
    let mut text = String::new();
    ruzstd::decoding::StreamingDecoder::new(PACK)
        .expect("a bundled zstd frame")
        .read_to_string(&mut text)
        .expect("bundled icons are UTF-8");
    let text: &'static str = Box::leak(text.into_boxed_str());
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let (name, words) = (parts.next()?, parts.next()?);
            let words = words.split(',').filter(|w| !w.is_empty()).collect();
            Some(Icon { name, words, outline: parts.next()?, area: parts.next()? })
        })
        .collect()
});

static BY_NAME: LazyLock<HashMap<&'static str, usize>> =
    LazyLock::new(|| ICONS.iter().enumerate().map(|(i, icon)| (icon.name, i)).collect());

/// How well `icon` answers a search for `words`: every word that is in its name counts most, one it is tagged with
/// less, and a longer name less, so "money" finds the plain one.
fn score(icon: &Icon, words: &[&str]) -> i32 {
    let stem = |w: &str| w.strip_suffix('s').filter(|w| w.len() > 2).unwrap_or(w).to_owned();
    let parts: Vec<String> = icon.name.split('-').map(stem).collect();
    let found = words
        .iter()
        .map(|w| {
            let w = stem(w);
            if parts.contains(&w) {
                30
            } else if icon.words.iter().any(|tag| stem(tag) == w) {
                14
            } else if icon.words.iter().any(|tag| tag.split(' ').any(|t| stem(t) == w)) {
                8
            } else {
                0
            }
        })
        .sum::<i32>();
    // Of two with the word, the one that says fewer other things is meant.
    if found == 0 { 0 } else { (found * 4 - parts.len() as i32 - icon.words.len().min(12) as i32).max(1) }
}

fn best(name: &str, most: usize) -> Vec<&'static Icon> {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut found: Vec<(i32, &Icon)> = ICONS.iter().map(|i| (score(i, &words), i)).filter(|(s, _)| *s > 0).collect();
    found.sort_by_key(|(s, icon)| (-s, icon.name));
    found.into_iter().take(most).map(|(_, icon)| icon).collect()
}

/// The icon called `name`, else the one whose name and tags fit it best.
pub fn find(name: &str) -> Result<&'static Icon, String> {
    if let Some(i) = BY_NAME.get(name) {
        return Ok(&ICONS[*i]);
    }
    best(name, 1).into_iter().next().ok_or_else(|| {
        format!("no picture of \"{name}\"; name a thing in English, such as eye, piggy-bank, person-simple-run, house")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_found_by_its_name_or_by_what_it_shows() {
        assert_eq!(find("piggy-bank").unwrap().name, "piggy-bank");
        for (asked, shown) in [("savings", "piggy-bank"), ("eyes", "eyes"), ("torch", "flashlight")] {
            assert_eq!(find(asked).unwrap().name, shown);
        }
        assert!(find("xyzzy").is_err());
        assert!(ICONS.iter().all(|icon| kurbo::BezPath::from_svg(icon.outline).is_ok()));
    }
}
