/**
 * @schema 2.28
 * @input mode: enum("wide", "tall", "strip", "shot") = "wide"
 * @input start: number = 0
 * @input word: string = "ONE TAKE"
 * @input dim: number = 0
 * @input cuts: number = 0
 * @input labels: string = ""
 * @input playhead: number = -1
 * @input pose: number = 0
 * @input span: number = 300
 */
const P = {
  approach: { url: "assets/rider-approach.webp", ar: 1.5, b: [0.142, 0.858, 0.041, 0.88] },
  takeoff: { url: "assets/rider-takeoff.webp", ar: 1.5, b: [0.165, 0.81, 0.015, 0.861] },
  grab: { url: "assets/rider-grab.webp", ar: 1.7768, b: [0.307, 0.713, 0.147, 0.573] },
  method: { url: "assets/rider-method.webp", ar: 0.6667, b: [0.094, 0.917, 0.045, 0.752] },
  descent: { url: "assets/rider-descent.webp", ar: 1.5, b: [0.142, 0.777, 0.034, 0.88] },
  landed: { url: "assets/rider-landed.webp", ar: 1.5, b: [0.188, 0.765, 0.034, 0.906] },
};
const W = pencil.width, H = pencil.height, I = pencil.input;
const out = [];
const rider = (name, cx, cy, rw, z, ox, oy, into, rot) => {
  const p = P[name], w = rw / (p.b[1] - p.b[0]), h = w / p.ar;
  const t = (rot || 0) * Math.PI / 180, vx = w * (p.b[0] + p.b[1]) / 2, vy = h * (p.b[2] + p.b[3]) / 2;
  const x = cx - (vx * Math.cos(t) + vy * Math.sin(t)), y = cy - (vy * Math.cos(t) - vx * Math.sin(t));
  if (name === "approach" || (name === "landed")) into.push({ type: "ellipse", name: "Contact shadow", x: (cx - rw * 0.46 - ox) * z, y: (cy + h * (p.b[3] - p.b[2]) / 2 - 7 - oy) * z, width: rw * 0.96 * z, height: 18 * z, fill: "#0a2a6b80", effect: { type: "blur", radius: 6 * z } });
  into.push({ type: "rectangle", name: "Rider " + name, x: (x - ox) * z, y: (y - oy) * z, width: w * z, height: h * z, rotation: rot || 0, fill: { type: "image", url: p.url, mode: "stretch" } });
};
const WIDE = [["approach", 112, 604, 186], ["takeoff", 330, 330, 196], ["grab", 588, 158, 216], ["method", 852, 156, 140], ["descent", 1106, 326, 196, -30], ["landed", 1322, 590, 176]];
const TALL = [["takeoff", 158, 146, 160], ["grab", 226, 297, 206], ["method", 204, 440, 122], ["descent", 268, 572, 150, -30], ["landed", 206, 694, 150]];
const grad = (a, b) => ({ type: "gradient", gradientType: "linear", rotation: 180, colors: [{ color: a, position: 0 }, { color: b, position: 1 }] });
const wide = (z, ox, oy, w, h, into, only) => {
  into.push({ type: "rectangle", name: "Sky", x: 0, y: 0, width: w, height: h, fill: "#003d92" });
  into.push({ type: "rectangle", name: "Sky fade", x: 0, y: -oy * z, width: w, height: 203 * z, fill: grad("#002a78", "#003d92") });
  into.push({ type: "rectangle", name: "Range", x: (-110 - ox) * z, y: (202 - oy) * z, width: 1660 * z, height: 558 * z, fill: { type: "image", url: "assets/range.jpg", mode: "stretch" } });
  into.push({ type: "rectangle", name: "Horizon blend", x: 0, y: (200 - oy) * z, width: w, height: 180 * z, fill: grad("#003d92", "#003d9200") });
  if (I.word && only === undefined) into.push({ type: "text", name: "Word", x: (0 - ox) * z, y: (262 - oy) * z, width: 1440 * z, textGrowth: "fixed-width", textAlign: "center", content: I.word, fontFamily: "Inter", fontWeight: "900", fontSize: 262 * z, letterSpacing: -9 * z, lineHeight: 1, fill: "#ffffff" });
  WIDE.forEach((r, i) => { if (only === undefined || only === i) rider(r[0], r[1], r[2], r[3], z, ox, oy, into, r[4]); });
};
if (I.mode === "shot") {
  const r = WIDE[Math.round(I.pose)], z = W / I.span, vh = H / z;
  wide(z, Math.min(1540 - I.span, r[1] - I.span / 2), Math.min(760 - vh, Math.max(0, r[2] - vh / 2)), W, H, out, Math.round(I.pose));
} else if (I.mode === "wide") {
  wide(H / 760, I.start, 0, W, H, out);
} else if (I.mode === "tall") {
  const oy = I.start;
  out.push({ type: "rectangle", name: "Drop", x: -30, y: -oy, width: 475, height: 844, fill: { type: "image", url: "assets/drop.jpg", mode: "stretch" } });
  if (I.word) I.word.split(" ").forEach((t, i) => out.push({ type: "text", name: "Word " + t, x: -10, y: 146 + i * 222 - oy, width: 410, textGrowth: "fixed-width", textAlign: "center", content: t, fontFamily: "Inter", fontWeight: "900", fontSize: t.length > 3 ? 138 : 150, letterSpacing: -7, lineHeight: 1, fill: "#ffffff" }));
  TALL.forEach(r => rider(r[0], r[1], r[2], r[3], 1, 0, oy, out, r[4]));
} else {
  const B = [0, 220, 460, 720, 980, 1220, 1440].map(v => v * W / 1440), top = 26, fh = H - top;
  const cuts = Math.round(I.cuts), labels = I.labels.split("|");
  for (let i = 0; i <= 60; i++) {
    const x = i * W / 60, major = i % 10 === 0;
    if (major && i < 60) out.push({ type: "text", name: "Time", x: x + 6, y: 2, content: "00:0" + i / 10, fontFamily: "Geist Mono", fontSize: 11, fill: "#a1a1a9" });
    out.push({ type: "rectangle", name: "Tick", x: x, y: major ? 4 : 11, width: 1, height: major ? 12 : 4, fill: major ? "#ffffff4d" : "#ffffff26" });
  }
  const seg = [];
  for (let i = 0; i < cuts; i++) seg.push([B[i], B[i + 1]]);
  seg.push([B[cuts], W]);
  seg.forEach(([a, b], k) => {
    const x0 = a + (k ? 2 : 0), x1 = b - (k < seg.length - 1 ? 2 : 0), w = x1 - x0;
    const kids = [], tw = 120;
    for (let x = Math.floor(a / tw) * tw; x < b; x += tw) {
      const mid = (Math.max(x, a) + Math.min(x + tw, b)) / 2;
      let m = 0; while (m < 5 && mid > B[m + 1]) m++;
      const r = WIDE[m], z = fh / 250, th = [];
      wide(z, r[1] - tw / z / 2, Math.min(510, Math.max(0, r[2] - 125)), tw, fh, th, m);
      kids.push({ type: "frame", name: "Frame", x: x - x0, y: 0, width: tw, height: fh, clip: true, layout: "none", children: th });
    }
    if (labels[k]) kids.push({ type: "frame", name: "Clip label", x: 8, y: 8, padding: [4, 8], cornerRadius: 6, fill: "#000000b3", children: [{ type: "text", name: "Clip name", content: labels[k], fontFamily: "Inter", fontSize: 12, fontWeight: "600", fill: "#ffffff" }] });
    out.push({ type: "frame", name: "Clip " + (k + 1), x: x0, y: top, width: w, height: fh, clip: true, cornerRadius: 6, layout: "none", children: kids });
  });
  const ph = I.playhead >= 0 ? I.playhead * W / 1440 : -1;
  if (ph >= 0) {
    out.push({ type: "rectangle", name: "Playhead", x: ph - 1, y: 0, width: 2, height: H, fill: "#ff5837" });
    out.push({ type: "path", name: "Playhead head", x: ph - 7, y: 0, width: 14, height: 18, viewBox: [0, 0, 14, 18], geometry: "M3 0H11Q14 0 14 3V10L7 18L0 10V3Q0 0 3 0Z", fill: "#ff694d" });
  }
}
if (I.dim > 0) out.push({ type: "rectangle", name: "Dim", x: 0, y: 0, width: W, height: H, fill: "#060607" + Math.round(I.dim * 255).toString(16).padStart(2, "0") });
return out;
