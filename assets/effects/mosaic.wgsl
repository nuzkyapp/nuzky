// What a Mosaic transition draws over its two clips as they blend, never on a clip by itself. Progress runs from 0 to 1
// over the transition: square blocks grow until the cut, to a twelfth of the picture's shorter side, and shrink after it.
fn effect(p: Pixel) -> vec4<f32> {
    let near = 1.0 - abs(p.params[0] * 2.0 - 1.0);
    let block = near * near * min(p.size.x, p.size.y) / 12.0;
    if block < 1.5 {
        return p.color;
    }
    return nuzky_source(vec2<f32>(0.5) + (floor((p.uv - vec2<f32>(0.5)) * p.size / block) + 0.5) * block / p.size);
}
