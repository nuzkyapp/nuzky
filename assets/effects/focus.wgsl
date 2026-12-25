// Everything but the middle of what the frame shows out of focus, as through a lens opened wide: the pixel and 14 samples on a
// spiral that grows towards the edges, turned a little per pixel so they blend.
fn effect(p: Pixel) -> vec4<f32> {
    let frame = nuzky_frame();
    let shown = frame.zw * p.size;
    let shorter = min(shown.x, shown.y);
    let off = length(((p.uv - frame.xy) / frame.zw - vec2<f32>(0.5)) * shown / vec2<f32>(shorter, mix(shorter, shown.y, 0.8)));
    let sharp = p.params[1] * 0.5;
    let radius = p.params[0] * shorter * 0.035 * smoothstep(sharp, sharp + 0.35, off);
    if radius < 0.25 {
        return p.color;
    }
    let turn = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size), 13u)) * 6.28318;
    return soft(p, turn, radius);
}
