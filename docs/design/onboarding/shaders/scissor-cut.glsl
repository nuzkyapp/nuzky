precision highp float;
/** @resolution */
uniform vec2 u_resolution;
/** @label Picture */
uniform sampler2D u_content;
/**
 * @label Cut height
 * @default 0.4
 * @range 0, 1
 */
uniform float u_y;
/**
 * @label Scissors position
 * @default 0.5
 * @range 0, 1
 */
uniform float u_tip;
/**
 * @label Opening
 * @default 90
 * @range 0, 400
 */
uniform float u_open;
/**
 * @label Behind
 * @color
 * @default #060607
 */
uniform vec3 u_behind;
void main() {
  vec2 r = u_resolution;
  vec2 p = vec2(gl_FragCoord.x, r.y - gl_FragCoord.y);
  float tip = u_tip * r.x;
  float yc = u_y * r.y;
  float t = clamp((tip - p.x) / max(tip, 1.0), 0.0, 1.0);
  float half_gap = 0.5 * u_open * pow(t, 0.8);
  float d = p.y - yc;
  float edge = abs(d) - half_gap;
  float reach = max(edge, 0.0);
  float src = d < 0.0 ? p.y + half_gap * (1.0 - smoothstep(0.0, 300.0, reach)) : p.y - half_gap * (1.0 - smoothstep(0.0, 440.0, reach));
  vec4 pic = texture2D(u_content, vec2(p.x, r.y - src) / r);
  float lift = smoothstep(0.0, 0.25, t);
  float curl = exp(-max(edge, 0.0) / 16.0) * lift;
  pic.rgb *= d < 0.0 ? 1.0 - 0.42 * curl : 1.0 + 0.10 * curl;
  float rim = (1.0 - smoothstep(0.0, 1.6, abs(edge - 1.2))) * lift;
  pic.rgb = mix(pic.rgb, vec3(1.0), rim * 0.85);
  float shade = d < 0.0 ? exp(-max(-edge, 0.0) / 14.0) : 0.0;
  vec3 dark = mix(u_behind, vec3(0.0), shade * 0.8);
  float inside = 1.0 - smoothstep(-0.6, 0.6, edge);
  inside *= step(p.x, tip);
  gl_FragColor = vec4(mix(pic.rgb, dark, inside), 1.0);
}
