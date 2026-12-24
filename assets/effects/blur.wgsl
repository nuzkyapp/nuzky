// A soft blur: the pixel and 14 samples on a spiral up to 30 canvas pixels away, turned a little per pixel so the
// samples blend instead of showing as copies.
fn effect(p: Pixel) -> vec4<f32> {
    let strength = faded(p.params[1], p.time, nuzky_duration());
    if strength <= 0.0 {
        return p.color;
    }
    let radius = p.params[0] * strength * 30.0;
    let turn = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size), 7u)) * 6.28318;
    return soft(p, turn, radius);
}
