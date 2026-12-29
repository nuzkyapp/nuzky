/**
 * @schema 2.28
 * @input state: number = 0
 * @input pps: number = 28
 * @input start: number = 0
 * @input playhead: number = 5.2
 * @input captions: enum("none", "ghost", "real") = "none"
 * @input shorter: boolean = false
 * @input empty: boolean = false
 * @input limit: number = 0
 * @input ghosts: boolean = true
 * @input cut: number = -1
 * @input keep: number = -1
 * @input heard: number = 48
 * @input pauses: boolean = true
 * @input words: boolean = true
 * @input wrap: boolean = false
 * @input portrait: boolean = false
 * @input head: color = #ff5837
 */
const W = pencil.width, H = pencil.height, I = pencil.input, out = [];
const LEN = 48;
const P = I.pauses === false ? [] : [[5.2, 2.4], [13.0, 1.6], [20.4, 2.8], [28.1, 1.5], [35.0, 2.1], [41.6, 1.6]];
const SAY = [["Three mistakes I made"], ["I followed my friend"], ["I watched my board"], ["Look where you go"], ["I skipped lunch"], ["By two I was done"], ["Save this one"]];
const state = Math.round(I.state);
let segs;
if (state === 0) segs = [[0, LEN]];
else if (state === 1) segs = [[0, 5.2], [5.2, LEN]];
else if (state === 2) segs = [[0, 5.2], [7.6, LEN]];
else { segs = []; let t = 0; P.forEach(p => { segs.push([t, p[0]]); t = p[0] + p[1]; }); segs.push([t, LEN]); }
const X = t => (t - I.start) * I.pps;
const cutN = Math.round(I.cut), keep = Math.round(I.keep);
if (cutN >= 0) { segs = []; let t = 0; P.slice(0, cutN).forEach(p => { segs.push([t, p[0]]); t = p[0] + p[1]; }); segs.push([t, LEN]); }
const inPause = t => P.some(p => t > p[0] && t < p[0] + p[1]);
const amp = t => {
  if (inPause(t)) return 0.03;
  const near = !P.length ? 1 : Math.min(...P.map(p => Math.min(Math.abs(t - p[0]), Math.abs(t - p[0] - p[1]))));
  const word = 0.35 + 0.65 * Math.abs(Math.sin(t * 4.1 + Math.sin(t * 1.7) * 2));
  return Math.max(0.06, word * (0.45 + 0.55 * Math.abs(Math.sin(t * 23.7) * Math.cos(t * 41.3 + 1))) * Math.min(1, near * 4 + 0.15));
};
const ruler = 26, capH = I.captions === "none" ? 0 : 34, top = ruler + capH + (capH ? 6 : 0), ch = H - top;
const film = Math.round(ch * 0.6), wave = ch - film;
const stepS = I.pps < 40 ? 5 : 1;
for (let t = Math.floor(I.start / stepS) * stepS; X(t) < W; t += stepS / 5) {
  const major = Math.abs(t / stepS - Math.round(t / stepS)) < 0.01, x = X(t);
  if (x < 0 || t < -0.001) continue;
  const covered = I.portrait && I.playhead >= 0 && X(I.playhead) + 9 > x + 6 && X(I.playhead) - 9 < x + 44;
  if (major && !covered) { const s = Math.round(t); out.push({ type: "text", name: "Time", x: x + 6, y: 2, content: "00:" + String(s).padStart(2, "0"), fontFamily: "Geist Mono", fontSize: I.portrait ? 12 : 11, fill: "#a1a1a9" }); }
  out.push({ type: "rectangle", name: "Tick", x, y: major ? 4 : 11, width: 1, height: major ? 12 : 4, fill: major ? "#ffffff4d" : "#ffffff26" });
}
let at = 0;
const ghost = (x, w, label, on) => {
  const kids = label && w > 40 ? [{ type: "text", name: "Pause length", content: label, fontFamily: "Inter", fontSize: 12, fontWeight: "600", fill: on ? "#ffffff" : "#c9c9cf" }] : [];
  out.push({ type: "frame", name: on ? "Ghost cut • next" : "Ghost cut", x, y: top, width: w, height: ch, cornerRadius: 4, fill: on ? "#060607d9" : "#060607b3", stroke: on ? "#ffffff" : "#ffffff80", strokeWidth: on ? 2 : 1.25, strokeDash: [5, 4], strokeAlignment: "inner", justifyContent: "center", alignItems: "center", children: kids });
};
segs.forEach(([a, b], k) => {
  const x0 = X(at) + (k ? 1 : 0), w = (b - a) * I.pps - (k < segs.length - 1 ? 2 : 1), off = at - a;
  at += b - a;
  if (I.empty) { out.push({ type: "rectangle", name: "Ghost clip " + (k + 1), x: x0, y: top, width: w - 2, height: ch, cornerRadius: 6, fill: "#ffffff08", stroke: "#ffffff40", strokeWidth: 1.25, strokeDash: [5, 5], strokeAlignment: "inner" }); }
  else if (x0 < W && x0 + w > 0) {
    const kids = [], ar = I.portrait ? 0.62 : 1.5, tw = Math.max(30, film * ar);
    for (let i = 0; i * tw < w; i++) {
      const xx = i * tw; if (x0 + xx > W || x0 + xx + tw < 0) continue;
      const v = (i * 7 + k * 3) % 4, c = I.portrait ? [0.08 + v * 0.02, 0.08, 0.92 + v * 0.02, 0.72] : [0.28 + v * 0.025, 0, 0.9 + v * 0.025, 0.86];
      const sx = 1 / (c[2] - c[0]), sy = 1 / (c[3] - c[1]);
      kids.push({ type: "rectangle", name: "Frame", x: xx, y: 0, width: tw, height: film, fill: { type: "image", url: I.portrait ? "assets/sample-person-portrait.jpg" : "assets/sample-person-landscape.jpg", mode: "cover", transform: [sx, 0, 0, sy, -c[0] * sx, -c[1] * sy] } });
      if (i) kids.push({ type: "rectangle", name: "Frame edge", x: xx, y: 0, width: 1, height: film, fill: "#00000040" });
    }
    let d = "";
    for (let px = 2; px < w - 1; px += 3) { if (a + px / I.pps > I.heard) break; if (x0 + px < -4 || x0 + px > W + 4) continue; const h = Math.max(1.5, amp(a + px / I.pps) * (wave - 10)); d += "M" + px + " " + (wave / 2 - h / 2).toFixed(1) + "V" + (wave / 2 + h / 2).toFixed(1); }
    kids.push({ type: "rectangle", name: "Sound", x: 0, y: film, width: w, height: wave, fill: "#123f2a" });
    if (d) kids.push({ type: "path", name: "Voice", x: 0, y: film, width: w, height: wave, viewBox: [0, 0, w, wave], geometry: d, stroke: "#5fd394", strokeWidth: 2 });
    out.push({ type: "frame", name: "Clip " + (k + 1), x: x0, y: top, width: w, height: ch, cornerRadius: 6, clip: true, layout: "none", children: kids });
  }
  if (I.captions !== "none") {
    const si = state === 3 ? k : -1;
    if (si >= 0) SAY[si].forEach((s, j) => {
      const hw = w, x = x0 + j * hw, g = I.captions === "ghost";
      out.push({ type: "frame", name: "Caption " + s, x: x + (j ? 1 : 0), y: ruler, width: hw - (j ? 1 : 1), height: capH, cornerRadius: 6, clip: true, padding: [0, 7], alignItems: "center", fill: g ? "#5a3f9a33" : "#5a3f9a", stroke: g ? "#b9a3f0" : "#ffffff1f", strokeWidth: g ? 1.25 : 1, strokeDash: g ? [5, 4] : [], strokeAlignment: "inner", children: I.empty || I.words === false ? [] : [{ type: "text", name: "Words", content: s, fontFamily: "Inter", fontSize: 12, letterSpacing: -0.25, fontWeight: "500", fill: g ? "#d8ccf7" : "#ffffff", ...(I.wrap ? { textGrowth: "fixed-width", width: "fill_container", lineHeight: 1.15 } : {}) }] });
    });
  }
});
const pos = t => { let acc = 0; for (const [a, b] of segs) { if (t >= a && t <= b) return acc + t - a; acc += b - a; } return acc; };
const gone = cutN >= 0 ? cutN : state === 2 ? 1 : state === 3 ? 6 : 0;
if (!I.empty && I.ghosts) P.forEach((p, i) => { if (i < gone || p[0] + p[1] > I.heard) return; if (p[1] < I.limit) return;
  if (i === keep) { out.push({ type: "frame", name: "Kept pause", x: X(pos(p[0] + 0.001)) - 4, y: top + film + 6, width: p[1] * I.pps + 8, height: 22, cornerRadius: 6, fill: "#0c2c1df2", justifyContent: "center", alignItems: "center", children: [{ type: "text", name: "Kept label", content: "Kept", fontFamily: "Inter", fontSize: 12, fontWeight: "600", fill: "#9fe3bf" }] }); return; } ghost(X(pos(p[0] + 0.001)) + 1, p[1] * I.pps - 2, "−" + p[1].toFixed(1) + " s", gone > 0 ? true : i === 0); });
if (I.heard < LEN && !I.empty) out.push({ type: "rectangle", name: "Not heard yet", x: X(I.heard), y: top, width: (LEN - I.heard) * I.pps, height: ch, cornerRadius: [0, 6, 6, 0], fill: "#060607a6" });
if (I.shorter && at < LEN) out.push({ type: "frame", name: "Time saved", x: X(at) + 4, y: top, width: (LEN - at) * I.pps - 4, height: ch, cornerRadius: 6, stroke: "#ffffff38", strokeWidth: 1.25, strokeDash: [5, 5], strokeAlignment: "inner", justifyContent: "center", alignItems: "center", children: (LEN - at) * I.pps > 90 ? [{ type: "text", name: "Saved label", content: (LEN - at).toFixed(1).replace(".0", "") + " s shorter", fontFamily: "Inter", fontSize: 13, fontWeight: "600", fill: "#a1a1a9" }] : [] });
if (I.playhead >= 0) {
  const x = X(I.playhead);
  out.push({ type: "rectangle", name: "Playhead", x: x - 1, y: 0, width: 2, height: H, fill: I.head });
  out.push({ type: "path", name: "Playhead head", x: x - 7, y: 0, width: 14, height: 18, viewBox: [0, 0, 14, 18], geometry: "M3 0H11Q14 0 14 3V10L7 18L0 10V3Q0 0 3 0Z", fill: I.head });
}
return out;
