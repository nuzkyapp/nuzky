// Comic print: the light in a few flat steps with the colour strong over it, and the shadows printed as a screen of dots
// at 45 degrees that grow together where it is darkest.
fn effect(p: Pixel) -> vec4<f32> {
    let shown = nuzky_frame().zw * p.size;
    let size = p.params[0] * min(shown.x, shown.y) / 1080.0;
    let grey = vec3<f32>(0.2126, 0.7152, 0.0722);
    let at = p.uv * p.size / size;
    let turned = vec2<f32>(at.x + at.y, at.y - at.x) * 0.70710678;
    let cell = floor(turned) + vec2<f32>(0.5);
    let middle = vec2<f32>(cell.x - cell.y, cell.x + cell.y) * 0.70710678 * size / p.size;
    let shade = 1.0 - smoothstep(0.02, 0.4, dot(nuzky_source(middle).rgb, grey));
    let y = max(dot(p.color.rgb, grey), 0.001);
    let lifted = pow(y, 0.75);
    let level = mix(lifted, floor(lifted * 5.0 + 0.5) / 5.0, 0.7);
    let paper = clamp(vec3<f32>(level) + (p.color.rgb / y * level - vec3<f32>(level)) * 1.35, vec3<f32>(0.0), vec3<f32>(1.0));
    let radius = shade * 0.72;
    let edge = 0.12;
    let ink = (1.0 - smoothstep(radius - edge, radius + edge, distance(turned, cell))) * smoothstep(0.0, 0.12, shade);
    return vec4<f32>(mix(p.color.rgb, mix(paper, paper * 0.3, ink), p.params[1]), p.color.a);
}
