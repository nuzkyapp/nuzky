// What a Whip up or Whip down transition draws over its two clips as they slide, never on a clip by itself: the streak
// of a camera swung up or down, longest at the cut. 16 samples along the way it moves, each pixel's shifted a little so
// they blend.
fn tap(p: Pixel, i: f32, jitter: f32, reach: f32) -> vec4<f32> {
    return nuzky_source(p.uv + vec2<f32>(0.0, ((i + jitter) / 16.0 - 0.5) * reach));
}

fn effect(p: Pixel) -> vec4<f32> {
    let swing = sin(3.14159265 * clamp(p.params[0], 0.0, 1.0));
    let reach = 0.22 * swing * swing;
    let jitter = nuzky_random(vec3<u32>(vec2<u32>(p.uv * p.size), 17u));
    var sum = tap(p, 0.0, jitter, reach) + tap(p, 1.0, jitter, reach) + tap(p, 2.0, jitter, reach) + tap(p, 3.0, jitter, reach);
    sum += tap(p, 4.0, jitter, reach) + tap(p, 5.0, jitter, reach) + tap(p, 6.0, jitter, reach) + tap(p, 7.0, jitter, reach);
    sum += tap(p, 8.0, jitter, reach) + tap(p, 9.0, jitter, reach) + tap(p, 10.0, jitter, reach) + tap(p, 11.0, jitter, reach);
    sum += tap(p, 12.0, jitter, reach) + tap(p, 13.0, jitter, reach) + tap(p, 14.0, jitter, reach);
    return (sum + p.color) / 16.0;
}
