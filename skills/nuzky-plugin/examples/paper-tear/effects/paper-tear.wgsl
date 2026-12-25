// A sheet with the outgoing clip printed on it is torn away to the right; the next clip lies under it.
// params: 0 roughness, 1..3 paper (red, green, blue).

// How far the tear strays from a straight line at a height, in shares of the frame's height: its slow curve, which the
// shadow follows, and the ragged edge on it.
fn curved(y: f32, seed: u32) -> f32 {
    return (nuzky_noise(vec2<f32>(y * 3.0, 0.5), seed) - 0.5) * 0.20;
}

fn ragged(y: f32, seed: u32) -> f32 {
    let middle = nuzky_noise(vec2<f32>(y * 11.0, 4.5), seed + 1u) - 0.5;
    let fine = nuzky_noise(vec2<f32>(y * 46.0, 9.5), seed + 2u) - 0.5;
    let fibre = nuzky_noise(vec2<f32>(y * 170.0, 2.5), seed + 3u) - 0.5;
    return middle * 0.075 + fine * 0.026 + fibre * 0.009;
}

fn transition(p: Pixel) -> vec4<f32> {
    let shape = p.size.x / max(p.size.y, 1.0);
    let at = vec2<f32>(p.uv.x * shape, p.uv.y);
    // Slow at first, as the sheet gives, then in one go.
    let go = p.progress * p.progress * (3.0 - 2.0 * p.progress);
    let rough = 0.25 + 0.75 * p.params[0];
    let line = -0.20 + (shape + 0.40) * go + (0.5 - at.y) * 0.22 * sin(3.14159265 * go) + curved(at.y, p.seed) * rough;
    let tear = line + ragged(at.y, p.seed) * rough;
    // The layer of paper under the print tears a little behind it, so its white core shows.
    let core = 0.012 + 0.030 * rough * nuzky_noise(vec2<f32>(at.y * 17.0, 21.5), p.seed + 5u);

    let below = nuzky_to(p.uv);
    // The sheet lifts at the tear and slides away with it.
    let lift = max(0.0, 0.16 - (at.x - tear)) * go * 0.35;
    let sheet = nuzky_from(vec2<f32>((at.x - 0.05 * go + lift * 0.4) / shape, p.uv.y));

    let shadow = 2.0 * go * (1.0 - go) * smoothstep(-0.13, 0.03, at.x - line);
    let under = vec4<f32>(below.rgb * (1.0 - shadow), below.a);
    let grain = 0.90 + 0.14 * nuzky_noise(at * 190.0, p.seed + 7u);
    let paper = vec4<f32>(vec3<f32>(p.params[1], p.params[2], p.params[3]) * grain, 1.0);
    let bend = 1.0 - 0.22 * go * (1.0 - smoothstep(0.0, 0.10, at.x - tear - core));
    let print = vec4<f32>(sheet.rgb * bend, sheet.a);

    let soft = 1.5 / max(p.size.y, 1.0);
    let torn = mix(under, paper, smoothstep(-soft, soft, at.x - tear));
    return mix(torn, print, smoothstep(-soft, soft, at.x - tear - core));
}
