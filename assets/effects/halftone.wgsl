// Comic print: the picture in a few flat, bright colours, its shadows printed as a screen of dots at 45 degrees that
// grow together where it is darkest.
fn effect(p: Pixel) -> vec4<f32> {
    let size = p.params[0];
    let grey = vec3<f32>(0.2126, 0.7152, 0.0722);
    let at = p.uv * p.size / size;
    let turned = vec2<f32>(at.x + at.y, at.y - at.x) * 0.70710678;
    let cell = floor(turned) + vec2<f32>(0.5);
    let middle = vec2<f32>(cell.x - cell.y, cell.x + cell.y) * 0.70710678 * size / p.size;
    let shade = 1.0 - smoothstep(0.02, 0.62, dot(nuzky_source(middle).rgb, grey));
    let light = pow(p.color.rgb, vec3<f32>(0.72));
    let vivid = clamp(vec3<f32>(dot(light, grey)) + (light - vec3<f32>(dot(light, grey))) * 1.5, vec3<f32>(0.0), vec3<f32>(1.0));
    let paper = floor(vivid * 6.0 + 0.5) / 6.0;
    let radius = shade * 0.72;
    let edge = 1.2 / size;
    let ink = (1.0 - smoothstep(radius - edge, radius + edge, distance(turned, cell))) * step(0.03, shade);
    return vec4<f32>(mix(p.color.rgb, mix(paper, paper * 0.22, ink), p.params[1]), p.color.a);
}
