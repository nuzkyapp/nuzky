// A fisheye lens over what the frame shows: the middle comes closer, the picture bends away from it and the rim of the
// lens darkens the corners, which keep their place, so the frame stays filled.
fn effect(p: Pixel) -> vec4<f32> {
    let frame = nuzky_frame();
    let amount = p.params[0];
    let off = (p.uv - frame.xy) / frame.zw - vec2<f32>(0.5);
    let shown = frame.zw * p.size;
    let r = clamp(length(off * shown) / (0.5 * length(shown)), 0.0, 1.0);
    let bent = vec2<f32>(0.5) + off * mix(1.0, 0.5 + 0.5 * r * r, amount);
    let c = nuzky_source(frame.xy + bent * frame.zw);
    let rim = smoothstep(0.62, 1.0, r) * 0.85 * amount;
    return vec4<f32>(c.rgb * (1.0 - rim), c.a);
}
