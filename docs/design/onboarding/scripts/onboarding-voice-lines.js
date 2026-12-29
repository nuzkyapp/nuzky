/**
 * @schema 2.28
 * @input keep: number = 0
 * @input gap: number = 5
 */
const W = pencil.width, H = pencil.height, keep = Math.round(pencil.input.keep), gap = pencil.input.gap, out = [];
const P = [[5.2, 2.4], [13.0, 1.6], [20.4, 2.8], [28.1, 1.5], [35.0, 2.1], [41.6, 1.6]];
const rows = []; let t = 0;
P.forEach(p => { rows.push([t, p[0], p[1]]); t = p[0] + p[1]; }); rows.push([t, 48, 0]);
const s = W / Math.max(...rows.map(r => r[1] - r[0] + r[2])), rh = (H - gap * (rows.length - 1)) / rows.length;
const film = Math.round(rh * 0.52), wave = rh - film;
rows.forEach(([a, b, d], k) => {
  const y = k * (rh + gap), w = (b - a) * s, kids = [], tw = film * 1.15, tail = d * s;
  for (let i = 0; i * tw < w; i++) {
    const v = (i * 7 + k * 3) % 4 * 0.015, x0 = 0.2 + v, x1 = 0.86 + v, y0 = 0.23, y1 = 0.56, sx = 1 / (x1 - x0), sy = 1 / (y1 - y0);
    kids.push({ type: "rectangle", name: "Frame", x: i * tw, y: 0, width: tw, height: film, fill: { type: "image", url: "assets/sample-person-portrait.jpg", mode: "cover", transform: [sx, 0, 0, sy, -x0 * sx, -y0 * sy] } });
  }
  let g = "";
  const amp = q => { const near = Math.min(q - a, b - q), word = 0.35 + 0.65 * Math.abs(Math.sin(q * 4.1 + Math.sin(q * 1.7) * 2)); return Math.max(0.08, word * (0.45 + 0.55 * Math.abs(Math.sin(q * 23.7) * Math.cos(q * 41.3 + 1))) * Math.min(1, near * 4 + 0.15)); };
  for (let px = 3; px < w - 1; px += 3) { const h = Math.max(1.5, amp(a + px / s) * (wave - 5)); g += "M" + px + " " + (wave / 2 - h / 2).toFixed(1) + "V" + (wave / 2 + h / 2).toFixed(1); }
  kids.push({ type: "rectangle", name: "Sound", x: 0, y: film, width: w, height: wave, fill: "#123f2a" });
  kids.push({ type: "path", name: "Voice", x: 0, y: film, width: w, height: wave, viewBox: [0, 0, w, wave], geometry: g, stroke: "#5fd394", strokeWidth: 2 });
  out.push({ type: "frame", name: "Line " + (k + 1), x: 0, y, width: w, height: rh, cornerRadius: 7, clip: true, layout: "none", children: kids });
  if (!d) return;
  const done = k === 0, kept = k === keep && !done;
  const text = done ? "Cut" : kept ? "Kept" : "−" + d.toFixed(1) + " s";
  const label = [{ type: "text", name: "Pause label", content: text, fontFamily: "Inter", fontSize: 13, fontWeight: "600", fill: done ? "#8e8e96" : kept ? "#9fe3bf" : "#ffffff" }];
  if (done) label.unshift({ type: "icon", name: "Done", library: "lucide", icon: "check", width: 14, height: 14, fill: "#30d158" });
  out.push({ type: "frame", name: (done ? "Cut pause " : kept ? "Kept pause " : "Pause ") + (k + 1), x: w + 3, y, width: tail - 3, height: rh, cornerRadius: 7, gap: 5, padding: done ? [0, 8] : 0, justifyContent: done ? "start" : "center", alignItems: "center", fill: done ? "#00000000" : kept ? "#123f2a" : "#ffffff14", stroke: done || kept ? "#00000000" : "#ffffff", strokeWidth: 1.75, strokeDash: [5, 4], strokeAlignment: "inner", children: label });
});
return out;
