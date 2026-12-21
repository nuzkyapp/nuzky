// One half of the picture mirrored onto the other: the left half onto the right one, or with Upright off the top half
// onto the bottom one.
fn effect(p: Pixel) -> vec4<f32> {
    let folded = 0.5 - abs(p.uv - vec2<f32>(0.5));
    let across = p.params[0] > 0.5;
    return nuzky_source(select(vec2<f32>(p.uv.x, folded.y), vec2<f32>(folded.x, p.uv.y), across));
}
