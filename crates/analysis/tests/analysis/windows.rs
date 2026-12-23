//! Regions of speech recognised from one pass of the encoder say what was said in each of them, and only there.

use std::{path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use nuzky_analysis::{AudioSource, VAD_MODEL, Word, transcribe_by_region};
use nuzky_engine::media::probe;

const RATE: usize = 16_000;
/// Phrases of tmp-test/krysar-cs.wav between its pauses (tests/data/krysar-cs-boundaries.tsv), in seconds.
const CZECH: [(f64, f64, &str); 6] = [
    (0.40, 1.95, "Slunce a světlo ji lekalo"),
    (2.40, 4.55, "Prchala před ním jako noční pták"),
    (5.40, 7.55, "Ale Agnes nezdálo se nic lekati"),
    (7.80, 10.60, "Hleděla s důvěřivým úsměvem do příštích dnů"),
    (11.30, 13.65, "A krysař stále pobýval v Hameln"),
    (17.80, 20.50, "Děti a staří provázeli ho na jeho cestách"),
];
/// What tmp-test/speech.wav says (scripts/fixtures.sh), its sentences without a pause between them long enough to
/// tell them apart, so it is one phrase here.
const ENGLISH: &str = "Welcome back to the channel Today we cut a short video on the laptop First we import the clips \
     then we remove the pauses and add captions so everyone can follow along without sound";

struct Phrase {
    sound: Vec<f32>,
    said: &'static str,
}

#[test]
#[ignore = "needs tmp-test/krysar-cs.wav, tmp-test/speech.wav and the large-v3-turbo-q5_0 and Silero models from scripts/fixtures.sh"]
fn phrases_in_one_window_are_heard_each_in_its_place() -> Result<()> {
    let root = dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let czech = samples(&root.join("tmp-test/krysar-cs.wav"))?;
    let phrase = |k: usize| {
        let (from, to, said) = CZECH[k];
        Phrase { sound: czech[(from * RATE as f64) as usize..(to * RATE as f64) as usize].to_vec(), said }
    };
    // Said again right away, as a retake, and after a long pause.
    let takes = [0, 1, 1, 2, 3, 3, 3, 4, 5, 0, 5, 2].map(phrase);
    let pauses = [0.6, 0.8, 1.5, 0.5, 0.7, 0.9, 6.0, 0.6, 2.5, 0.5, 12.0, 3.0];
    let quiet = hear(&root, "cs", &takes, &pauses, 0.0005)?;
    let noisy = hear(&root, "cs", &takes, &pauses, 0.012)?;
    let english = samples(&root.join("tmp-test/speech.wav"))?;
    let twice = [0, 1, 2].map(|_| Phrase { sound: english.clone(), said: ENGLISH });
    let spoken = hear(&root, "en", &twice, &[1.2, 8.0, 0.5], 0.0005)?;
    // Recognised one by one, 7 words of the quiet Czech are wrong, 13 of the noisy one and none of the English.
    for (name, wrong, most) in [("Czech", quiet, 9), ("Czech in noise", noisy, 16), ("English", spoken, 2)] {
        eprintln!("{name}: {wrong} words wrong");
        ensure!(wrong <= most, "{name}: {wrong} words wrong, more than {most}");
    }
    Ok(())
}

/// Words wrong in `phrases` recognised with `pauses` after them over noise of level `noise`, once every word lies in a
/// phrase, every phrase is there and what was shown while recognising stayed as it was.
fn hear(root: &Path, language: &str, phrases: &[Phrase], pauses: &[f64], noise: f32) -> Result<usize> {
    let mut sound = vec![0.0; RATE / 2];
    let mut places = Vec::new();
    for (phrase, pause) in phrases.iter().zip(pauses) {
        places.push((sound.len(), sound.len() + phrase.sound.len()));
        sound.extend(&phrase.sound);
        sound.resize(sound.len() + (pause * RATE as f64) as usize, 0.0);
    }
    let mut random = 1u32;
    for sample in &mut sound {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *sample += (random as f32 / u32::MAX as f32 - 0.5) * 2.0 * noise;
    }
    let dir = root.join("tmp-test/analysis").join(format!("windows-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{language}-{noise}.wav"));
    write(&file, &sound)?;
    let asset = probe(&file, format!("windows-{language}-{noise}"))?;
    let models = root.join("tmp-test/xdg/data/nuzky/models");
    let mut shown: Vec<Word> = Vec::new();
    let mut changed = false;
    let (heard, _) = transcribe_by_region(
        AudioSource::Asset { asset: &asset, cache: &dir },
        &models.join("ggml-large-v3-turbo-q5_0.bin"),
        &models.join(VAD_MODEL),
        language,
        &[],
        || false,
        |_| {},
        |so_far, _| {
            changed |= !so_far.words.starts_with(&shown);
            shown.clone_from(&so_far.words);
        },
    )?;
    std::fs::remove_dir_all(&dir).ok();
    ensure!(!changed && shown == heard.words, "words shown while recognising changed later");
    let seconds = |sample: usize| sample as f64 / RATE as f64;
    let middle = |word: &Word| (word.start_us + word.end_us) as f64 / 2e6;
    let inside =
        |word: &Word, &(from, to): &(usize, usize)| (seconds(from) - 0.3..seconds(to) + 0.3).contains(&middle(word));
    let stray: Vec<_> = heard.words.iter().filter(|word| !places.iter().any(|place| inside(word, place))).collect();
    ensure!(stray.is_empty(), "words where nobody speaks: {stray:?}");
    let mut wrong = 0;
    for (phrase, place) in phrases.iter().zip(&places) {
        let said = spelled(phrase.said);
        let text: Vec<_> =
            heard.words.iter().filter(|word| inside(word, place)).map(|word| word.text.as_str()).collect();
        let text = text.join(" ");
        let missed = distance(&said, &spelled(&text));
        ensure!(missed * 2 <= said.len(), "at {:.1} s: “{text}” instead of “{}”", seconds(place.0), phrase.said);
        wrong += missed;
    }
    Ok(wrong)
}

fn samples(file: &Path) -> Result<Vec<f32>> {
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-f", "f32le", "-ac", "1", "-ar", "16000", "-"])
        .output()
        .context("Starting ffmpeg")?;
    ensure!(decoded.status.success(), "{}: {}", file.display(), String::from_utf8_lossy(&decoded.stderr));
    Ok(decoded.stdout.as_chunks().0.iter().map(|&sample| f32::from_le_bytes(sample)).collect())
}

fn write(file: &Path, sound: &[f32]) -> Result<()> {
    let raw = file.with_extension("f32");
    std::fs::write(&raw, sound.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>())?;
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "f32le", "-ac", "1", "-ar", "16000", "-i"])
        .arg(&raw)
        .arg(file)
        .status()
        .context("Starting ffmpeg")?;
    ensure!(status.success(), "ffmpeg could not write {}", file.display());
    Ok(())
}

fn spelled(text: &str) -> Vec<String> {
    let letters = |word: &str| word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    text.split_whitespace().map(letters).filter(|word: &String| !word.is_empty()).collect()
}

/// Fewest words to replace, add or leave out to turn one text into the other.
fn distance(said: &[String], heard: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, a) in said.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in heard.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(a != b));
            diagonal = above;
        }
    }
    row[heard.len()]
}
