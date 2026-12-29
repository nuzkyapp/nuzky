/**
 * @schema 2.28
 * @input seed: number = 1
 * @input color: color = #7fd6a4
 */
let s = pencil.input.seed * 7919 + 13;
const rand = () => { s = (s * 16807) % 2147483647; return s / 2147483647; };
const step = 4;
const count = Math.floor((pencil.width - 12) / step);
const left = (pencil.width - (count * step - 2)) / 2;
const nodes = [];
for (let i = 0; i < count; i++) {
  const t = i / Math.max(1, count - 1);
  const swell = Math.sin(Math.PI * Math.min(1, 0.12 + t * 0.88)) * 0.5 + Math.abs(Math.sin(t * 9 + pencil.input.seed)) * 0.5;
  const h = Math.max(3, Math.round((pencil.height - 14) * (0.18 + 0.82 * swell * (0.45 + 0.55 * rand()))));
  nodes.push({ type: "rectangle", name: "Peak " + (i + 1), x: left + i * step, y: (pencil.height - h) / 2, width: 2, height: h, cornerRadius: 1, fill: pencil.input.color });
}
return nodes;
