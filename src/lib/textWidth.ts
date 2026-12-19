const measured = new Map<string, number>();
let pen: CanvasRenderingContext2D | null = null;

export function labelWidth(text: string, weight: number, size = 11, family = "Inter UI") {
  const key = `${weight} ${size} ${family} ${text}`;
  let w = measured.get(key);
  if (w === undefined) {
    pen ??= document.createElement("canvas").getContext("2d");
    if (!pen) return text.length * size * 0.6;
    pen.font = `${weight} ${size}px "${family}"`;
    w = Math.ceil(pen.measureText(text).width);
    if (measured.size > 4000) measured.clear();
    measured.set(key, w);
  }
  return w;
}
