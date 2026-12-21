// Film from an old projector: warm and faded, its light flickering and its corners dark, with grain, upright scratches
// that wander and specks of dust, sixteen pictures a second.
fn effect(p: Pixel) -> vec4<f32> {
    let amount = p.params[0];
    let frame = u32(max(p.time, 0.0) * 16.0);
    let view = nuzky_frame();
    let shown = view.zw * p.size;
    let at = (p.uv - view.xy) / view.zw;
    let shorter = min(shown.x, shown.y);
    let jump = (nuzky_random(vec3<u32>(frame, 3u, p.seed)) - 0.5) * 0.006 * amount;
    let c = nuzky_source(p.uv + vec2<f32>(0.0, jump));
    let y = dot(c.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let sepia = vec3<f32>(y) * vec3<f32>(1.07, 0.96, 0.76) + vec3<f32>(0.05, 0.035, 0.01);
    var film = (mix(c.rgb, sepia, 0.65) - vec3<f32>(0.45)) * 1.15 + vec3<f32>(0.45);
    film *= 0.92 + 0.14 * nuzky_random(vec3<u32>(frame, 8u, p.seed));
    let grain = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size / (shorter / 540.0)), frame ^ p.seed)) - 0.5;
    film += vec3<f32>(grain * 0.1);
    let slow = f32(frame / 5u);
    let first = nuzky_random(vec3<u32>(u32(slow), 21u, p.seed)) + (nuzky_random(vec3<u32>(frame, 22u, p.seed)) - 0.5) * 0.004;
    let second = nuzky_random(vec3<u32>(u32(slow * 0.5), 23u, p.seed));
    let wide = shown.x / shorter * 720.0;
    let scratches = (1.0 - smoothstep(0.3, 1.2, abs(at.x - first) * wide)) * 0.35
        + (1.0 - smoothstep(0.2, 0.9, abs(at.x - second) * wide)) * 0.2;
    film += vec3<f32>(scratches * (0.5 + 0.5 * nuzky_noise(vec2<f32>(p.uv.y * 9.0, f32(frame)), p.seed)));
    let cell = p.uv * p.size / (shorter / 9.0);
    let id = vec2<u32>(floor(cell));
    let dust = nuzky_random(vec3<u32>(id, frame ^ 77u));
    let spot = vec2<f32>(nuzky_random(vec3<u32>(id, frame ^ 78u)), nuzky_random(vec3<u32>(id, frame ^ 79u))) * 0.8 + vec2<f32>(0.1);
    let speck = step(0.97, dust) * (1.0 - smoothstep(0.015, 0.05, distance(fract(cell), spot)));
    film *= 1.0 - speck * 0.8;
    let corner = distance(at, vec2<f32>(0.5));
    film *= 1.0 - smoothstep(0.35, 0.75, corner) * 0.55;
    return vec4<f32>(mix(p.color.rgb, film, amount), c.a);
}
