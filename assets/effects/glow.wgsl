// A dreamy glow: the light parts of the picture spread softly over what is around them, as through a mist filter. The
// pixel's own light and 15 samples on a spiral, turned a little per pixel so they blend.
fn bright(c: vec4<f32>) -> vec3<f32> {
    let y = dot(c.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return c.rgb * c.a * smoothstep(0.5, 0.95, y);
}

fn tap(p: Pixel, i: f32, turn: f32, radius: f32) -> vec3<f32> {
    let a = i * 2.39996 + turn;
    let d = (i + 0.5) / 15.0;
    return bright(nuzky_source(p.uv + vec2<f32>(cos(a), sin(a)) * d * radius / p.size)) * (1.2 - d);
}

fn effect(p: Pixel) -> vec4<f32> {
    let amount = p.params[0];
    let shown = nuzky_frame().zw * p.size;
    let radius = p.params[1] * min(shown.x, shown.y) * 0.16;
    let turn = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size), 5u)) * 6.28318;
    var sum = tap(p, 0.0, turn, radius) + tap(p, 1.0, turn, radius) + tap(p, 2.0, turn, radius) + tap(p, 3.0, turn, radius);
    sum += tap(p, 4.0, turn, radius) + tap(p, 5.0, turn, radius) + tap(p, 6.0, turn, radius) + tap(p, 7.0, turn, radius);
    sum += tap(p, 8.0, turn, radius) + tap(p, 9.0, turn, radius) + tap(p, 10.0, turn, radius) + tap(p, 11.0, turn, radius);
    sum += tap(p, 12.0, turn, radius) + tap(p, 13.0, turn, radius) + tap(p, 14.0, turn, radius);
    let light = clamp(sum / 10.5 * amount * 1.9, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(vec3<f32>(1.0) - (vec3<f32>(1.0) - p.color.rgb) * (vec3<f32>(1.0) - light), p.color.a);
}
