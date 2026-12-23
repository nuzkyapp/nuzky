// Blue shadows, amber light. params: 0 strength, 1 warmth.
fn effect(p: Pixel) -> vec4<f32> {
    let light = dot(p.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    // Shadows sink a little and whites stop short of paper white.
    let curved = mix(light, light * light * (3.0 - 2.0 * light), 0.45) * 0.95 + 0.015;
    var rgb = p.color.rgb * (curved / max(light, 0.001));

    let blue = vec3<f32>(-0.050, 0.004, 0.085);
    let amber = mix(vec3<f32>(0.035, 0.012, -0.040), vec3<f32>(0.105, 0.038, -0.095), p.params[1]);
    rgb += blue * (1.0 - smoothstep(0.0, 0.50, light)) + amber * smoothstep(0.30, 0.85, light);

    // Reds and oranges, where skin is, keep most of their colour; greens and blues give some up.
    let warm = clamp((p.color.r - max(p.color.g, p.color.b)) * 5.0, 0.0, 1.0);
    let grey = vec3<f32>(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)));
    rgb = mix(grey, rgb, mix(0.78, 0.98, warm));
    return vec4<f32>(mix(p.color.rgb, clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), p.params[0]), p.color.a);
}
