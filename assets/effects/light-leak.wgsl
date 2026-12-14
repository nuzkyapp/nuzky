// Warm light leaking across the picture, as on film: a soft glow with a brighter streak sweeps from the top left to
// the right over the clip, lightening what it passes, and is gone from four fifths of its length on.
fn glow(uv: vec2<f32>, at: vec2<f32>, size: vec2<f32>) -> f32 {
    let d = (uv - at) / size;
    return exp(-dot(d, d));
}

fn effect(p: Pixel) -> vec4<f32> {
    let x = clamp(p.time / max(nuzky_duration() * 0.8, 0.001), 0.0, 1.0);
    let strength = p.params[0] * (1.0 - pow(1.0 - clamp(x / 0.15, 0.0, 1.0), 2.0)) * (1.0 - smoothstep(0.35, 1.0, x));
    if strength <= 0.0 {
        return p.color;
    }
    let aspect = vec2<f32>(p.size.x / max(p.size.x, p.size.y), p.size.y / max(p.size.x, p.size.y));
    let uv = p.uv * aspect;
    let sweep = mix(-0.35, 1.25, x);
    let centre = vec2<f32>(sweep, 0.15 + 0.35 * x) * aspect;
    let streak = glow(vec2<f32>(uv.x + uv.y * 0.6, 0.0), vec2<f32>(centre.x + centre.y * 0.6, 0.0), vec2<f32>(0.08, 1.0));
    let ripple = 0.75 + 0.5 * nuzky_noise(vec2<f32>(uv.x * 3.0 + p.time * 0.8, uv.y * 3.0), p.seed);
    let light = vec3<f32>(p.params[1], p.params[2], p.params[3]);
    let k = clamp((glow(uv, centre, vec2<f32>(0.55, 0.45)) * 0.9 + streak * 0.6) * ripple * strength, 0.0, 1.0);
    let lit = vec3<f32>(1.0) - (vec3<f32>(1.0) - p.color.rgb) * (vec3<f32>(1.0) - light * k);
    return vec4<f32>(mix(lit, lit + light * k * 0.35, 0.5), p.color.a);
}
