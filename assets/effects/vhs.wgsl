// A worn video tape: colour smeared to the right of soft luma, rows that wobble, a band of static rolling up the
// picture and faint lines. Tape holds about 240 lines, so its rows are measured against the shorter side of what the frame shows.
fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn effect(p: Pixel) -> vec4<f32> {
    let amount = p.params[0];
    let frame = u32(max(p.time, 0.0) * 24.0);
    let view = nuzky_frame();
    let shown = view.zw * p.size;
    let unit = min(shown.x, shown.y) / 1080.0;
    let down = (p.uv.y - view.y) / view.w;
    let row = floor(p.uv.y * p.size.y / (4.0 * unit));
    let wobble = (nuzky_noise(vec2<f32>(row * 0.09, p.time * 7.0), p.seed) - 0.5) * 10.0;
    let roll = fract(down + p.time * 0.17);
    let band = smoothstep(0.0, 0.03, roll) * (1.0 - smoothstep(0.05, 0.09, roll));
    let tear = (nuzky_random(vec3<u32>(u32(row), frame, p.seed)) - 0.5) * 30.0 * band;
    let shift = (wobble + tear) * amount * unit / p.size.x;
    let px = unit / p.size.x;
    let at = p.uv + vec2<f32>(shift, 0.0);
    let here = nuzky_source(at);
    let soft = (luma(nuzky_source(at - vec2<f32>(2.5 * px, 0.0)).rgb) + luma(here.rgb) * 2.0 + luma(nuzky_source(at + vec2<f32>(2.5 * px, 0.0)).rgb)) / 4.0;
    let smear = (nuzky_source(at - vec2<f32>(5.0 * px, 0.0)).rgb + nuzky_source(at - vec2<f32>(11.0 * px, 0.0)).rgb + nuzky_source(at - vec2<f32>(18.0 * px, 0.0)).rgb) / 3.0;
    let chroma = (smear - vec3<f32>(luma(smear))) * vec3<f32>(1.15, 0.95, 1.1);
    let grain = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size / (3.0 * unit)), frame ^ p.seed)) - 0.5;
    let snow = step(0.86, nuzky_random(vec3<u32>(u32(p.uv.x * p.size.x / (9.0 * unit)), u32(row), frame ^ 99u))) * band;
    let lines = 1.0 - 0.1 * (0.5 + 0.5 * cos(p.uv.y * p.size.y / (4.0 * unit) * 6.2831853));
    var tape = (vec3<f32>(soft) + chroma) * 0.9 + vec3<f32>(0.045, 0.04, 0.055);
    tape = (tape + vec3<f32>(grain * 0.08)) * lines + vec3<f32>(snow * 0.28);
    return vec4<f32>(mix(p.color.rgb, tape, clamp(amount * 1.6, 0.0, 1.0)), here.a);
}
