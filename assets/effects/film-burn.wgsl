// What a Film burn transition draws over its two clips as they blend, never on a clip by itself. Progress runs from 0 to 1 over
// the transition: warm light creeps in from the edges in uneven patches, covers the picture at the cut and burns away.
fn effect(p: Pixel) -> vec4<f32> {
    let progress = p.params[0];
    let near = 1.0 - abs(progress * 2.0 - 1.0);
    if near <= 0.0 {
        return p.color;
    }
    let longer = max(p.size.x, p.size.y);
    let at = p.uv * p.size / longer;
    let drift = progress * 1.4;
    let cloud = nuzky_noise(at * 2.6 + vec2<f32>(drift, -drift * 0.6), 41u) * 0.65
        + nuzky_noise(at * 6.0 - vec2<f32>(drift * 1.5, drift), 42u) * 0.35;
    let side = abs(p.uv - vec2<f32>(0.5)) * 2.0;
    let edge = max(side.x, side.y);
    let reach = near * 1.6 - 0.55;
    let heat = clamp(smoothstep(0.0, 0.75, cloud * 0.8 + edge * 0.45 - 0.75 + reach), 0.0, 1.0);
    let red = vec3<f32>(0.85, 0.16, 0.03);
    let orange = vec3<f32>(1.0, 0.55, 0.14);
    let white = vec3<f32>(1.0, 0.95, 0.82);
    let light = mix(mix(red, orange, smoothstep(0.1, 0.5, heat)), white, smoothstep(0.7, 1.0, heat));
    let lit = vec3<f32>(1.0) - (vec3<f32>(1.0) - p.color.rgb) * (vec3<f32>(1.0) - light * heat);
    return vec4<f32>(mix(lit, light, smoothstep(0.55, 1.0, heat)), p.color.a);
}
