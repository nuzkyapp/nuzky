// A fisheye lens: the middle comes closer, the picture bends away from it and the rim of the lens darkens the corners.
// The corners keep their place, so the frame stays filled.
fn effect(p: Pixel) -> vec4<f32> {
    let amount = p.params[0];
    let off = p.uv - vec2<f32>(0.5);
    let r = clamp(length(off) * 1.41421356, 0.0, 1.0);
    let c = nuzky_source(vec2<f32>(0.5) + off * mix(1.0, 0.45 + 0.55 * pow(r, 1.5), amount));
    let rim = smoothstep(0.72, 1.02, r) * 0.75 * amount;
    return vec4<f32>(c.rgb * (1.0 - rim), c.a);
}
