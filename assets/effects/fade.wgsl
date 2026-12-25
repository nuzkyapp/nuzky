// With Fade out on, the strength falls from full to nothing over the clip: fast at first, then softly, and nothing
// from four fifths of its length on, so the clip ends on the picture without it.
fn faded(on: f32, time: f32, duration: f32) -> f32 {
    let x = clamp(time / max(duration * 0.8, 0.001), 0.0, 1.0);
    return select(1.0, (1.0 - x) * (1.0 - x), on > 0.5);
}
