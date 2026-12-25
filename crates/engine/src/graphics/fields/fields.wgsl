struct Field {
    top: vec4<f32>, // the top left and top right corners, canvas pixels
    foot: vec4<f32>, // the bottom right and bottom left ones
    color: vec4<f32>, // and whether it darkens with the footage
    on: vec4<f32>, // the colour of words on it, and how far the video has left the frame it had to itself
};
struct Scene {
    size: vec4<f32>, // the canvas, output pixels per canvas pixel, seconds
    video_top: vec4<f32>,
    video_foot: vec4<f32>,
    light: vec4<f32>, // the room's edge, whether there is a person, how dark the footage is, how strong the texture
    shade: vec4<f32>, // what it darkens to, and whether the frame is HLG
    over: vec4<f32>,
    ink: vec4<f32>,
    ground: vec4<f32>, // how much of the small footage a canvas shows, whether there is one, the number of fields
    footage_top: vec4<f32>,
    footage_foot: vec4<f32>,
    fields: array<Field, 32>,
};
@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var below: texture_2d<f32>;
@group(0) @binding(2) var person: texture_2d<f32>;
@group(0) @binding(3) var over: texture_2d<f32>;
@group(0) @binding(4) var ink: texture_2d<f32>;
@group(0) @binding(5) var ground: texture_2d<f32>;
@group(0) @binding(6) var smooth_: sampler;

struct Whole { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs(@builtin(vertex_index) i: u32) -> Whole {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Whole;
    out.clip = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

// How far `p` is inside the edge from `a` to `b`, the inside on its right.
fn inside(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let along = b - a;
    let size = length(along);
    if size < 0.01 {
        return 1e6;
    }
    return (along.x * (p.y - a.y) - along.y * (p.x - a.x)) / size;
}

fn covered(p: vec2<f32>, top: vec4<f32>, foot: vec4<f32>) -> f32 {
    let far = min(
        min(inside(p, top.xy, top.zw), inside(p, top.zw, foot.xy)),
        min(inside(p, foot.xy, foot.zw), inside(p, foot.zw, top.xy)),
    );
    return clamp(far * scene.size.z + 0.5, 0.0, 1.0);
}

fn soft_light(b: vec3<f32>, s: f32) -> vec3<f32> {
    let bright = select(sqrt(b), ((16.0 * b - 12.0) * b + 4.0) * b, b <= vec3<f32>(0.25));
    return select(b + (2.0 * s - 1.0) * (bright - b), b - (1.0 - 2.0 * s) * b * (1.0 - b), s <= 0.5);
}

fn grain(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x * 7.13);
}

fn outline(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(person, smooth_, uv, 0.0).a;
}

// The frames' own encoding of an SDR colour.
fn framed(c: vec3<f32>) -> vec3<f32> {
    if scene.shade.w > 0.5 {
        return nuzky_sdr_to_hlg(c);
    }
    return c;
}

@fragment
fn fs(in: Whole) -> @location(0) vec4<f32> {
    let canvas = scene.size.xy;
    let p = in.uv * canvas;
    let unit = min(canvas.x, canvas.y) / 1080.0;
    let dim = scene.light.z;
    let shade = mix(vec3<f32>(1.0), scene.shade.rgb, dim);
    var color = vec3<f32>(0.0);
    var on = vec3<f32>(1.0);
    var lit = 0.0;
    for (var k = 0; k < i32(scene.ground.w); k++) {
        let field = scene.fields[k];
        let a = covered(p, field.top, field.foot);
        color = mix(color, field.color.rgb, a);
        on = mix(on, field.on.rgb, a);
        lit = mix(lit, field.color.w, a);
    }
    let strength = scene.light.w;
    if strength > 0.0 {
        if scene.ground.z > 0.5 {
            let drift = vec2<f32>(0.48 + 0.01 * sin(scene.size.w * 0.25), 0.43);
            let at = (in.uv - 0.5) * scene.ground.xy + drift;
            // Four smooth samples hide the grid of so small a picture.
            let step = 0.5 / vec2<f32>(textureDimensions(ground));
            var sum = vec3<f32>(0.0);
            for (var k = 0; k < 4; k++) {
                let side = vec2<f32>(f32(k & 1), f32(k >> 1u)) * 2.0 - 1.0;
                sum += textureSampleLevel(ground, smooth_, at + side * step, 0.0).rgb * 0.25;
            }
            let grey = clamp((dot(sum, vec3<f32>(0.299, 0.587, 0.114)) - 0.5) * 1.5 + 0.5, 0.0, 1.0);
            color = mix(color, soft_light(color, grey), 0.46 * strength);
        }
        let speck = grain(floor(p / unit));
        let mottled = select(1.0 - 2.0 * (1.0 - color) * (1.0 - speck), 2.0 * color * speck, color <= vec3<f32>(0.5));
        // Light fields stay clean, as light does.
        let bright = dot(color, vec3<f32>(0.299, 0.587, 0.114));
        color = mix(color, mottled, mix(0.07, 0.025, smoothstep(0.35, 0.75, bright)) * strength);
    }
    let box = scene.over;
    if all(p >= box.xy) && all(p < box.zw) {
        let thing = textureSampleLevel(over, smooth_, (p - box.xy) / (box.zw - box.xy), 0.0);
        color = mix(color, thing.rgb, thing.a);
    }
    let words = scene.ink;
    if all(p >= words.xy) && all(p < words.zw) {
        color = mix(color, on, textureSampleLevel(ink, smooth_, (p - words.xy) / (words.zw - words.xy), 0.0).a);
    }
    color = framed(color * mix(vec3<f32>(1.0), shade, lit));
    let room = scene.light.x;
    // Bars round the footage turn into the field round it as soon as the video moves.
    let bars = covered(p, scene.footage_top, scene.footage_foot);
    let own_part = mix(1.0, bars, clamp(scene.fields[0].on.w * 12.0, 0.0, 1.0));
    let shown = own_part * min(
        covered(p, scene.video_top, scene.video_foot),
        clamp((p.y - room) * scene.size.z + 0.5, 0.0, 1.0),
    );
    let footage = textureSampleLevel(below, smooth_, in.uv, 0.0).rgb * shade;
    color = mix(color, footage, shown);
    if scene.light.y > 0.5 && p.y < room + 2.0 * unit {
        let own = textureSampleLevel(person, smooth_, in.uv, 0.0);
        if own.a > 0.0 {
            // The rim of the outline still holds the room they were in: draw it in and darken what is left of it.
            let near = 4.0 * unit / canvas;
            var around = own.a * 2.0;
            for (var k = 0; k < 4; k++) {
                let a = f32(k) * 1.5707963;
                let side = vec2<f32>(cos(a), sin(a));
                let slant = vec2<f32>(cos(a + 0.785398), sin(a + 0.785398));
                around += outline(in.uv + side * near) + outline(in.uv + slant * near);
            }
            let wide = 9.0 * unit / canvas;
            let deep = (outline(in.uv + vec2<f32>(wide.x, 0.0)) + outline(in.uv - vec2<f32>(wide.x, 0.0))
                + outline(in.uv - vec2<f32>(0.0, wide.y)) + outline(in.uv + vec2<f32>(0.7, -0.7) * wide)
                + outline(in.uv - 0.7 * wide)) / 5.0;
            let bright = dot(own.rgb, vec3<f32>(0.3, 0.59, 0.11));
            let dark = min(1.0, 0.16 / max(bright, 0.02));
            let rgb = own.rgb * mix(dark, 1.0, smoothstep(0.62, 1.0, deep));
            color = mix(color, rgb * shade, smoothstep(0.5, 0.8, around / 10.0));
        }
    }
    return vec4<f32>(color, 1.0);
}
