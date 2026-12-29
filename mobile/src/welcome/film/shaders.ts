/** A rectangle from `u_rect` (left, top, width, height) in points of a `u_size` screen, or of the take's units. */
export const RECT = `
attribute vec2 a_corner;
uniform vec4 u_rect;
uniform vec4 u_map;
varying vec2 v_at;
varying vec2 v_corner;
void main() {
  vec2 p = u_rect.xy + a_corner * u_rect.zw;
  v_at = p;
  v_corner = a_corner;
  gl_Position = vec4(p * u_map.xy + u_map.zw, 0.0, 1.0);
}`;

const DROP = `
precision highp float;
varying vec2 v_at;
uniform sampler2D u_sky;
uniform sampler2D u_drop;
uniform sampler2D u_masks;
uniform vec2 u_far;
uniform vec2 u_cliff;
uniform vec2 u_near;
vec2 place(vec2 moved) { return (v_at - moved + vec2(30.0, 0.0)) / vec2(475.0, 844.0); }
float mask(vec2 uv, float tile) { return texture2D(u_masks, vec2((clamp(uv.x, 0.003, 0.997) + tile) / 3.0, uv.y)).r; }
`;

/** The sky, the far range and the cliff. */
export const FAR = `${DROP}
float grain(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453) - 0.5; }
void main() {
  vec3 sky = texture2D(u_sky, place(vec2(0.0))).rgb + grain(gl_FragCoord.xy) / 200.0;
  vec2 far = place(u_far);
  vec2 cliff = place(u_cliff);
  vec3 seen = mix(sky, texture2D(u_drop, far).rgb, mask(far, 0.0));
  seen = mix(seen, texture2D(u_drop, cliff).rgb, mask(cliff, 1.0));
  gl_FragColor = vec4(seen, 1.0);
}`;

/** The far range and the near slope again, over the letters that rise from behind them. */
export const NEAR = `${DROP}
void main() {
  vec2 far = place(u_far);
  vec2 near = place(u_near);
  float range = max(mask(far, 0.0) - mask(place(u_cliff), 1.0), 0.0);
  float slope = mask(near, 2.0);
  gl_FragColor = vec4(mix(texture2D(u_drop, far).rgb * range, texture2D(u_drop, near).rgb, slope), range * (1.0 - slope) + slope);
}`;

export const SPRITE_VERTEX = `
attribute vec2 a_at;
attribute vec2 a_uv;
attribute vec4 a_colour;
attribute float a_tint;
uniform vec4 u_map;
varying vec2 v_uv;
varying vec4 v_colour;
varying float v_tint;
void main() {
  v_uv = a_uv;
  v_colour = a_colour;
  v_tint = a_tint;
  gl_Position = vec4(a_at * u_map.xy + u_map.zw, 0.0, 1.0);
}`;

export const SPRITE = `
precision mediump float;
varying vec2 v_uv;
varying vec4 v_colour;
varying float v_tint;
uniform sampler2D u_colours;
uniform sampler2D u_masks;
void main() {
  float alpha = texture2D(u_masks, v_uv).r * v_colour.a;
  gl_FragColor = vec4(mix(texture2D(u_colours, v_uv).rgb, v_colour.rgb, v_tint) * alpha, alpha);
}`;

/** The take with one cut across it. Behind the scissors the paper opens in a curve, its edge lifted, curled and shaded;
 * as `u_done` comes to 1 both parts become flat clips with round corners. */
export const PAPER = `
precision highp float;
varying vec2 v_at;
uniform sampler2D u_take;
uniform vec2 u_size;
uniform vec4 u_source;
uniform float u_cut;
uniform float u_tip;
uniform float u_side;
uniform float u_up;
uniform float u_down;
uniform float u_done;
uniform float u_round;
uniform float u_unit;
uniform float u_light;
uniform float u_shade;
uniform float u_shadeEnd;
uniform vec2 u_flash;
float corner(float x, float y, float r) {
  vec2 q = r - vec2(min(x, u_size.x - x), y);
  return min(q.x, q.y) > 0.0 ? length(q) - r : max(q.x, q.y) - r;
}
void main() {
  vec2 p = v_at;
  float along = u_side > 0.0 ? p.x : u_size.x - p.x;
  float t = clamp((u_tip - along) / max(u_tip, 1.0), 0.0, 1.0);
  float opened = mix(pow(t, 0.8) * smoothstep(0.0, 0.16, t), 1.0, u_done);
  float up = u_up * opened;
  float down = u_down * opened;
  float d = p.y - u_cut;
  bool upper = d < 0.0;
  float edge = upper ? -d - up : d - down;
  float reach = max(edge, 0.0);
  float far = (upper ? 300.0 : 440.0) * u_unit;
  float moved = 1.0 - smoothstep(0.0, far, reach) * (1.0 - u_done);
  float y = upper ? p.y + up * moved : p.y - down * moved;
  vec3 seen = texture2D(u_take, vec2(p.x * u_source.x + u_source.z, 1.0 - (y * u_source.y + u_source.w))).rgb;
  float lift = smoothstep(0.0, 0.25, t) * smoothstep(0.0, 8.0, u_up + u_down) * (1.0 - u_done);
  float curl = exp(-reach / (16.0 * u_unit)) * lift;
  seen *= upper ? 1.0 - 0.42 * curl : 1.0 + 0.10 * curl;
  float rim = (1.0 - smoothstep(0.0, 1.6, abs(edge - 1.2))) * lift;
  seen = mix(seen, vec3(1.0), rim * 0.85);
  float inside = 1.0 - smoothstep(-0.4, 0.4, edge);
  if (u_done > 0.0) inside = max(inside, smoothstep(-0.4, 0.4, corner(p.x, max(edge, 0.0), u_round)) * step(0.5, u_round));
  inside *= step(0.01, up + down) * max(step(along, u_tip), u_done);
  vec3 behind = vec3(0.0235, 0.0235, 0.0275);
  float shade = upper ? 0.0 : exp(-max(-edge, 0.0) / (14.0 * u_unit));
  shade = max(shade, upper ? exp(-max(-edge, 0.0) / (26.0 * u_unit)) : 0.0);
  behind = mix(behind, vec3(0.0), shade * 0.8 * (1.0 - u_done));
  float top = clamp(p.y / u_shadeEnd, 0.0, 1.0);
  float veil = top < 0.5 ? mix(0.95, 0.85, top * 2.0) : mix(0.85, 0.0, top * 2.0 - 1.0);
  seen = mix(seen, vec3(0.0, 0.0706, 0.2196), veil * u_shade);
  float light = (1.0 - smoothstep(0.4, 1.3, abs(d))) * smoothstep(u_flash.x - 0.7, u_flash.x, p.x / u_size.x) * step(p.x / u_size.x, u_flash.x);
  seen = mix(seen, vec3(1.0), light * u_flash.y);
  gl_FragColor = vec4(mix(seen * u_light, behind, inside), 1.0);
}`;

/** One clip of the finished take. */
export const PIECE = `
precision highp float;
varying vec2 v_corner;
uniform sampler2D u_take;
uniform vec4 u_rect;
uniform vec4 u_source;
uniform vec2 u_corners;
uniform float u_alpha;
void main() {
  vec2 p = v_corner * u_rect.zw;
  float r = p.y < u_rect.w * 0.5 ? u_corners.x : u_corners.y;
  vec2 q = r - min(p, u_rect.zw - p);
  float out_ = min(q.x, q.y) > 0.0 ? length(q) - r : max(q.x, q.y) - r;
  float alpha = (1.0 - smoothstep(-0.5, 0.4, out_ * step(0.5, r))) * u_alpha;
  if (r < 0.5) alpha = u_alpha;
  vec2 uv = mix(u_source.xy, u_source.zw, v_corner);
  gl_FragColor = vec4(texture2D(u_take, vec2(uv.x, 1.0 - uv.y)).rgb * alpha, alpha);
}`;
