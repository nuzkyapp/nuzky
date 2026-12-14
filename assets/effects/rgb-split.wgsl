// Red and blue drift apart from green, up to 24 canvas pixels each way, along the angle.
// With Fade out on, the strength falls from full to nothing over the clip: fast at first, then softly, and nothing
// from four fifths of its length on, so the clip ends on the picture without it.
fn faded(on: f32, time: f32, duration: f32) -> f32 {
    let x = clamp(time / max(duration * 0.8, 0.001), 0.0, 1.0);
    return select(1.0, (1.0 - x) * (1.0 - x), on > 0.5);
}

fn effect(p: Pixel) -> vec4<f32> {
    let strength = faded(p.params[2], p.time, nuzky_duration());
    if strength <= 0.0 {
        return p.color;
    }
    let a = radians(p.params[1]);
    let d = vec2<f32>(cos(a), sin(a)) * p.params[0] * strength * 24.0 / p.size;
    let r = nuzky_source(p.uv + d);
    let b = nuzky_source(p.uv - d);
    return vec4<f32>(r.r, p.color.g, b.b, max(p.color.a, max(r.a, b.a)));
}
