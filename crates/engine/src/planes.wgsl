struct Sizes {
    width: u32,
    height: u32,
    // In words of 4 bytes.
    bright_row: u32,
    colour_row: u32,
    u_start: u32,
    v_start: u32,
    shares: vec4f,
    // How far blue and red go from brightness.
    spans: vec4f,
}

@group(0) @binding(0) var<uniform> sizes: Sizes;
@group(0) @binding(1) var drawn: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> made: array<u32>;

fn pixel(x: u32, y: i32) -> vec3f {
    let at = vec2i(i32(min(x, sizes.width - 1)), clamp(y, 0, i32(sizes.height) - 1));
    return clamp(textureLoad(drawn, at, 0).rgb, vec3f(0.0), vec3f(1.0));
}

fn brightness(rgb: vec3f) -> f32 {
    return dot(rgb, sizes.shares.rgb);
}

// Colour from two pixels beside each other and from eight rows by the bicubic weights swscale halves the height with.
fn colour(x: u32, y: u32) -> vec2f {
    var weights = array(0.4359375, 0.1203125, -0.0421875, -0.0140625);
    var sum = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        for (var side = 0u; side < 2; side++) {
            sum += weights[i] * 0.5 * (pixel(x + side, i32(y) - i) + pixel(x + side, i32(y) + 1 + i));
        }
    }
    let bright = brightness(sum);
    return vec2f(sum.b - bright, sum.r - bright) / sizes.spans.xy;
}

// Eight pixels of two rows: two words of brightness in each and a word of each colour.
@compute @workgroup_size(8, 8)
fn eight_bits(@builtin(global_invocation_id) id: vec3u) {
    let x = id.x * 8;
    let y = id.y * 2;
    if x >= sizes.width || y >= sizes.height {
        return;
    }
    for (var row = 0u; row < 2; row++) {
        for (var word = 0u; word < 2; word++) {
            if id.x * 2 + word < sizes.bright_row {
                var packed = 0u;
                for (var i = 0u; i < 4; i++) {
                    let level = 16.0 + 219.0 * brightness(pixel(x + word * 4 + i, i32(y + row)));
                    packed |= u32(level + 0.5) << (8 * i);
                }
                made[(y + row) * sizes.bright_row + id.x * 2 + word] = packed;
            }
        }
    }
    if id.x < sizes.colour_row {
        var packed = vec2u(0);
        for (var i = 0u; i < 4; i++) {
            let level = clamp(128.0 + 224.0 * colour(x + i * 2, y), vec2f(0.0), vec2f(255.0));
            packed |= vec2u(level + 0.5) << vec2u(8 * i);
        }
        made[sizes.u_start + id.y * sizes.colour_row + id.x] = packed.x;
        made[sizes.v_start + id.y * sizes.colour_row + id.x] = packed.y;
    }
}

// Two pixels of two rows: a word of brightness in each and a word of both colours, ten bits in the upper ones of 16.
@compute @workgroup_size(8, 8)
fn ten_bits(@builtin(global_invocation_id) id: vec3u) {
    let x = id.x * 2;
    let y = id.y * 2;
    if x >= sizes.width || y >= sizes.height {
        return;
    }
    for (var row = 0u; row < 2; row++) {
        let left = u32(64.5 + 876.0 * brightness(pixel(x, i32(y + row))));
        let right = u32(64.5 + 876.0 * brightness(pixel(x + 1, i32(y + row))));
        made[(y + row) * sizes.bright_row + id.x] = left << 6 | right << 22;
    }
    let level = vec2u(clamp(512.5 + 896.0 * colour(x, y), vec2f(0.0), vec2f(1023.0)));
    made[sizes.u_start + id.y * sizes.colour_row + id.x] = level.x << 6 | level.y << 22;
}
