//! Frame rates and times as editors write them: whole frames, a frame lasting a whole number of seconds over
//! a whole number, such as 1001/30000 s for 29.97 frames per second.

/// `num / den` frames per second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rate {
    pub num: i64,
    pub den: i64,
}

impl Rate {
    /// 30 for 30, 30000/1001 for 29.97 and the other rates NTSC slows by a thousandth.
    pub fn of(fps: f64) -> Rate {
        if !(fps.is_finite() && fps > 0.0) {
            return Rate { num: 30, den: 1 };
        }
        let whole = fps.round();
        if (fps - whole).abs() < 0.005 {
            return Rate { num: whole.max(1.0) as i64, den: 1 };
        }
        let ntsc = (fps * 1.001).round();
        if (fps - ntsc / 1.001).abs() < 0.005 {
            return Rate { num: ntsc as i64 * 1000, den: 1001 };
        }
        Rate { num: (fps * 1000.0).round().max(1.0) as i64, den: 1000 }
    }

    pub fn fps(self) -> f64 {
        self.num as f64 / self.den as f64
    }

    /// The frame nearest `us`, halves away from zero.
    pub fn frames(self, us: i64) -> i64 {
        let (n, d) = (i128::from(us) * i128::from(self.num), i128::from(self.den) * 1_000_000);
        let rounded = if n >= 0 { (2 * n + d) / (2 * d) } else { -((-2 * n + d) / (2 * d)) };
        rounded as i64
    }

    /// The frame a decoder shows at `us` of a file of this rate whose first frame is at 0: the last one whose time,
    /// rounded to the microsecond as decoded frames carry it, is not after `us`.
    pub fn frame_at(self, us: i64) -> i64 {
        let n = (2 * i128::from(us.max(0)) + 1) * i128::from(self.num);
        ((n - 1) / (2_000_000 * i128::from(self.den))) as i64
    }

    /// How far past its file's end a clip on this timeline may play, in microseconds of the file, as a project allows
    /// it (validate.rs): one frame rounded up to the microsecond, at the clip's speed.
    pub fn past_end_us(self, speed: f64) -> f64 {
        (1e6 / self.fps()).ceil() * speed.max(0.0)
    }

    /// `frames` as FCPXML writes a time: "1001/30000s", "2s" or "0s".
    pub fn time(self, frames: i64) -> String {
        self.at(frames).to_string()
    }

    pub fn at(self, frames: i64) -> Time {
        Time { num: i128::from(frames) * i128::from(self.den), den: i128::from(self.num) }
    }

    /// `us` microseconds, to the microsecond.
    pub fn exact(us: f64) -> Time {
        Time { num: us.round() as i128, den: 1_000_000 }
    }

    /// A time between frames, to a thousandth of one.
    pub fn between(self, frames: f64) -> Time {
        Time { num: (frames * 1000.0).round() as i128 * i128::from(self.den), den: i128::from(self.num) * 1000 }
    }

    /// The timebase and NTSC flag Final Cut Pro 7 XML writes the rate as: 30 and true for 29.97.
    pub fn timebase(self) -> (i64, bool) {
        match self.den {
            1 => (self.num, false),
            1001 => (self.num / 1000, true),
            _ => ((self.fps().round() as i64).max(1), false),
        }
    }

    /// `frames` as a timecode, HH:MM:SS:FF, counting whole frames as non-drop timecode does.
    pub fn timecode(self, frames: i64) -> String {
        let base = self.timebase().0.max(1);
        let frames = frames.max(0);
        let seconds = frames / base;
        format!("{:02}:{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60, frames % base)
    }
}

/// Seconds as a fraction, exact, so times at different frame rates add up without rounding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Time {
    num: i128,
    den: i128,
}

impl std::ops::Add for Time {
    type Output = Time;

    fn add(self, other: Time) -> Time {
        let den = self.den / gcd(self.den, other.den) * other.den;
        let time = Time { num: self.num * (den / self.den) + other.num * (den / other.den), den };
        let g = gcd(time.num.abs(), time.den);
        Time { num: time.num / g, den: time.den / g }
    }
}

impl std::fmt::Display for Time {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.num == 0 {
            return f.write_str("0s");
        }
        let g = gcd(self.num.abs(), self.den);
        let (num, den) = (self.num / g, self.den / g);
        if den == 1 { write!(f, "{num}s") } else { write!(f, "{num}/{den}s") }
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_times_are_written_as_editors_write_them() {
        assert_eq!(Rate::of(30.0), Rate { num: 30, den: 1 });
        assert_eq!(Rate::of(29.97), Rate { num: 30000, den: 1001 });
        assert_eq!(Rate::of(30000.0 / 1001.0), Rate { num: 30000, den: 1001 });
        assert_eq!(Rate::of(23.976), Rate { num: 24000, den: 1001 });
        assert_eq!(Rate::of(f64::NAN), Rate { num: 30, den: 1 });
        let r30 = Rate::of(30.0);
        assert_eq!(
            (r30.frames(1_000_000), r30.frames(16_666), r30.frames(16_667), r30.frames(-16_667)),
            (30, 0, 1, -1)
        );
        assert_eq!(
            (r30.time(0), r30.time(30), r30.time(45), r30.time(1)),
            ("0s".into(), "1s".into(), "3/2s".into(), "1/30s".into())
        );
        let ntsc = Rate::of(29.97);
        assert_eq!(ntsc.time(1), "1001/30000s");
        assert_eq!(ntsc.timebase(), (30, true));
        assert_eq!(ntsc.frames(1_001_000), 30);
        assert_eq!(r30.between(1.5).to_string(), "1/20s");
        assert_eq!(
            (ntsc.at(107_892) + r30.at(15)).to_string(),
            "9001241/2500s",
            "a timecode at 29.97 and half a second at 30"
        );
        assert_eq!(r30.timecode(108_000 + 31), "01:00:01:01");
    }

    #[test]
    fn the_frame_at_a_time_is_the_one_a_decoder_shows() {
        for fps in [24.0, 25.0, 30.0, 60.0, 24000.0 / 1001.0, 30000.0 / 1001.0, 60000.0 / 1001.0] {
            let rate = Rate::of(fps);
            for k in 1..5000 {
                // A decoded frame's time, rounded to the microsecond as the engine converts its pts.
                let t = (k as f64 * 1e6 * rate.den as f64 / rate.num as f64).round() as i64;
                assert_eq!((rate.frame_at(t), rate.frame_at(t - 1)), (k, k - 1), "{fps} fps frame {k}");
            }
        }
        let r60 = Rate::of(60.0);
        assert_eq!((r60.frame_at(266_666), r60.frame_at(266_667), r60.frame_at(33_333)), (15, 16, 2));
    }
}
