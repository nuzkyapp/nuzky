//! Keeps playback and edits quick on a graphics card too slow for the whole picture: frames that would come late are
//! drawn with fewer pixels, and a paused picture is drawn whole once nothing changes for a moment.

use std::time::Duration;

use nuzky_engine::render::{EffectWork, Simpler};

/// A way to draw a frame.
struct Level {
    /// Texels of a clip's effects for each pixel they show at; `None` draws them as an export does.
    effects: Option<f32>,
    /// The share of the preview's width and height the frame is drawn at.
    size: f32,
}

impl Level {
    /// About how much work a frame is, in proportion to its other levels: a texel of an effect costs about as much as a
    /// pixel of the picture.
    fn work(&self, effects: EffectWork) -> f32 {
        let texels = self.effects.map_or(effects.texels, |each| (effects.passes * each * each).min(effects.texels));
        self.size * self.size * (1.0 + texels)
    }
}

/// From the whole picture down. The effects go first: they cost the most and the picture stays as sharp without them.
const LEVELS: [Level; 6] = [
    Level { effects: None, size: 1.0 },
    Level { effects: Some(1.0), size: 1.0 },
    Level { effects: Some(0.5), size: 1.0 },
    Level { effects: Some(0.5), size: 0.7 },
    Level { effects: Some(0.5), size: 0.5 },
    Level { effects: Some(0.5), size: 0.35 },
];

/// The share of the time between two frames that drawing one may take, so it is ready before it is due.
const SHARE: f32 = 0.8;
/// How long a paused frame may take on the graphics card before a simpler one is drawn first.
const AT_ONCE: Duration = Duration::from_millis(50);
/// Frames drawn in time before more detail is tried, and the most it goes up to while trying keeps failing.
const STEADY: u32 = 15;
/// Late frames in a row that count as a graphic coming in, not as a computer that cannot keep up.
const PREPARING: u32 = 5;
const STEADY_MOST: u32 = 900;

/// What the frame just drawn took and was made of.
#[derive(Clone, Copy)]
pub struct Drawn {
    pub whole: Duration,
    /// The part of `whole` on the graphics card, which alone gets shorter with fewer pixels.
    pub gpu: Duration,
    pub effects: EffectWork,
    /// It has a 3D scene, which the renderer draws more simply while playing by itself.
    pub three: bool,
}

pub struct Pace {
    /// The level frames play at, and the one paused frames are first drawn at.
    playing: usize,
    paused: usize,
    /// Frames in a row that took too long, and that were in time.
    slow: u32,
    steady: u32,
    /// Frames in a row that took longer than until the next one, whatever held them up.
    behind: u32,
    /// Whether more detail is being tried, the level where that came late with how many effects it drew, and how many frames
    /// have to be in time before that one is tried again.
    trying: bool,
    late: Option<(usize, f32)>,
    patience: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Self { playing: 0, paused: 0, slow: 0, steady: 0, behind: 0, trying: false, late: None, patience: STEADY }
    }
}

/// The first level from `from` down that brings a frame measured at `at` within `left`; the last one if none does.
fn fitting(drawn: Drawn, at: usize, from: usize, left: Duration) -> usize {
    let each = drawn.gpu.as_secs_f32() / LEVELS[at].work(drawn.effects);
    let fits = |level: &usize| each * LEVELS[*level].work(drawn.effects) <= left.as_secs_f32();
    (from..LEVELS.len()).find(fits).unwrap_or(LEVELS.len() - 1)
}

impl Pace {
    /// How to draw a frame, the next one played or the first of a paused picture.
    pub fn level(&self, playing: bool) -> usize {
        if playing { self.playing } else { self.paused }
    }

    /// Learns from a frame played at `self.playing` with `interval` from one frame to the next.
    pub fn played(&mut self, drawn: Drawn, interval: Duration) {
        self.behind = if drawn.whole > interval { self.behind + 1 } else { 0 };
        // Half of the time is the card's while a few frames take long to prepare, as the first of a graphic do: fewer pixels
        // would hardly bring them sooner. When they all do, the card gives up more.
        let least = if self.behind > PREPARING { interval / 5 } else { interval / 2 };
        let left = interval.mul_f32(SHARE).saturating_sub(drawn.whole.saturating_sub(drawn.gpu)).max(least);
        let at = self.playing;
        if drawn.gpu > left {
            (self.slow, self.steady) = (self.slow + 1, 0);
            // One frame can be held up by other work on the computer; one the graphics card alone brings far too late is
            // not waited out twice.
            if self.slow > 1 || drawn.gpu > interval.mul_f32(SHARE * 2.0) {
                if self.trying {
                    // The level before was in time.
                    (self.playing, self.late) = (at + 1, Some((at, drawn.effects.passes)));
                    self.patience = (self.patience * 2).min(STEADY_MOST);
                } else {
                    self.playing = fitting(drawn, at, (at + 1).min(LEVELS.len() - 1), left);
                }
                (self.slow, self.trying) = (0, false);
            }
        } else {
            (self.slow, self.steady) = (0, self.steady + 1);
            self.trying &= self.steady < STEADY;
            // In time after all, or another picture, which says nothing about the one that was late.
            if self.late.is_some_and(|(level, passes)| (!self.trying && at <= level) || passes != drawn.effects.passes)
            {
                (self.late, self.patience) = (None, STEADY);
            }
            let needed = if self.late.is_some_and(|(level, _)| level + 1 == at) { self.patience } else { STEADY };
            if at > 0 && self.steady >= needed && fitting(drawn, at, at - 1, left) < at {
                (self.playing, self.steady, self.trying) = (at - 1, 0, true);
            }
        }
        // Paused, the picture is first drawn as simply as it needs to be to show at once.
        self.paused = if drawn.three { 0 } else { fitting(drawn, at, 0, AT_ONCE) };
    }

    /// Learns from a paused frame drawn at `level`.
    pub fn stood(&mut self, drawn: Drawn, level: usize) {
        if level == 0 {
            self.paused = fitting(drawn, 0, 0, AT_ONCE);
        } else if drawn.gpu > AT_ONCE {
            self.paused = fitting(drawn, level, level, AT_ONCE);
        }
    }

    /// Starts playing with what paused frames showed. A 3D scene stands still in far more detail than it plays in.
    pub fn plays(&mut self, three: bool) {
        self.playing = if three { self.playing } else { self.playing.max(self.paused) };
        (self.slow, self.steady, self.trying) = (0, 0, false);
    }
}

/// How the renderer draws `level` of a frame `width` × `height` when whole, and at what size.
pub fn drawn_at(level: usize, (width, height): (u32, u32)) -> ((u32, u32), Option<Simpler>) {
    let Level { effects: Some(effects), size, .. } = LEVELS[level] else { return ((width, height), None) };
    let across = ((width as f32 * size).round() as u32).max(16);
    let down = ((across as f32 * height as f32 / width as f32).round() as u32).max(16);
    let size = if size < 1.0 { (across, down) } else { (width, height) };
    (size, Some(Simpler { effects, whole_width: width }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_nanos(33_333_333);
    const EFFECTS: EffectWork = EffectWork { passes: 3.0, texels: 7.0 };

    fn as_told() -> [f32; LEVELS.len()] {
        LEVELS.map(|level| level.work(EFFECTS) / LEVELS[0].work(EFFECTS))
    }

    /// Plays `frames` on a card that draws the whole picture in `whole` ms, `cpu` ms of each beside it, and returns the
    /// level of each frame.
    fn play(pace: &mut Pace, frames: usize, whole: f32, cpu: f32, real: [f32; LEVELS.len()]) -> Vec<usize> {
        let frame = |pace: &mut Pace| {
            let level = pace.level(true);
            let gpu = Duration::from_secs_f32(whole * real[level] / 1000.0);
            let whole = gpu + Duration::from_secs_f32(cpu / 1000.0);
            pace.played(Drawn { whole, gpu, effects: EFFECTS, three: false }, FRAME);
            level
        };
        (0..frames).map(|_| frame(pace)).collect()
    }

    #[test]
    fn a_slow_card_plays_in_time_after_a_frame_or_two_and_a_quick_one_whole() {
        assert!(play(&mut Pace::default(), 300, 20.0, 3.0, as_told()).iter().all(|&level| level == 0));
        for whole in [40.0, 90.0, 300.0, 600.0] {
            let levels = play(&mut Pace::default(), 300, whole, 3.0, as_told());
            let late = levels.iter().filter(|&&level| whole * as_told()[level] + 3.0 > 33.3).count();
            assert!(late <= 3, "{whole} ms: {late} of 300 frames were late: {levels:?}");
        }
        // A whole frame that costs far more than the simpler ones say comes late each time it is tried.
        let steep = [1.0, 0.04, 0.03, 0.02, 0.01, 0.01];
        let levels = play(&mut Pace::default(), 900, 200.0, 3.0, steep);
        let late = levels.iter().filter(|&&level| level == 0).count();
        assert!((2..=7).contains(&late), "{late} of 900 frames were late");
    }

    #[test]
    fn frames_that_took_long_to_prepare_leave_the_picture_sharp() {
        let mut pace = Pace::default();
        play(&mut pace, 30, 6.0, 2.0, as_told());
        play(&mut pace, 1, 19.0, 41.0, as_told());
        play(&mut pace, 1, 15.0, 32.0, as_told());
        assert!(play(&mut pace, 60, 6.0, 2.0, as_told()).iter().all(|&level| level == 0));
        assert!(
            play(&mut pace, 60, 15.0, 25.0, as_told()).last() > Some(&0),
            "a slow processor leaves the card less time"
        );
    }

    #[test]
    fn detail_comes_back_when_the_picture_gets_lighter() {
        let mut pace = Pace::default();
        play(&mut pace, 60, 300.0, 3.0, as_told());
        assert!(pace.level(true) > 1);
        assert_eq!(play(&mut pace, 200, 10.0, 3.0, as_told()).last(), Some(&0));
    }

    #[test]
    fn a_paused_picture_shows_simply_first_only_where_the_whole_one_takes_long() {
        let took = |ms| Drawn { whole: ms, gpu: ms, effects: EFFECTS, three: false };
        let mut pace = Pace::default();
        pace.stood(took(Duration::from_millis(30)), 0);
        assert_eq!(pace.level(false), 0);
        pace.stood(took(Duration::from_millis(400)), 0);
        let simple = pace.level(false);
        assert!(simple > 0);
        pace.stood(took(Duration::from_millis(20)), simple);
        assert_eq!(pace.level(false), simple, "a quick simple frame says nothing about the whole one");
        pace.stood(took(Duration::from_millis(30)), 0);
        assert_eq!(pace.level(false), 0);
    }
}
