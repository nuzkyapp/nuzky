//! Chance that comes out the same every time (SplitMix64), so the same text sounds the same.

pub struct Chance(pub u64);

impl Chance {
    /// From 0 to 1, without 1.
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Around 0, most often within 1 (Box and Muller).
    pub fn normal(&mut self) -> f32 {
        let (size, turn) = (1.0 - self.next(), self.next());
        (-2.0 * size.ln()).sqrt() * (std::f32::consts::TAU * turn).cos()
    }
}
