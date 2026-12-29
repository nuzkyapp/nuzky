precision highp float;
/** @resolution */
uniform vec2 u_resolution;
/**
 * @label Colour
 * @color
 * @default #eceef2
 */
uniform vec3 u_color;
/**
 * @label Corner
 * @default 11
 * @range 2, 30
 */
uniform float u_corner;
/**
 * @label Skirt
 * @default 5
 * @range 1, 14
 */
uniform float u_skirt;
float box(vec2 p, vec2 b, float r) { vec2 q = abs(p) - b + r; return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r; }
void main() {
  vec2 r = u_resolution;
  vec2 p = vec2(gl_FragCoord.x, r.y - gl_FragCoord.y);
  float side = u_skirt * 0.38;
  vec2 a = vec2(side, side * 0.7);
  vec2 b = vec2(r.x - side, r.y - u_skirt);
  vec2 c = (a + b) * 0.5;
  float face = box(p - c, (b - a) * 0.5, u_corner - side);
  vec2 n = (p - c) / (b - a);
  float dish = 1.0 - 0.055 * smoothstep(-0.5, 0.5, -n.y) + 0.035 * cos(n.x * 3.1416);
  vec3 top = u_color * dish;
  top += 0.22 * (1.0 - smoothstep(0.0, 1.6, abs(face + 1.0))) * step(n.y, 0.1);
  vec3 skirt = u_color * mix(0.86, 0.56, smoothstep(0.0, 1.0, p.y / r.y));
  vec3 col = mix(top, skirt, smoothstep(-0.6, 0.6, face));
  gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
