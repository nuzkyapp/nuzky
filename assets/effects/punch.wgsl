// A punch in: the picture jumps up to 15 % closer on the clip's first frame, holds a moment and eases back to its size
// by four fifths of the clip, so the clip ends on the picture without it. It only zooms in, so its edges never show.
fn effect(p: Pixel) -> vec4<f32> {
    let x = clamp(p.time / max(nuzky_duration() * 0.8, 0.001), 0.0, 1.0);
    let zoom = 1.0 + 0.15 * p.params[0] * (1.0 - smoothstep(0.2, 1.0, x));
    if zoom <= 1.0 {
        return p.color;
    }
    return nuzky_source(vec2<f32>(0.5) + (p.uv - vec2<f32>(0.5)) / zoom);
}
