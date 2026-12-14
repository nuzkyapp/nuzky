// A flash of light at the start of the clip that dies away over it: the picture lit toward the colour, the light
// parts first, and nothing from four fifths of its length on, so the clip ends on the picture without it.
fn effect(p: Pixel) -> vec4<f32> {
    let x = clamp(p.time / max(nuzky_duration() * 0.8, 0.001), 0.0, 1.0);
    let k = p.params[0] * pow(1.0 - x, 3.0);
    if k <= 0.0 {
        return p.color;
    }
    let light = vec3<f32>(p.params[1], p.params[2], p.params[3]);
    let lit = vec3<f32>(1.0) - (vec3<f32>(1.0) - p.color.rgb) * (vec3<f32>(1.0) - light * k);
    return vec4<f32>(mix(lit, light, k * k * 0.45), p.color.a);
}
