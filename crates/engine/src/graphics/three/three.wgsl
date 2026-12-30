// Draws a 3D scene several times over, each time with the camera, the lights and the shutter moved a little, and
// averages the pictures: soft shadows, light from all around, depth of field, motion blur and smooth edges come from
// one mechanism, the same in the preview and the export.

struct nuzky_light {
    pos: vec4<f32>, // where it is; kind: 0 directional, 1 spot, 2 point
    dir: vec4<f32>, // where it shines; cosine of the cone's edge
    color: vec4<f32>, // times its intensity; cosine where the cone starts to fade
    misc: vec4<f32>, // its shadow map or -1, haze, distance to its target, texel of its map in the world
    vp: mat4x4<f32>,
};
struct nuzky_box {
    dir: vec4<f32>,
    right: vec4<f32>, // over half its width
    up: vec4<f32>,
    color: vec4<f32>,
};
struct nuzky_globals {
    vp: mat4x4<f32>,
    inv: mat4x4<f32>,
    sky: mat4x4<f32>,
    eye: vec4<f32>, // position; how far through the shutter
    sky_dir: vec4<f32>, // towards this sample's piece of sky; how much the sky's shadow darkens
    top: vec4<f32>, // colour of the light from above; how bright the surroundings are
    side: vec4<f32>, // from the sides; how much of the footage they show
    bottom: vec4<f32>, // from below; texel of the sky's shadow map in the world
    counts: vec4<f32>, // lights, softboxes, sample, samples
    size: vec4<f32>, // pixels of the view, scene seconds, whether the footage is HLG
    to_frame: vec4<f32>, // the layer's axes in the frame
    offset: vec4<f32>, // the layer's corner in the frame; whether there is footage
    view: vec4<f32>, // the view in the layer: left, top, width, height
    background: vec4<f32>, // linear, with its opacity
    mood: vec4<f32>, // how much the footage is darkened, feather of the view, glow, opacity
    floor: vec4<f32>, // height, 0 none 1 shadows only 2 coloured, how far it reaches, roughness
    floor_color: vec4<f32>, // linear; how dark its shadows are
    wall: vec4<f32>,
    wall_color: vec4<f32>,
    centre: vec4<f32>, // of what the scene holds, and its radius
    rim: vec4<f32>, // the light along edges, which lifts a body off what is behind it; its strength
    lens: vec4<f32>, // how far in pixels a point blurs per sample, one over the focus distance, the most; the person's room
    lights: array<nuzky_light, 6>,
    boxes: array<nuzky_box, 6>,
};
@group(0) @binding(0) var<uniform> nuzky: nuzky_globals;
@group(0) @binding(1) var nuzky_shadows: texture_depth_2d_array;
@group(0) @binding(2) var nuzky_compare: sampler_comparison;
@group(0) @binding(3) var nuzky_frame: texture_2d<f32>;
@group(0) @binding(4) var nuzky_around: texture_2d<f32>;
@group(0) @binding(5) var nuzky_linear: sampler;
@group(0) @binding(6) var nuzky_solid: texture_2d<f32>;
@group(1) @binding(0) var nuzky_picture: texture_2d<f32>;

// What a material's own code gets and gives back.
struct Surface {
    position: vec3<f32>, // in the body's own units
    normal: vec3<f32>, // in the world
    view: vec3<f32>, // towards the eye, in the world
    uv: vec2<f32>,
    face: f32, // 0 the front, 1 the edge, 2 the back
    color: vec3<f32>, // linear
    opacity: f32,
    metalness: f32,
    roughness: f32,
    emissive: vec3<f32>,
    time: f32,
    index: f32,
};

struct nuzky_vertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) local: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) @interpolate(flat) part: f32,
    @location(5) @interpolate(flat) color: vec4<f32>,
    @location(6) @interpolate(flat) edge: vec4<f32>,
    @location(7) @interpolate(flat) mat: vec4<f32>,
    @location(8) @interpolate(flat) more: vec4<f32>,
};
struct nuzky_in {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) part: f32,
    @location(4) a0: vec4<f32>,
    @location(5) a1: vec4<f32>,
    @location(6) a2: vec4<f32>,
    @location(7) b0: vec4<f32>,
    @location(8) b1: vec4<f32>,
    @location(9) b2: vec4<f32>,
    @location(10) color: vec4<f32>, // linear, opacity
    @location(11) edge: vec4<f32>, // the edge's colour; emissive
    @location(12) mat: vec4<f32>, // metalness, roughness, clearcoat, glass
    @location(13) more: vec4<f32>, // grain, its size, index, 1 with a picture, 2 the person of the footage
    @location(14) pull: vec4<f32>, // how far a box's corners are pulled apart; 1 for a box
};

@vertex
fn nuzky_vs(v: nuzky_in) -> nuzky_vertex {
    let k = nuzky.eye.w;
    let r0 = mix(v.a0, v.b0, k);
    let r1 = mix(v.a1, v.b1, k);
    let r2 = mix(v.a2, v.b2, k);
    let pulled = v.pos + sign(v.pos) * v.pull.xyz;
    let p = vec4<f32>(pulled, 1.0);
    var out: nuzky_vertex;
    out.world = vec3<f32>(dot(r0, p), dot(r1, p), dot(r2, p));
    // Normals go through the cofactors, so a stretched body stays lit right.
    let n = vec3<f32>(
        dot(cross(r1.xyz, r2.xyz), v.normal),
        dot(cross(r2.xyz, r0.xyz), v.normal),
        dot(cross(r0.xyz, r1.xyz), v.normal),
    );
    out.normal = n * sign(dot(r0.xyz, cross(r1.xyz, r2.xyz)));
    out.clip = nuzky.vp * vec4<f32>(out.world, 1.0);
    out.local = pulled;
    // A box shows its picture over its whole front, however far its corners are.
    let half = abs(v.pos.xy) / max(2.0 * abs(v.uv - 0.5), vec2<f32>(1e-4));
    let whole = 0.5 + sign(v.uv - 0.5) * abs(pulled.xy) / (2.0 * max(half + v.pull.xy, vec2<f32>(1e-4)));
    out.uv = select(v.uv, whole, v.pull.w > 0.5);
    out.part = v.part;
    out.color = v.color;
    out.edge = v.edge;
    out.mat = v.mat;
    out.more = v.more;
    return out;
}

fn nuzky_hash3(p: vec3<f32>) -> f32 {
    var v = bitcast<vec3<u32>>(vec3<i32>(p)) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    return f32(v.x >> 8u) / 16777216.0;
}

// Smooth noise over space, 0..1.
fn nuzky_noise3(p: vec3<f32>) -> f32 {
    let c = floor(p);
    let q = p - c;
    let f = q * q * (3.0 - 2.0 * q);
    let x0 = mix(nuzky_hash3(c), nuzky_hash3(c + vec3<f32>(1.0, 0.0, 0.0)), f.x);
    let x1 = mix(nuzky_hash3(c + vec3<f32>(0.0, 1.0, 0.0)), nuzky_hash3(c + vec3<f32>(1.0, 1.0, 0.0)), f.x);
    let x2 = mix(nuzky_hash3(c + vec3<f32>(0.0, 0.0, 1.0)), nuzky_hash3(c + vec3<f32>(1.0, 0.0, 1.0)), f.x);
    let x3 = mix(nuzky_hash3(c + vec3<f32>(0.0, 1.0, 1.0)), nuzky_hash3(c + vec3<f32>(1.0, 1.0, 1.0)), f.x);
    return mix(mix(x0, x1, f.y), mix(x2, x3, f.y), f.z);
}

fn nuzky_lin(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn nuzky_shadow(vp: mat4x4<f32>, map: f32, p: vec3<f32>, soft: f32) -> f32 {
    let c = vp * vec4<f32>(p, 1.0);
    let q = c.xyz / c.w;
    if c.w <= 0.0 || any(abs(q.xy) > vec2<f32>(1.0)) || q.z >= 1.0 {
        return 1.0;
    }
    let uv = vec2<f32>(q.x, -q.y) * 0.5 + 0.5;
    let texel = soft / f32(textureDimensions(nuzky_shadows).x);
    var sum = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            sum += textureSampleCompareLevel(nuzky_shadows, nuzky_compare, uv + vec2<f32>(f32(x), f32(y)) * texel, i32(map), q.z);
        }
    }
    return sum / 9.0;
}

// The light a lamp sends to `p`: towards it, how strong, and what is in its way.
fn nuzky_lamp(i: i32, p: vec3<f32>, n: vec3<f32>) -> vec4<f32> {
    let l = nuzky.lights[i];
    var to = -l.dir.xyz;
    var strength = 1.0;
    if l.pos.w > 0.5 {
        let d = l.pos.xyz - p;
        let far = max(length(d), 1e-3);
        to = d / far;
        strength = min(l.misc.z * l.misc.z / (far * far), 16.0);
        if l.pos.w < 1.5 {
            strength *= smoothstep(l.dir.w, l.color.w, dot(-to, l.dir.xyz));
        }
    }
    if l.misc.x >= 0.0 && strength > 0.0 {
        let grazing = 1.0 - max(dot(n, to), 0.0);
        strength *= nuzky_shadow(l.vp, l.misc.x, p + n * l.misc.w * (1.0 + 2.0 * grazing) + to * l.misc.w, 1.5);
    }
    return vec4<f32>(to, strength);
}

fn nuzky_sky(p: vec3<f32>, n: vec3<f32>) -> f32 {
    // The piece of sky lights only what faces it; twice, as half the pieces lie behind a surface on average.
    let facing = clamp(dot(n, nuzky.sky_dir.xyz) * 4.0, 0.0, 1.0);
    if nuzky.sky_dir.w * facing <= 0.0 {
        return 1.0;
    }
    let open = nuzky_shadow(nuzky.sky, 0.0, p + n * nuzky.bottom.w * 2.0 + nuzky.sky_dir.xyz * nuzky.bottom.w, 2.0);
    return 1.0 - nuzky.sky_dir.w * (1.0 - open) * facing;
}

// The footage as it surrounds the scene: what is in front of the picture mirrors what is in it.
fn nuzky_footage(d: vec3<f32>, rough: f32) -> vec3<f32> {
    let uv = vec2<f32>(0.5 + d.x * 0.42, 0.5 - d.y * 0.42);
    return textureSampleLevel(nuzky_around, nuzky_linear, uv, 1.5 + rough * 4.5).rgb;
}

fn nuzky_surroundings(d: vec3<f32>, rough: f32) -> vec3<f32> {
    if nuzky.top.w <= 0.0 {
        return vec3<f32>(0.0);
    }
    let blur = 0.08 + rough * 0.9;
    let up = smoothstep(-blur, blur + 0.35, d.y);
    let down = smoothstep(-blur, blur + 0.35, -d.y);
    var c = nuzky.side.rgb * (1.0 - max(up, down)) + nuzky.top.rgb * up + nuzky.bottom.rgb * down;
    if nuzky.offset.z > 0.5 {
        c = mix(c, nuzky_footage(d, rough) * 1.25, nuzky.side.w);
    }
    for (var i = 0; i < i32(nuzky.counts.y); i += 1) {
        let b = nuzky.boxes[i];
        let ahead = dot(d, b.dir.xyz);
        if ahead > 0.02 {
            let p = abs(vec2<f32>(dot(d, b.right.xyz), dot(d, b.up.xyz)) / ahead);
            let soft = 0.06 + rough * 1.6;
            let on = smoothstep(1.0 + soft, 1.0 - min(soft, 1.0), p.x) * smoothstep(1.0 + soft, 1.0 - min(soft, 1.0), p.y);
            c += b.color.rgb * on * smoothstep(0.02, 0.3, ahead) / (1.0 + rough * rough * 5.0);
        }
    }
    return c * nuzky.top.w;
}

fn nuzky_glow(n: vec3<f32>) -> vec3<f32> {
    if nuzky.top.w <= 0.0 {
        return vec3<f32>(0.0);
    }
    let up = n.y * 0.5 + 0.5;
    var c = mix(mix(nuzky.bottom.rgb, nuzky.side.rgb, clamp(up * 2.0, 0.0, 1.0)), nuzky.top.rgb, clamp(up * 2.0 - 1.0, 0.0, 1.0));
    if nuzky.offset.z > 0.5 {
        c = mix(c, nuzky_footage(n * 0.7, 1.0) * 1.25, nuzky.side.w);
    }
    for (var i = 0; i < i32(nuzky.counts.y); i += 1) {
        let b = nuzky.boxes[i];
        c += b.color.rgb * max(dot(n, b.dir.xyz) * 0.75 + 0.25, 0.0) * b.dir.w;
    }
    return c * nuzky.top.w;
}

fn nuzky_ggx(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, a: f32, f0: vec3<f32>) -> vec3<f32> {
    let h = normalize(v + l);
    let nh = max(dot(n, h), 0.0);
    let nl = max(dot(n, l), 0.0);
    let nv = max(dot(n, v), 1e-3);
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let shape = a2 / (3.14159 * d * d + 1e-7);
    let vis = 0.5 / (nl * sqrt(nv * nv * (1.0 - a2) + a2) + nv * sqrt(nl * nl * (1.0 - a2) + a2) + 1e-5);
    let f = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    return f * shape * vis * nl;
}

// How much of its surroundings a surface mirrors (Karis' fit of the split sum).
fn nuzky_mirror(f0: vec3<f32>, rough: f32, nv: f32) -> vec3<f32> {
    let r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    return f0 * (-1.04 * a + r.z) + 1.04 * a + r.w;
}

fn nuzky_shade(p: vec3<f32>, n: vec3<f32>, v: vec3<f32>, base: vec3<f32>, metal: f32, rough: f32, coat: f32) -> vec3<f32> {
    let f0 = mix(vec3<f32>(0.04), base, metal);
    let albedo = base * (1.0 - metal);
    let nv = max(dot(n, v), 1e-3);
    let a = max(rough * rough, 0.004);
    let open = nuzky_sky(p, n);
    let around = reflect(-v, n);
    let mirror = nuzky_mirror(f0, rough, nv);
    var c = albedo * nuzky_glow(n) * open + nuzky_surroundings(around, rough) * mirror * mix(1.0, open, 0.75);
    let coat_rough = clamp(rough * 0.7, 0.04, 0.6);
    let coated = coat * (0.04 + 0.96 * pow(1.0 - nv, 5.0));
    for (var i = 0; i < i32(nuzky.counts.x); i += 1) {
        let l = nuzky_lamp(i, p, n);
        let nl = max(dot(n, l.xyz), 0.0);
        if l.w <= 0.0 || nl <= 0.0 {
            continue;
        }
        let light = nuzky.lights[i].color.rgb * l.w;
        c += light * (albedo * nl + min(nuzky_ggx(n, v, l.xyz, a, f0), vec3<f32>(24.0)) * 1.4);
        if coat > 0.0 {
            c += light * coat * min(nuzky_ggx(n, v, l.xyz, coat_rough * coat_rough, vec3<f32>(0.04)), vec3<f32>(24.0)) * 1.4;
        }
    }
    let edge = pow(1.0 - nv, 2.5) * smoothstep(-0.3, 0.8, n.y * 0.6 + 0.4) * nuzky.rim.w * open;
    var rim = nuzky.rim.rgb;
    if nuzky.offset.z > 0.5 {
        rim = mix(rim, nuzky_footage(n * 0.7, 1.0) * 1.6, nuzky.side.w);
    }
    c += rim * edge * (0.2 + base);
    if coat > 0.0 {
        c = c * (1.0 - coated) + nuzky_surroundings(around, coat_rough) * coated * mix(1.0, open, 0.75);
    }
    return c;
}

// Bright light is squeezed under 1 while samples are averaged, so a highlight's edge stays smooth.
fn nuzky_squeeze(c: vec3<f32>) -> vec3<f32> {
    let m = max(c.r, max(c.g, c.b));
    return c / (1.0 + m);
}

fn nuzky_unsqueeze(c: vec3<f32>) -> vec3<f32> {
    let m = min(max(c.r, max(c.g, c.b)), 0.985);
    return c / (1.0 - m);
}

fn nuzky_finite(c: vec4<f32>) -> vec4<f32> {
    let ok = (bitcast<vec4<u32>>(c) & vec4<u32>(0x7f800000u)) != vec4<u32>(0x7f800000u);
    return select(vec4<f32>(0.0), c, ok);
}

fn nuzky_sample_picture(uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let c = textureSampleGrad(nuzky_picture, nuzky_linear, uv, dx, dy);
    return vec4<f32>(nuzky_lin(select(vec3<f32>(0.0), c.rgb / c.a, c.a > 0.0)), c.a);
}

// The footage, darkened and under the scene's own background, at `uv` of the view, linear.
fn nuzky_behind(uv: vec2<f32>, blur: f32) -> vec3<f32> {
    let layer = nuzky.view.xy + uv * nuzky.view.zw;
    let at = nuzky.offset.xy + nuzky.to_frame.xy * layer.x + nuzky.to_frame.zw * layer.y;
    var c = vec3<f32>(0.0);
    if nuzky.offset.z > 0.5 {
        if blur > 0.12 {
            c = textureSampleLevel(nuzky_around, nuzky_linear, at, blur * 5.0).rgb;
        } else {
            c = textureSampleLevel(nuzky_frame, nuzky_linear, at, 0.0).rgb;
            if nuzky.size.w > 0.5 {
                c = nuzky_hdr_to_sdr(c, 2.0);
            }
            c = nuzky_lin(c);
        }
    }
    c *= pow(1.0 - nuzky.mood.x, 2.2);
    return mix(c, nuzky.background.rgb, nuzky.background.a);
}

fn nuzky_surface(in: nuzky_vertex) -> Surface {
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    var s: Surface;
    s.position = in.local;
    s.uv = in.uv;
    s.face = in.part;
    s.normal = normalize(in.normal);
    s.view = normalize(nuzky.eye.xyz - in.world);
    s.color = select(in.color.rgb, in.edge.rgb, in.part > 0.5);
    s.opacity = in.color.a;
    s.metalness = in.mat.x;
    s.roughness = in.mat.y;
    s.time = nuzky.size.z;
    s.index = in.more.z;
    if in.more.w > 0.5 && in.part < 0.5 {
        let c = nuzky_sample_picture(in.uv, dx, dy);
        s.color = mix(s.color, c.rgb, c.a);
    }
    s.emissive = s.color * in.edge.w;
    // Grain: tiny unevenness of the surface, which is what tells a real material from a computed one.
    let grain = in.more.x;
    // It shows in what lamps and surroundings light, not in the faint light along edges alone. A material's own code may
    // read it all the same.
    if grain > 0.0 && (nuzky.counts.x > 0.0 || nuzky.top.w > 0.0 || nuzky_reads_grain) {
        let q = in.local * in.more.y;
        let e = 0.35;
        let h = nuzky_noise3(q) + 0.5 * nuzky_noise3(q * 2.03 + 11.0);
        let g = vec3<f32>(
            nuzky_noise3(q + vec3<f32>(e, 0.0, 0.0)) + 0.5 * nuzky_noise3((q + vec3<f32>(e, 0.0, 0.0)) * 2.03 + 11.0) - h,
            nuzky_noise3(q + vec3<f32>(0.0, e, 0.0)) + 0.5 * nuzky_noise3((q + vec3<f32>(0.0, e, 0.0)) * 2.03 + 11.0) - h,
            nuzky_noise3(q + vec3<f32>(0.0, 0.0, e)) + 0.5 * nuzky_noise3((q + vec3<f32>(0.0, 0.0, e)) * 2.03 + 11.0) - h,
        );
        s.normal = normalize(s.normal - g * grain);
        s.roughness = clamp(s.roughness + (h - 0.75) * grain * 0.5, 0.02, 1.0);
    }
    return s;
}

// The person of the footage, standing in the scene: their picture under the scene's lamps instead of the room's. The
// edge of their outline turns away from the eye as a round body's does, so a lamp beside or behind them catches it.
fn nuzky_person(in: nuzky_vertex) -> vec4<f32> {
    var c = nuzky_sample_picture(in.uv, dpdx(in.uv), dpdy(in.uv));
    // The outline a little inside the one that was found, and its edge darker: what is left there of the room they were
    // filmed in would shine around them.
    let tight = smoothstep(0.45, 0.97, c.a);
    c = vec4<f32>(c.rgb * mix(0.5, 1.0, tight), tight);
    // What is kept of the room around them fades into the scene at its edges.
    let fade = vec2<f32>(0.05, 0.03);
    // Where in the frame, whose picture lies in the middle of the person's larger one.
    let at = 0.5 + (in.uv - 0.5) * nuzky.lens.w;
    let low = smoothstep(in.edge.xy, in.edge.xy + fade, at);
    let high = 1.0 - smoothstep(in.edge.zw - fade, in.edge.zw, at);
    let kept = low.x * low.y * select(high.x, 1.0, in.edge.z > 0.99) * select(high.y, 1.0, in.edge.w > 0.99);
    if kept > 0.0 && nuzky.offset.z > 0.5 && all(at >= vec2<f32>(0.0)) && all(at <= vec2<f32>(1.0)) {
        var room = textureSampleLevel(nuzky_frame, nuzky_linear, at, 0.0).rgb;
        if nuzky.size.w > 0.5 {
            room = nuzky_hdr_to_sdr(room, 2.0);
        }
        c = vec4<f32>(mix(nuzky_lin(room), c.rgb, c.a), max(c.a, kept));
    }
    if in.mat.x <= 0.0 {
        return vec4<f32>(c.rgb, c.a * in.color.a);
    }
    let size = vec2<f32>(textureDimensions(nuzky_picture));
    let step = vec2<f32>(0.012 * size.y / size.x, 0.012) / nuzky.lens.w;
    var slope = vec2<f32>(0.0);
    // Every pixel and picture looks at other places round it, so their average falls off smoothly, not in bands.
    let turn = fract(nuzky.counts.z * 0.618034 + nuzky_hash3(vec3<f32>(floor(in.clip.xy), 7.0)));
    for (var k = 0; k < 8; k += 1) {
        let a = (f32(k) + turn) * 0.785398;
        let d = vec2<f32>(cos(a), sin(a));
        let far = fract(turn * 5.0 + f32(k) * 0.618034);
        slope -= d * (textureSampleLevel(nuzky_picture, nuzky_linear, in.uv + d * step * mix(0.2, 1.6, far), 0.0).a
            + textureSampleLevel(nuzky_picture, nuzky_linear, in.uv + d * step * mix(1.6, 3.0, far), 0.0).a);
    }
    let front = normalize(in.normal) * sign(dot(normalize(in.normal), nuzky.eye.xyz - in.world));
    let n = normalize(front + vec3<f32>(slope.x, -slope.y, 0.0) * 0.45);
    let edge = clamp(length(slope) * 0.35, 0.0, 1.0);
    var light = nuzky_glow(n) * 1.1;
    var caught = nuzky.rim.rgb * nuzky.rim.w * edge * 0.35;
    for (var i = 0; i < i32(nuzky.counts.x); i += 1) {
        let l = nuzky_lamp(i, in.world + front * 0.05, front);
        let color = nuzky.lights[i].color.rgb * l.w;
        light += color * max(dot(n, l.xyz) * 0.75 + 0.25, 0.0);
        caught += color * pow(max(dot(n, l.xyz), 0.0), 2.0) * edge * 0.5;
    }
    let lit = c.rgb * light + caught * (0.05 + c.rgb);
    return vec4<f32>(mix(c.rgb, lit, in.mat.x), c.a * in.color.a);
}

@fragment
fn nuzky_fs(in: nuzky_vertex, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if in.more.w > 1.5 {
        let p = nuzky_person(in);
        return nuzky_finite(vec4<f32>(nuzky_squeeze(max(p.rgb, vec3<f32>(0.0))) * p.a, p.a));
    }
    let v = normalize(nuzky.eye.xyz - in.world);
    var s = surface(nuzky_surface(in));
    var n = normalize(s.normal);
    if dot(normalize(in.normal), v) < 0.0 {
        n = -n;
    }
    let rough = clamp(s.roughness, 0.03, 1.0);
    let c = nuzky_shade(in.world, n, v, max(s.color, vec3<f32>(0.0)), clamp(s.metalness, 0.0, 1.0), rough, in.mat.z) + s.emissive;
    let a = clamp(s.opacity, 0.0, 1.0);
    return nuzky_finite(vec4<f32>(nuzky_squeeze(max(c, vec3<f32>(0.0))) * a, a));
}

// Glass: the footage and the solid bodies behind it bent through it, tinted, with what it mirrors on top.
@fragment
fn nuzky_glass(in: nuzky_vertex) -> @location(0) vec4<f32> {
    let v = normalize(nuzky.eye.xyz - in.world);
    var s = surface(nuzky_surface(in));
    var n = normalize(s.normal);
    if dot(normalize(in.normal), v) < 0.0 {
        n = -n;
    }
    let rough = clamp(s.roughness, 0.02, 1.0);
    let nv = max(dot(n, v), 1e-3);
    let uv = in.clip.xy / nuzky.size.xy;
    let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), v));
    let side = vec2<f32>(dot(n, right), -dot(n, cross(v, right)));
    let aspect = vec2<f32>(nuzky.size.y / max(nuzky.size.x, 1.0), 1.0) * min(nuzky.size.x / nuzky.size.y, 1.0);
    var through = vec3<f32>(0.0);
    // Each colour bends a little differently, as in a prism.
    for (var k = 0; k < 3; k += 1) {
        let at = clamp(uv - side * aspect * (0.10 + 0.012 * f32(k)), vec2<f32>(0.002), vec2<f32>(0.998));
        let solid = textureSampleLevel(nuzky_solid, nuzky_linear, at, 0.0);
        let straight = nuzky_unsqueeze(select(vec3<f32>(0.0), solid.rgb / solid.a, solid.a > 0.001));
        through[k] = mix(nuzky_behind(at, rough), straight, solid.a)[k];
    }
    let tint = mix(vec3<f32>(1.0), s.color, 0.35 + 0.65 * (1.0 - nv));
    let mirror = 0.04 + 0.96 * pow(1.0 - nv, 5.0);
    var c = through * tint * (1.0 - mirror) + nuzky_surroundings(reflect(-v, n), rough) * (mirror + 0.03);
    for (var i = 0; i < i32(nuzky.counts.x); i += 1) {
        let l = nuzky_lamp(i, in.world, n);
        c += nuzky.lights[i].color.rgb * l.w * min(nuzky_ggx(n, v, l.xyz, max(rough * rough, 0.006), vec3<f32>(0.06)), vec3<f32>(24.0));
    }
    let solid = nuzky_shade(in.world, n, v, s.color, s.metalness, rough, in.mat.z);
    c = mix(solid, c, in.mat.w) + s.emissive;
    let a = clamp(s.opacity, 0.0, 1.0);
    return nuzky_finite(vec4<f32>(nuzky_squeeze(max(c, vec3<f32>(0.0))) * a, a));
}

struct nuzky_plane {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) wall: f32,
};

// The floor (instance 0) and the wall (instance 1).
@vertex
fn nuzky_plane_vs(@builtin(vertex_index) i: u32, @builtin(instance_index) k: u32) -> nuzky_plane {
    let c = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    var out: nuzky_plane;
    out.wall = f32(k);
    if k == 0u {
        out.world = vec3<f32>(nuzky.centre.x + c.x * nuzky.floor.z, nuzky.floor.x, nuzky.centre.z + c.y * nuzky.floor.z);
    } else {
        out.world = vec3<f32>(nuzky.centre.x + c.x * nuzky.wall.z, nuzky.centre.y + c.y * nuzky.wall.z, nuzky.wall.x);
    }
    out.clip = nuzky.vp * vec4<f32>(out.world, 1.0);
    return out;
}

@fragment
fn nuzky_plane_fs(in: nuzky_plane) -> @location(0) vec4<f32> {
    let wall = in.wall > 0.5;
    let plane = select(nuzky.floor, nuzky.wall, wall);
    let color = select(nuzky.floor_color, nuzky.wall_color, wall);
    let n = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), wall);
    let v = normalize(nuzky.eye.xyz - in.world);
    if dot(v, n) <= 0.0 {
        discard;
    }
    let off = in.world - vec3<f32>(nuzky.centre.x, select(in.world.y, nuzky.centre.y, wall), select(nuzky.centre.z, in.world.z, wall));
    let fade = 1.0 - smoothstep(0.45, 1.0, length(off) / plane.z);
    if plane.y > 1.5 {
        let c = nuzky_shade(in.world, n, v, color.rgb, 0.0, clamp(plane.w, 0.05, 1.0), 0.0);
        return nuzky_finite(vec4<f32>(nuzky_squeeze(c) * fade, fade));
    }
    // Only the light the bodies keep from the footage, and the light a spot throws on it.
    var full = 0.45;
    var lit = 0.45 * nuzky_sky(in.world, n);
    var pool = vec3<f32>(0.0);
    for (var i = 0; i < i32(nuzky.counts.x); i += 1) {
        let light = nuzky.lights[i];
        let l = nuzky_lamp(i, in.world, n);
        let nl = max(dot(n, l.xyz), 0.0);
        if light.pos.w > 0.5 && light.pos.w < 1.5 {
            pool += light.color.rgb * l.w * nl * 0.35;
        } else if light.misc.x >= 0.0 {
            var open = 1.0;
            if light.pos.w > 0.5 {
                open = nuzky_shadow(light.vp, light.misc.x, in.world + n * light.misc.w, 1.5);
            } else {
                open = l.w;
            }
            let much = max(light.color.r, max(light.color.g, light.color.b)) * nl;
            full += much;
            lit += much * open;
        }
    }
    let shade = clamp(1.0 - lit / full, 0.0, 1.0) * color.w * fade;
    let p = nuzky_squeeze(pool * fade);
    let a = clamp(max(shade, max(p.r, max(p.g, p.b))), 0.0, 1.0);
    return nuzky_finite(vec4<f32>(p, a));
}

struct nuzky_whole {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn nuzky_whole_vs(@builtin(vertex_index) i: u32) -> nuzky_whole {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: nuzky_whole;
    out.clip = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

@group(1) @binding(0) var nuzky_depth: texture_depth_multisampled_2d;

// The beams of the spots with haze, dust drifting in them and shadows cut into them.
@fragment
fn nuzky_haze(in: nuzky_whole) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.clip.xy);
    let depth = textureLoad(nuzky_depth, px, 0);
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let near = nuzky.inv * vec4<f32>(ndc, 0.0, 1.0);
    let hit = nuzky.inv * vec4<f32>(ndc, min(depth, 0.99999), 1.0);
    let start = near.xyz / near.w;
    let ray = hit.xyz / hit.w - start;
    let reach = length(ray);
    let d = ray / max(reach, 1e-5);
    let noise = fract(52.9829189 * fract(dot(vec2<f32>(px), vec2<f32>(0.06711056, 0.00583715))) + nuzky.counts.z * 0.61803399);
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < i32(nuzky.counts.x); i += 1) {
        let l = nuzky.lights[i];
        if l.misc.y <= 0.0 || l.pos.w < 0.5 {
            continue;
        }
        // Only the part of the ray within reach of the lamp.
        let far = l.misc.z * 1.7;
        let m = dot(l.pos.xyz - start, d);
        let off = length(l.pos.xyz - start - d * m);
        // The lamp itself, where it is in the picture: a hot core with a halo, stronger seen from the front.
        if m > 0.0 && m < reach {
            let r = l.misc.z * 0.03;
            let seen = 0.35 + 0.65 * max(dot(-d, l.dir.xyz), 0.0);
            let core = r * r / (off * off + r * r);
            sum += l.color.rgb * min(l.misc.y, 1.5) * seen * (core * core * 3.0 + core * 0.12);
        }
        if off >= far {
            continue;
        }
        let half = sqrt(far * far - off * off);
        let begins = max(m - half, 0.0);
        let ends = min(m + half, reach);
        if ends <= begins {
            continue;
        }
        const STEPS = 20;
        let step = (ends - begins) / f32(STEPS);
        var beam = 0.0;
        for (var k = 0; k < STEPS; k += 1) {
            let p = start + d * (begins + (f32(k) + noise) * step);
            let q = p - l.pos.xyz;
            let away = max(length(q), 1e-3);
            var on = 1.0;
            if l.pos.w < 1.5 {
                on = smoothstep(l.dir.w, l.color.w, dot(q / away, l.dir.xyz));
            }
            if on <= 0.0 {
                continue;
            }
            if l.misc.x >= 0.0 {
                let c = l.vp * vec4<f32>(p, 1.0);
                let s = c.xyz / c.w;
                if c.w > 0.0 && all(abs(s.xy) < vec2<f32>(1.0)) && s.z < 1.0 {
                    on *= textureSampleCompareLevel(nuzky_shadows, nuzky_compare, vec2<f32>(s.x, -s.y) * 0.5 + 0.5, i32(l.misc.x), s.z);
                }
            }
            let t = nuzky.size.z;
            let dust = 0.55 + 0.9 * nuzky_noise3(p * 0.9 + vec3<f32>(t * 0.15, -t * 0.08, t * 0.05)) * nuzky_noise3(p * 2.7 - vec3<f32>(t * 0.1, t * 0.12, 0.0));
            // Thins out on its way, so what the lamp lights is not behind fog.
            let fall = 1.0 - smoothstep(l.misc.z * 0.25, l.misc.z * 1.02, away);
            // Brightest at the lamp and along the beam's middle.
            beam += on * dust * fall / (0.12 + away / l.misc.z);
        }
        sum += l.color.rgb * l.misc.y * beam * step / l.misc.z * 0.4;
    }
    // Bounded for each sample, so one that sees a beam through a gap cannot outshine the others.
    return nuzky_finite(vec4<f32>(1.0 - exp(-sum), 0.0));
}

// One sample blurred by as much as separates it from its neighbours on the lens, so out-of-focus bodies come out
// smooth and not as copies of themselves. A pixel takes in what reaches it: a blurred neighbour, not a sharp one.
@fragment
fn nuzky_lens(in: nuzky_whole) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.clip.xy);
    let most = vec2<i32>(nuzky.size.xy) - 1;
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    var sum = textureLoad(nuzky_solid, px, 0);
    var weight = 1.0;
    let own = nuzky_blur(textureLoad(nuzky_depth, px, 0), ndc);
    for (var ring = 1; ring <= 2; ring += 1) {
        let r = nuzky.lens.z * f32(ring) * 0.5;
        for (var k = 0; k < 8; k += 1) {
            let a = (f32(k) + 0.5 * f32(ring)) * 0.785398;
            let at = clamp(px + vec2<i32>(round(vec2<f32>(cos(a), sin(a)) * r)), vec2<i32>(0), most);
            let depth = textureLoad(nuzky_depth, at, 0);
            let w = smoothstep(r * 0.6, r * 1.1 + 0.5, max(nuzky_blur(depth, ndc), min(own, r)));
            sum += textureLoad(nuzky_solid, at, 0) * w;
            weight += w;
        }
    }
    return sum / weight;
}

fn nuzky_blur(depth: f32, ndc: vec2<f32>) -> f32 {
    let h = nuzky.inv * vec4<f32>(ndc, min(depth, 0.99999), 1.0);
    return min(nuzky.lens.x * abs(h.w - nuzky.lens.y), nuzky.lens.z);
}
