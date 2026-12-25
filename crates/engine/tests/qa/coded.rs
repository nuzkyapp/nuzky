//! Videos whose every frame carries its own number and whose sound has a short mark at known times, and the reader that
//! compares an export with what the timeline should show and play: which source frame is missing, shown twice or out of
//! order at which output frame, and how far each mark is from its place.
//!
//! The number is 16 large black and white squares: two that say what white and black are, ten bits and a checksum. They
//! fill the top or the bottom half of the picture and the other half stays grey, so two videos in a dissolve are read
//! at once. What should show is worked out from exact times, never from the engine's rounded ones.
use crate::qa_support::*;
use std::{fmt, path::Path, path::PathBuf, process::Command};

pub const SIZE: (u32, u32) = (160, 96);
/// How long a mark sounds, in µs.
pub const CLICK: f64 = 8_000.0;
const COLUMNS: usize = 8;
const ROWS: usize = 4;
const BITS: usize = 10;
/// Less light than this between a half's white and black squares is no number, as where a dissolve has barely begun.
const FAINT: f64 = 30.0;
/// The share of a clip in a mix from which its number has to be readable.
const READABLE: f64 = 0.25;
/// Two times this close, in µs, are the same moment.
const SAME: f64 = 0.01;
/// A frame that starts up to this long after a moment, in µs, already shows at it.
const EARLY: f64 = 1_000.0;
/// How far whole microseconds move a moment in the file.
const ROUNDED: f64 = 5.0;

/// The half of the picture a video's numbers are in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Half {
    Top,
    Bottom,
}

/// When the frames of a video start.
#[derive(Clone, Copy, Debug)]
pub enum Timing {
    /// Frames per second as a fraction, such as 30000/1001.
    Steady(u32, u32),
    /// A phone's: about 30 a second, each up to 13 ms off, and one pause of a tenth of a second.
    Phone,
}

impl Timing {
    fn start(self, frame: usize) -> f64 {
        let n = frame as f64;
        match self {
            Self::Steady(num, den) => n * 1e6 * f64::from(den) / f64::from(num),
            Self::Phone => {
                let ticks = n * 3003.0 + (frame * 7 % 5) as f64 * 300.0 + if frame >= 40 { 9000.0 } else { 0.0 };
                ticks * 1e6 / 90_000.0
            }
        }
    }
}

/// A video of numbered frames with marks in its sound.
pub struct Coded {
    pub path: PathBuf,
    half: Half,
    /// The number of its first frame.
    first: usize,
    timing: Timing,
    frames: usize,
    pub size: (u32, u32),
    mark: f64,
}

impl Coded {
    /// `frames` numbered frames from `first` on, in a file named `path` once it is written.
    pub fn new(path: PathBuf, half: Half, first: usize, timing: Timing, frames: usize) -> Self {
        Self { path, half, first, timing, frames, size: SIZE, mark: CLICK }
    }

    pub fn sized(self, size: (u32, u32)) -> Self {
        Self { size, ..self }
    }

    /// Marks this long, in µs, each loudest in its middle.
    pub fn marked(self, mark: f64) -> Self {
        Self { mark, ..self }
    }

    /// Writes the file, encoded by FFmpeg with `codec`.
    pub fn write(self, codec: &[&str]) -> Self {
        let (w, h) = self.size;
        let pixels: Vec<u8> = (self.first..self.first + self.frames).flat_map(|n| self.picture(n)).collect();
        let (raw, sound) = (self.path.with_extension("gray"), self.path.with_extension("f32"));
        std::fs::write(&raw, pixels).unwrap();
        std::fs::write(&sound, self.sound().iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        let size = format!("{w}x{h}");
        let (rate, retimed) = match self.timing {
            Timing::Steady(num, den) => (format!("{num}/{den}"), None),
            Timing::Phone => {
                ("30".into(), Some("settb=1/90000,setpts='N*3003+mod(N*7,5)*300+gte(N,40)*9000'".to_owned()))
            }
        };
        let mut args = vec!["-f", "rawvideo", "-pixel_format", "gray", "-video_size", &size, "-framerate", &rate, "-i"];
        args.extend([raw.to_str().unwrap(), "-f", "f32le", "-ar", "48000", "-ac", "1", "-i", sound.to_str().unwrap()]);
        if let Some(filter) = &retimed {
            args.extend(["-vf", filter, "-fps_mode", "passthrough", "-enc_time_base", "1/90000"]);
        }
        args.extend(codec);
        ff(&args, &self.path);
        std::fs::remove_file(raw).unwrap();
        std::fs::remove_file(sound).unwrap();
        self
    }

    pub fn duration(&self) -> f64 {
        self.timing.start(self.frames)
    }

    /// When the sound has its marks: at gaps of 0.3 to 0.5 s that do not repeat soon, so a shift by one is seen.
    fn marks(&self) -> impl Iterator<Item = f64> {
        let end = self.duration() - 50_000.0;
        [300_000.0, 400_000.0, 350_000.0, 500_000.0, 450_000.0]
            .into_iter()
            .cycle()
            .scan(-150_000.0, |at, gap| {
                *at += gap;
                Some(*at)
            })
            .take_while(move |at| *at < end)
    }

    /// Each mark is 2 kHz, loudest at its time.
    fn sound(&self) -> Vec<f32> {
        let mut samples = vec![0f32; (self.duration() * 0.048).round() as usize];
        let (length, reach) = (self.mark / 1e6, (self.mark * 0.024) as usize);
        for mark in self.marks() {
            let middle = mark * 0.048;
            for (n, sample) in samples.iter_mut().enumerate().skip(middle as usize - reach).take(2 * reach + 1) {
                let t = (n as f64 - middle) / 48_000.0;
                let window = (std::f64::consts::PI * (t / length).clamp(-0.5, 0.5)).cos().powi(2);
                *sample = (0.7 * window * (std::f64::consts::TAU * 2000.0 * t).cos()) as f32;
            }
        }
        samples
    }

    fn picture(&self, number: usize) -> Vec<u8> {
        assert!(number < 1 << BITS, "{number} does not fit the code");
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let squares = squares(number);
        let first_row = if self.half == Half::Top { 0 } else { ROWS / 2 };
        let light = |x: usize, y: usize| match (y * ROWS / h).checked_sub(first_row).filter(|row| *row < ROWS / 2) {
            Some(row) => u8::from(squares[row * COLUMNS + x * COLUMNS / w]) * 255,
            None => 128,
        };
        (0..w * h).map(|i| light(i % w, i / w)).collect()
    }

    /// The numbers that may show at `at` µs of the file, two alike unless rounding decides which.
    fn numbers(&self, at: f64, backwards: bool) -> [usize; 2] {
        [-ROUNDED, ROUNDED].map(|by| self.number(at + by, backwards))
    }

    /// The number shown at `at` µs of the file: of the last frame that has started, or played backwards, of the one just
    /// before that moment.
    fn number(&self, at: f64, backwards: bool) -> usize {
        let shown = |n: &usize| {
            let start = self.timing.start(*n);
            if backwards { start < at - EARLY } else { start <= at + EARLY }
        };
        self.first + (0..self.frames).rev().find(shown).unwrap_or(0)
    }
}

fn checksum(number: usize) -> usize {
    (0..BITS).filter(|bit| (number >> bit) & 1 == 1).fold(0b1010, |sum, bit| sum ^ ((bit * 3 + 5) % 16))
}

/// The 16 squares of a number, true for white.
fn squares(number: usize) -> [bool; COLUMNS * ROWS / 2] {
    let code = (number << 4) | checksum(number);
    std::array::from_fn(|i| if i < 2 { i == 0 } else { (code >> (15 - i)) & 1 == 1 })
}

/// What one half of an exported picture shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    Nothing,
    Number(usize),
    /// Squares that are no number: two frames mixed into one, a picture in another place or a broken one.
    Garbled,
}

/// Both halves of an exported picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot(pub [Seen; 2]);

impl fmt::Display for Shot {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let name = |seen| match seen {
            Seen::Nothing => None,
            Seen::Number(n) => Some(format!("frame {n}")),
            Seen::Garbled => Some("an unreadable picture".into()),
        };
        let names: Vec<String> = self.0.into_iter().filter_map(name).collect();
        f.write_str(&if names.is_empty() { "an empty picture".into() } else { names.join(" with ") })
    }
}

fn read(light: &[f64]) -> Seen {
    let (white, black) = (light[0], light[1]);
    if white - black < FAINT {
        let even = light.iter().all(|v| (v - light[0]).abs() < FAINT);
        return if even { Seen::Nothing } else { Seen::Garbled };
    }
    let mut code = 0;
    for v in &light[2..] {
        let share = (v - black) / (white - black);
        if !(-0.3..=0.3).contains(&share) && !(0.7..=1.3).contains(&share) {
            return Seen::Garbled;
        }
        code = (code << 1) | usize::from(share > 0.5);
    }
    let number = code >> 4;
    if checksum(number) == code & 15 { Seen::Number(number) } else { Seen::Garbled }
}

/// An exported file as a player shows and plays it, in its own time from 0.
pub struct Played {
    pub shots: Vec<Shot>,
    /// When each picture shows, in µs.
    times: Vec<f64>,
    marks: Vec<f64>,
}

impl Played {
    pub fn read(path: &Path) -> Self {
        let probe = run(Command::new("ffprobe")
            .args(["-v", "error", "-show_entries", "stream=codec_type,start_time"])
            .args(["-show_entries", "frame=media_type,best_effort_timestamp_time", "-select_streams", "v"])
            .args(["-of", "json"])
            .arg(path));
        let probe: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let seconds = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
        let frames = probe["frames"].as_array().map_or(&[][..], |f| f);
        let times: Vec<f64> = frames.iter().map(|f| seconds(&f["best_effort_timestamp_time"]).unwrap() * 1e6).collect();
        let shots = if times.is_empty() { Vec::new() } else { shots(path) };
        assert_eq!(shots.len(), times.len(), "{}: pictures and their times", path.display());
        Self { shots, times, marks: marks(path) }
    }
}

fn shots(path: &Path) -> Vec<Shot> {
    let (w, h) = (COLUMNS * 8, ROWS * 8);
    let small = format!("scale={w}:{h}:flags=area,format=gray");
    let pixels = run(Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(path).args([
        "-an",
        "-vf",
        &small,
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-",
    ]))
    .stdout;
    let light = |picture: &[u8], square: usize| {
        let (x, y) = (square % COLUMNS * 8, square / COLUMNS * 8);
        let inside = (y + 2..y + 6).flat_map(|y| (x + 2..x + 6).map(move |x| y * w + x));
        inside.map(|i| f64::from(picture[i])).sum::<f64>() / 16.0
    };
    pixels
        .chunks(w * h)
        .map(|picture| {
            let light: Vec<f64> = (0..COLUMNS * ROWS).map(|square| light(picture, square)).collect();
            let (top, bottom) = light.split_at(COLUMNS * ROWS / 2);
            Shot([read(top), read(bottom)])
        })
        .collect()
}

/// The middle of each mark heard in a file, in µs.
fn marks(path: &Path) -> Vec<f64> {
    let probe = info(path);
    let audio = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "audio");
    let Some(audio) = audio else { return Vec::new() };
    let begins = |of: &serde_json::Value| of["start_time"].as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    let start = (begins(audio) - begins(&probe["format"])) * 1e6;
    let sound = run(Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "48000", "-"]))
    .stdout;
    let sound: Vec<f64> = sound.as_chunks::<4>().0.iter().map(|b| f64::from(f32::from_le_bytes(*b))).collect();
    let loud: Vec<usize> = sound.iter().enumerate().filter(|(_, s)| s.abs() > 0.05).map(|(i, _)| i).collect();
    loud.chunk_by(|a, b| b - a < 1000)
        .map(|mark| {
            let around = mark[0].saturating_sub(100)..(mark[mark.len() - 1] + 100).min(sound.len());
            let (weight, moment) = around.fold((0.0, 0.0), |(weight, moment), i| {
                let power = sound[i] * sound[i];
                (weight + power, moment + power * i as f64)
            });
            start + moment / weight / 0.048
        })
        .collect()
}

/// A mix of a clip with its neighbour or with black, from the first time to the second.
#[derive(Clone, Copy)]
pub struct Fade {
    pub from: f64,
    pub to: f64,
    /// Through black: gone by the middle.
    pub black: bool,
}

/// A clip of the timeline, in exact µs: `video` from `from` on, or played backwards up to it, at a speed that moves
/// evenly from the first to the second.
#[derive(Clone, Copy)]
pub struct Piece<'a> {
    pub video: &'a Coded,
    pub start: f64,
    pub length: f64,
    pub from: f64,
    pub speeds: (f64, f64),
    pub backwards: bool,
    pub fade_in: Option<Fade>,
    pub fade_out: Option<Fade>,
}

impl<'a> Piece<'a> {
    pub fn new(video: &'a Coded, start: f64, length: f64, from: f64) -> Self {
        let (fade_in, fade_out) = (None, None);
        Self { video, start, length, from, speeds: (1.0, 1.0), backwards: false, fade_in, fade_out }
    }

    fn travel(&self, u: f64) -> f64 {
        let (v0, v1) = self.speeds;
        if u >= self.length {
            return (v0 + v1) / 2.0 * self.length + (u - self.length) * v1;
        }
        u * v0 + if u > 0.0 { (v1 - v0) * u * u / (2.0 * self.length) } else { 0.0 }
    }

    fn source(&self, u: f64) -> f64 {
        if self.backwards { self.from + self.travel(self.length) - self.travel(u) } else { self.from + self.travel(u) }
    }

    fn shown(&self) -> (f64, f64) {
        (self.fade_in.map_or(self.start, |f| f.from), self.fade_out.map_or(self.start + self.length, |f| f.to))
    }

    fn share(&self, t: f64) -> f64 {
        let through = |fade: Option<Fade>, out: bool| {
            fade.filter(|f| f.from <= t && t < f.to).map_or(1.0, |f| {
                let progress = (t - f.from) / (f.to - f.from);
                let share = if out { 1.0 - progress } else { progress };
                if f.black { (2.0 * share - 1.0).max(0.0) } else { share }
            })
        };
        through(self.fade_in, false).min(through(self.fade_out, true))
    }

    /// When each mark of the video plays, and whether it has to be heard: one at an edge or in a mix may not be.
    fn marks(&self) -> Vec<(f64, bool)> {
        let (begin, end) = self.shown();
        let at = |mark: f64| {
            let (mut early, mut late) = (begin - self.start, end - self.start);
            for _ in 0..60 {
                let middle = (early + late) / 2.0;
                if (self.source(middle) < mark) != self.backwards { early = middle } else { late = middle }
            }
            self.start + early
        };
        let edges = [self.source(begin - self.start), self.source(end - self.start)];
        let played =
            move |mark: &f64| edges[0].min(edges[1]) - 5_000.0 < *mark && *mark < edges[0].max(edges[1]) + 5_000.0;
        let sure = |t: f64| t - begin > 15_000.0 && end - t > 15_000.0 && self.share(t) > 0.99;
        self.video.marks().filter(played).map(at).map(|t| (t, sure(t))).collect()
    }
}

#[derive(Clone, Copy, Debug)]
enum Want {
    Shot([HalfWant; 2]),
    /// A picture a transition moves or covers.
    Anything,
}

#[derive(Clone, Copy, Debug)]
enum HalfWant {
    Nothing,
    Either([usize; 2]),
    /// Too faint to have to be readable.
    Perhaps([usize; 2]),
}

impl Want {
    fn matches(&self, shot: &Shot) -> bool {
        let Self::Shot(halves) = self else { return true };
        halves.iter().zip(shot.0).all(|(want, seen)| match want {
            HalfWant::Nothing => seen == Seen::Nothing,
            HalfWant::Either(numbers) => numbers.iter().any(|n| seen == Seen::Number(*n)),
            HalfWant::Perhaps(numbers) => seen == Seen::Nothing || numbers.iter().any(|n| seen == Seen::Number(*n)),
        })
    }

    fn shot(&self) -> Shot {
        match self {
            Self::Shot(halves) => Shot(halves.map(|half| match half {
                HalfWant::Nothing => Seen::Nothing,
                HalfWant::Either([n, _]) | HalfWant::Perhaps([n, _]) => Seen::Number(n),
            })),
            Self::Anything => Shot([Seen::Nothing; 2]),
        }
    }
}

/// What a file should show and play.
pub struct Expected<'a> {
    pub pieces: Vec<Piece<'a>>,
    pub fps: u32,
    /// Its length in µs.
    pub length: f64,
    /// Where a transition moves the pictures, so their numbers are nowhere to be read.
    pub moving: Option<(f64, f64)>,
    /// How far a mark may be from its place, in µs.
    pub sound_within: f64,
}

/// What is wrong with a file. `at` counts its pictures from 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    Missing {
        shot: Shot,
        at: usize,
    },
    Repeated {
        shot: Shot,
        at: usize,
    },
    /// Shown, but not in its turn, which was at `wanted`.
    Swapped {
        shot: Shot,
        at: usize,
        wanted: usize,
    },
    Foreign {
        shot: Shot,
        at: usize,
    },
    /// The picture's time is off by so many µs.
    Untimely {
        at: usize,
        by: i64,
    },
    /// The mark that should play at `at` µs plays `by` µs later, or earlier below 0.
    Sound {
        at: i64,
        by: i64,
    },
    Unheard {
        at: i64,
    },
    Unasked {
        at: i64,
    },
}

impl Fault {
    fn describe(&self, fps: u32) -> String {
        let place = |at: usize| format!("picture {at} ({:.3} s)", at as f64 / f64::from(fps));
        let ms = |us: i64| us as f64 / 1000.0;
        let off = |by: i64| format!("{:.1} ms too {}", ms(by.abs()), if by > 0 { "late" } else { "early" });
        match self {
            Self::Missing { shot, at } => format!("{shot} is missing, it belongs at {}", place(*at)),
            Self::Repeated { shot, at } => format!("{shot} shows once more at {}", place(*at)),
            Self::Swapped { shot, at, wanted } => {
                format!("{shot} is out of order: at {}, not at {}", place(*at), place(*wanted))
            }
            Self::Foreign { shot, at } => format!("{shot} does not belong at {}", place(*at)),
            Self::Untimely { at, by } => format!("{} shows {}", place(*at), off(*by)),
            Self::Sound { at, by } => format!("the sound of {:.3} s plays {}", ms(*at) / 1000.0, off(*by)),
            Self::Unheard { at } => format!("the sound of {:.3} s is missing", ms(*at) / 1000.0),
            Self::Unasked { at } => format!("a sound that does not belong plays at {:.3} s", ms(*at) / 1000.0),
        }
    }
}

impl Expected<'_> {
    fn wants(&self) -> Vec<Want> {
        let frame = 1e6 / f64::from(self.fps);
        let count = ((self.length - SAME) / frame).ceil() as usize;
        (0..count).map(|i| self.want(i as f64 * frame)).collect()
    }

    fn want(&self, t: f64) -> Want {
        if self.moving.is_some_and(|(from, to)| from <= t && t < to) {
            return Want::Anything;
        }
        let mut halves = [HalfWant::Nothing; 2];
        for piece in &self.pieces {
            let (begin, end) = piece.shown();
            if t < begin - SAME || t >= end - SAME {
                continue;
            }
            let numbers = piece.video.numbers(piece.source((t - piece.start).max(0.0)), piece.backwards);
            let share = piece.share(t);
            halves[piece.video.half as usize] = match share {
                0.0 => continue,
                _ if share < READABLE => HalfWant::Perhaps(numbers),
                _ => HalfWant::Either(numbers),
            };
        }
        Want::Shot(halves)
    }

    /// Everything the file gets wrong, in the order it plays, the picture before the sound.
    pub fn faults(&self, played: &Played) -> Vec<Fault> {
        let mut faults = if played.shots.is_empty() { Vec::new() } else { compare(&self.wants(), &played.shots) };
        let frame = 1e6 / f64::from(self.fps);
        for (at, time) in played.times.iter().enumerate() {
            let by = time - at as f64 * frame;
            if by.abs() > 100.0 {
                faults.push(Fault::Untimely { at, by: by.round() as i64 });
            }
        }
        faults.extend(self.sound(&played.marks));
        faults
    }

    fn sound(&self, heard: &[f64]) -> Vec<Fault> {
        let mut wanted: Vec<(f64, bool)> = self.pieces.iter().flat_map(Piece::marks).collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let in_order = wanted.iter().all(|(_, sure)| *sure) && wanted.len() == heard.len();
        let mut left: Vec<f64> = heard.to_vec();
        let mut faults = Vec::new();
        for (index, (at, sure)) in wanted.into_iter().enumerate() {
            let near = |t: &f64| (t - at).abs();
            let found = match in_order {
                true => Some(heard[index]),
                false => left.iter().copied().filter(|t| near(t) < 60_000.0).min_by(|a, b| near(a).total_cmp(&near(b))),
            };
            left.retain(|t| Some(*t) != found);
            let time = at.round() as i64;
            match found {
                Some(t) if sure && near(&t) > self.sound_within => {
                    faults.push(Fault::Sound { at: time, by: (t - at).round() as i64 })
                }
                None if sure => faults.push(Fault::Unheard { at: time }),
                _ => {}
            }
        }
        faults.extend(left.into_iter().map(|t| Fault::Unasked { at: t.round() as i64 }));
        faults
    }

    /// The faults of the file at `path` as sentences that begin with `name`.
    pub fn check(&self, name: &str, path: &Path) -> Vec<String> {
        let played = Played::read(path);
        self.faults(&played).iter().map(|fault| format!("{name}: {}", fault.describe(self.fps))).collect()
    }
}

/// The fewest pictures taken out and put in that turn what is wanted into what is shown.
fn compare(wants: &[Want], shots: &[Shot]) -> Vec<Fault> {
    let (rows, columns) = (wants.len(), shots.len());
    let same = wants.iter().zip(shots).take_while(|(want, shot)| want.matches(shot)).count();
    if same == rows && same == columns {
        return Vec::new();
    }
    let mut kept = vec![vec![0u32; columns + 1]; rows + 1];
    for i in (0..rows).rev() {
        for j in (0..columns).rev() {
            kept[i][j] =
                if wants[i].matches(&shots[j]) { kept[i + 1][j + 1] + 1 } else { kept[i + 1][j].max(kept[i][j + 1]) };
        }
    }
    let (mut missing, mut added) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < rows || j < columns {
        if i < rows && j < columns && wants[i].matches(&shots[j]) {
            (i, j) = (i + 1, j + 1);
        } else if j == columns || (i < rows && kept[i + 1][j] >= kept[i][j + 1]) {
            missing.push(i);
            i += 1;
        } else {
            added.push(j);
            j += 1;
        }
    }
    let mut faults = Vec::new();
    for at in added {
        let shot = shots[at];
        let beside = |other: Option<usize>| other.and_then(|i| shots.get(i)) == Some(&shot);
        faults.push(if let Some(found) = missing.iter().position(|i| wants[*i].matches(&shot)) {
            Fault::Swapped { shot, at, wanted: missing.remove(found) }
        } else if beside(at.checked_sub(1)) || beside(Some(at + 1)) {
            Fault::Repeated { shot, at }
        } else {
            Fault::Foreign { shot, at }
        });
    }
    faults.extend(missing.into_iter().map(|at| Fault::Missing { shot: wants[at].shot(), at }));
    let place = |fault: &Fault| match fault {
        Fault::Missing { at, .. } | Fault::Repeated { at, .. } | Fault::Foreign { at, .. } => *at,
        Fault::Swapped { at, wanted, .. } => *at.min(wanted),
        _ => 0,
    };
    faults.sort_by_key(place);
    faults
}
