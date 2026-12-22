// What happens to the averaged picture of a 3D scene: its glow, its place in the layer, its colours for the screen.

struct Post {
    rect: vec4<f32>, // the view in the layer: left, top, width, height
    background: vec4<f32>, // linear, with its opacity
    mood: vec4<f32>, // darkening of the footage, feather, glow, opacity
    overlay: vec4<f32>, // the 2D picture in the layer: left, top, width, height; none at 0 width
    step: vec4<f32>, // texel of the source; whether the source is HLG; the layer's height over its width
};
@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var one: texture_2d<f32>;
@group(0) @binding(2) var two: texture_2d<f32>;
@group(0) @binding(3) var three: texture_2d<f32>;
@group(0) @binding(4) var smooth_: sampler;
@group(0) @binding(5) var over: texture_2d<f32>; // straight alpha

fn texel(p: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    let c = textureLoad(over, clamp(p, vec2<i32>(0), size - 1), 0);
    return vec4<f32>(c.rgb * c.a, c.a);
}

struct Whole {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Whole {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Whole;
    out.clip = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn unsqueeze(c: vec3<f32>) -> vec3<f32> {
    let m = min(max(c.r, max(c.g, c.b)), 0.985);
    return c / (1.0 - m);
}

// Copies the footage small and in linear light, for the scene to mirror.
@fragment
fn around(in: Whole) -> @location(0) vec4<f32> {
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < 4; y += 1) {
        for (var x = 0; x < 4; x += 1) {
            var c = textureSampleLevel(one, smooth_, in.uv + (vec2<f32>(f32(x), f32(y)) - 1.5) * post.step.xy / 4.0, 0.0).rgb;
            if post.step.z > 0.5 {
                c = nuzky_hdr_to_sdr(c, 2.0);
            }
            sum += pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
        }
    }
    return vec4<f32>(sum / 16.0, 1.0);
}

@fragment
fn copy(in: Whole) -> @location(0) vec4<f32> {
    return textureLoad(one, vec2<i32>(in.clip.xy), 0);
}

// Half the size, each pixel from a soft neighbourhood.
@fragment
fn down(in: Whole) -> @location(0) vec4<f32> {
    let s = post.step.xy;
    var c = textureSampleLevel(one, smooth_, in.uv, 0.0) * 4.0;
    c += textureSampleLevel(one, smooth_, in.uv + vec2<f32>(-s.x, -s.y), 0.0);
    c += textureSampleLevel(one, smooth_, in.uv + vec2<f32>(s.x, -s.y), 0.0);
    c += textureSampleLevel(one, smooth_, in.uv + vec2<f32>(-s.x, s.y), 0.0);
    c += textureSampleLevel(one, smooth_, in.uv + vec2<f32>(s.x, s.y), 0.0);
    return c / 8.0;
}

// What is bright enough to glow.
@fragment
fn bright(in: Whole) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(one, smooth_, in.uv, 0.0);
    let solid = unsqueeze(select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.001)) * c.a;
    let light = textureSampleLevel(two, smooth_, in.uv, 0.0).rgb;
    let sum = solid + light * 0.25;
    let peak = max(sum.r, max(sum.g, sum.b));
    return vec4<f32>(min(sum * smoothstep(0.85, 2.2, peak), vec3<f32>(12.0)), 0.0);
}

// The smaller glow spread over the larger one.
@fragment
fn up(in: Whole) -> @location(0) vec4<f32> {
    let s = post.step.xy;
    var c = vec4<f32>(0.0);
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let w = f32((2 - abs(x)) * (2 - abs(y)));
            c += textureSampleLevel(two, smooth_, in.uv + vec2<f32>(f32(x), f32(y)) * s, 0.0) * w;
        }
    }
    return textureSampleLevel(one, smooth_, in.uv, 0.0) * post.step.w + c / 16.0;
}

// Keeps colours as picked up to near white and rolls brighter light off (Khronos PBR Neutral).
fn neutral(color: vec3<f32>) -> vec3<f32> {
    let start = 0.76;
    let low = min(color.r, min(color.g, color.b));
    let offset = select(0.04, low - 6.25 * low * low, low < 0.08);
    let c = color - offset;
    let peak = max(c.r, max(c.g, c.b));
    if peak < start {
        return c;
    }
    let d = 1.0 - start;
    let top = 1.0 - d * d / (peak + d - start);
    let g = 1.0 - 1.0 / (0.06 * (peak - top) + 1.0);
    return mix(c * top / peak, vec3<f32>(top), g);
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    return pow(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(1.0 / 2.2));
}

// The scene in its place in the layer, over its background, with the graphic's 2D picture on top; straight alpha.
@fragment
fn finish(in: Whole) -> @location(0) vec4<f32> {
    let p = (in.uv - post.rect.xy) / post.rect.zw;
    // The view's edges melt into the footage where they are not the frame's own.
    let feather = max(post.mood.y, 1e-4);
    let open = vec4<f32>(
        select(p.x / feather, 1.0, post.rect.x <= 0.001),
        select(p.y / feather, 1.0, post.rect.y <= 0.001),
        select((1.0 - p.x) / feather, 1.0, post.rect.x + post.rect.z >= 0.999),
        select((1.0 - p.y) / feather, 1.0, post.rect.y + post.rect.w >= 0.999),
    );
    let e = smoothstep(vec4<f32>(0.0), vec4<f32>(1.0), open);
    let edge = e.x * e.y * e.z * e.w;
    let shown = edge * post.mood.w;
    let aside = (p - 0.5) * 2.0;
    let corner = 1.0 - post.step.z * smoothstep(0.5, 1.7, dot(aside, aside)) * smoothstep(0.0, 1.0, post.background.a);
    let c = textureSampleLevel(one, smooth_, p, 0.0);
    let beams = textureSampleLevel(two, smooth_, p, 0.0).rgb;
    let halo = 1.0 - exp(-textureSampleLevel(three, smooth_, p, 0.0).rgb * post.mood.z);
    let light = beams + halo * (1.0 - beams);
    var out = vec4<f32>(encode(post.background.rgb) * post.background.a, post.background.a);
    out = vec4<f32>(out.rgb * (1.0 - post.mood.x), out.a + post.mood.x * (1.0 - out.a));
    let solid = encode(neutral(unsqueeze(select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.001))));
    out = vec4<f32>(solid * c.a, c.a) + out * (1.0 - c.a);
    let glow = encode(light);
    let much = max(glow.r, max(glow.g, glow.b));
    out = vec4<f32>(out.rgb + glow * (1.0 - out.rgb), out.a + much * (1.0 - out.a));
    out = vec4<f32>(out.rgb * corner, out.a);
    // A trace of noise keeps soft gradients from showing steps in 8 bits.
    let n = fract(52.9829189 * fract(dot(in.clip.xy, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    // And a little moving grain, as footage has, so the scene does not look cleaner than what it stands in.
    let g = fract(sin(dot(floor(in.clip.xy) + fract(post.step.x) * 311.0, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
    out = vec4<f32>(max(out.rgb + (n / 255.0 + g * 0.014) * out.a, vec3<f32>(0.0)), out.a) * shown;
    if post.overlay.z > 0.0 {
        let q = (in.uv - post.overlay.xy) / post.overlay.zw;
        if all(q >= vec2<f32>(0.0)) && all(q <= vec2<f32>(1.0)) {
            let size = vec2<i32>(textureDimensions(over));
            let at = q * vec2<f32>(size) - 0.5;
            let i = vec2<i32>(floor(at));
            let f = fract(at);
            let top = mix(texel(i, size), texel(i + vec2<i32>(1, 0), size), f.x);
            let bottom = mix(texel(i + vec2<i32>(0, 1), size), texel(i + 1, size), f.x);
            let o = mix(top, bottom, f.y);
            out = o + out * (1.0 - o.a);
        }
    }
    let a = clamp(out.a, 0.0, 1.0);
    return vec4<f32>(select(vec3<f32>(0.0), clamp(out.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0)), a > 0.0), a);
}
