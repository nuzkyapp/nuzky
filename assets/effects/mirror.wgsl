// The middle of what the frame shows twice, facing itself: side by side, or with Side by side off one over the other.
// Position moves which half of it that is.
fn effect(p: Pixel) -> vec4<f32> {
    let frame = nuzky_frame();
    let at = (p.uv - frame.xy) / frame.zw;
    let folded = p.params[1] * 0.5 + vec2<f32>(0.5) - abs(at - vec2<f32>(0.5));
    let facing = select(vec2<f32>(at.x, folded.y), vec2<f32>(folded.x, at.y), p.params[0] > 0.5);
    return nuzky_source(frame.xy + facing * frame.zw);
}
