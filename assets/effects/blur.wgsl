// A soft blur: the pixel and 14 samples on a spiral up to 30 canvas pixels away, turned a little per pixel so the
// samples blend instead of showing as copies.
// With Fade out on, the strength falls from full to nothing over the clip: fast at first, then softly, and nothing
// from four fifths of its length on, so the clip ends on the picture without it.
fn faded(on: f32, time: f32, duration: f32) -> f32 {
    let x = clamp(time / max(duration * 0.8, 0.001), 0.0, 1.0);
    return select(1.0, (1.0 - x) * (1.0 - x), on > 0.5);
}

fn tap(p: Pixel, i: f32, turn: f32, radius: f32) -> vec4<f32> {
    let a = i * 2.39996 + turn;
    let d = sqrt((i + 0.5) / 14.0) * radius;
    let c = nuzky_source(p.uv + vec2<f32>(cos(a), sin(a)) * d / p.size);
    return vec4<f32>(c.rgb * c.a, c.a);
}

fn effect(p: Pixel) -> vec4<f32> {
    let strength = faded(p.params[1], p.time, nuzky_duration());
    if strength <= 0.0 {
        return p.color;
    }
    let radius = p.params[0] * strength * 30.0;
    let turn = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size), 7u)) * 6.28318;
    var sum = vec4<f32>(p.color.rgb * p.color.a, p.color.a);
    sum += tap(p, 0.0, turn, radius) + tap(p, 1.0, turn, radius) + tap(p, 2.0, turn, radius) + tap(p, 3.0, turn, radius);
    sum += tap(p, 4.0, turn, radius) + tap(p, 5.0, turn, radius) + tap(p, 6.0, turn, radius) + tap(p, 7.0, turn, radius);
    sum += tap(p, 8.0, turn, radius) + tap(p, 9.0, turn, radius) + tap(p, 10.0, turn, radius) + tap(p, 11.0, turn, radius);
    sum += tap(p, 12.0, turn, radius) + tap(p, 13.0, turn, radius);
    sum /= 15.0;
    let rgb = select(vec3<f32>(0.0), sum.rgb / sum.a, sum.a > 0.0);
    return vec4<f32>(rgb, sum.a);
}
