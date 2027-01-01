struct Picture {
    // Samples of the picture for each pixel drawn.
    step: vec2f,
    black: f32,
    bright: f32,
    // Of red, green and blue in brightness.
    shares: vec3f,
    colours: f32,
    middle: f32,
    // What a sample is divided by, as ten bits lie in the upper ones of 16.
    shift: f32,
}

@group(0) @binding(0) var<uniform> picture: Picture;
@group(0) @binding(1) var brightness: texture_2d<u32>;
@group(0) @binding(2) var colours: texture_2d<u32>;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(index & 1) * 4.0 - 1.0, f32(index >> 1) * 4.0 - 1.0, 0.0, 1.0);
}

// The samples around `at` by swscale's bilinear weights: the two nearest, or where the picture shrinks all it covers.
fn sampled(plane: texture_2d<u32>, at: vec2f, step: vec2f) -> vec2f {
    let reach = max(step, vec2f(1.0));
    let last = vec2i(textureDimensions(plane)) - 1;
    let first = vec2i(ceil(at - reach));
    let end = vec2i(floor(at + reach));
    var sum = vec2f(0.0);
    var total = 0.0;
    for (var y = first.y; y <= end.y; y++) {
        let down = 1.0 - abs(f32(y) - at.y) / reach.y;
        for (var x = first.x; x <= end.x; x++) {
            let weight = down * (1.0 - abs(f32(x) - at.x) / reach.x);
            if weight > 0.0 {
                sum += weight * vec2f(textureLoad(plane, clamp(vec2i(x, y), vec2i(0), last), 0).rg);
                total += weight;
            }
        }
    }
    return sum / total / picture.shift;
}

@fragment
fn fs(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = position.xy * picture.step;
    let light = (sampled(brightness, at - 0.5, picture.step).r - picture.black) / picture.bright;
    let half = vec2f(textureDimensions(colours)) / vec2f(textureDimensions(brightness));
    let away = (sampled(colours, at * half - 0.5, picture.step * half) - picture.middle) / picture.colours;
    let blue = light + away.x * 2.0 * (1.0 - picture.shares.b);
    let red = light + away.y * 2.0 * (1.0 - picture.shares.r);
    let green = (light - picture.shares.r * red - picture.shares.b * blue) / picture.shares.g;
    return vec4f(clamp(vec3f(red, green, blue), vec3f(0.0), vec3f(1.0)), 1.0);
}
