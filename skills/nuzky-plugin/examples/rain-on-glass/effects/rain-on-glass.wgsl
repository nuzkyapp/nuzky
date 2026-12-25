// A wet window. Every drop is a small lens that shows the picture upside down and sharp; the pane between is misty.
// params: 0 rain, 1 mist.

// One drop in each cell of a grid: how far it bends the picture (xy) and how much of the pixel it covers (z).
fn still_drops(at: vec2<f32>, cells: f32, rain: f32, time: f32, seed: u32) -> vec3<f32> {
    let cell = floor(at * cells);
    let id = vec3<u32>(bitcast<vec2<u32>>(vec2<i32>(cell)), seed);
    let random = vec3<f32>(nuzky_random(id), nuzky_random(id + vec3<u32>(0u, 0u, 1u)), nuzky_random(id + vec3<u32>(0u, 0u, 2u)));
    let centre = 0.3 + 0.4 * random.xy;
    let age = fract(time * 0.12 + random.z);
    let radius = (0.14 + 0.24 * random.x) * smoothstep(0.0, 0.08, age) * (1.0 - age * 0.6);
    let away = fract(at * cells) - centre;
    let inside = step(1.0 - rain, random.y) * (1.0 - smoothstep(radius * 0.75, radius + 0.02, length(away)));
    return vec3<f32>(-away / max(radius, 0.01), inside);
}

// Drops that run down their column in jerks and leave a thin wet trail above them.
fn running_drops(at: vec2<f32>, columns: f32, rain: f32, time: f32, seed: u32) -> vec3<f32> {
    let column = floor(at.x * columns);
    let id = vec3<u32>(u32(i32(column)), 7u, seed);
    let start = nuzky_random(id);
    let speed = 0.10 + 0.16 * nuzky_random(id + vec3<u32>(1u, 0u, 0u));
    let run = time * speed + start * 3.0;
    let fall = fract(run + 0.045 * sin(run * 40.0)) * 1.5 - 0.2;
    let sway = 0.5 + 0.22 * sin(at.y * 9.0 + start * 40.0);
    let away = vec2<f32>(fract(at.x * columns) - sway, (at.y - fall) * columns * 0.7);
    let on = step(1.0 - rain * 0.8, nuzky_random(id + vec3<u32>(2u, 0u, 0u)));
    let drop = 1.0 - smoothstep(0.17, 0.23, length(away));
    let above = smoothstep(0.02, 0.0, at.y - fall) * smoothstep(-0.45, 0.0, at.y - fall);
    let trail = above * (1.0 - smoothstep(0.03, 0.09, abs(away.x)));
    let bend = mix(vec2<f32>(-away.x * 5.0, 0.0), -away / 0.2, drop);
    return vec3<f32>(bend, on * max(drop, trail * 0.8));
}

fn over(below: vec3<f32>, above: vec3<f32>) -> vec3<f32> {
    return mix(below, above, step(below.z, above.z));
}

fn effect(p: Pixel) -> vec4<f32> {
    let rain = p.params[0];
    let frame = nuzky_frame();
    let shape = vec2<f32>(p.size.x * frame.z / max(p.size.y * frame.w, 1.0), 1.0);
    let at = (p.uv - frame.xy) / frame.zw * shape;
    var wet = still_drops(at, 24.0, rain * 0.75, p.time, p.seed);
    wet = over(wet, still_drops(at + 0.37, 10.0, rain * 0.85, p.time * 0.7, p.seed + 11u));
    wet = over(wet, running_drops(at, 7.0, rain, p.time, p.seed + 23u));
    let covered = clamp(wet.z, 0.0, 1.0);

    let reach = vec2<f32>(p.params[1] * 0.020) / shape * frame.zw;
    var mist = p.color.rgb * 2.0;
    mist += nuzky_source(p.uv + reach * vec2<f32>(1.0, 0.4)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(-0.4, 1.0)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(-1.0, -0.4)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(0.4, -1.0)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(1.6, -1.6)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(-1.6, 1.6)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(1.8, 1.8)).rgb;
    mist += nuzky_source(p.uv + reach * vec2<f32>(-1.8, -1.8)).rgb;
    mist = mix(mist / 10.0, vec3<f32>(0.74, 0.79, 0.83), 0.16 * p.params[1]);

    let lens = nuzky_source(p.uv + wet.xy * 0.13 / shape * frame.zw).rgb;
    let shine = 0.45 * smoothstep(0.45, 0.95, dot(wet.xy, vec2<f32>(0.6, 0.8)));
    let shade = 0.45 * smoothstep(0.5, 1.05, length(wet.xy));
    let drop = lens * (1.08 - shade) + shine;
    return vec4<f32>(mix(mist, drop, covered), p.color.a);
}
