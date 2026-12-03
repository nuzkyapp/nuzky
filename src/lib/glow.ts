/** Where the frame sits on the screen it glows on, in CSS pixels. */
export type GlowLayout = { width: number; height: number; frame: { x: number; y: number; w: number; h: number } };

/** Cells across the screen; the rows follow its shape. */
const COLS = 32;
/** Samples along each side of a cell; the frame is read at these points, not pixel by pixel. */
const TAPS = 6;
/** Cells on each side a box blur averages; three passes come close to a Gaussian over 2.4 cells, about 110 px at 1440. */
const SPREAD = 2;
const DIM = 0.55;
const SATURATE = 1.3;
/** How far past the frame's sides and ends the glow reaches before it is black, as a share of the screen's width and height. */
const REACH_X = 0.18;
const REACH_Y = 0.16;
/** How far a playing frame moves the glow toward its colours, so a cut eases in; a paused frame sets them at once. */
const EASE = 0.3;

/** Three passes of the box blur along both axes, with the edges held. */
function blur(grid: Float32Array, cols: number, rows: number) {
  const tmp = new Float32Array(grid.length);
  for (let pass = 0; pass < 3; pass++) {
    for (const [from, to, along, across, stride, step] of [
      [grid, tmp, cols, rows, 3, cols * 3],
      [tmp, grid, rows, cols, cols * 3, 3],
    ] as const) {
      for (let a = 0; a < across; a++) {
        const base = a * step;
        for (let i = 0; i < along; i++) {
          for (let c = 0; c < 3; c++) {
            let sum = 0;
            for (let k = i - SPREAD; k <= i + SPREAD; k++) sum += from[base + Math.min(along - 1, Math.max(0, k)) * stride + c];
            to[base + i * stride + c] = sum / (2 * SPREAD + 1);
          }
        }
      }
    }
  }
}

/**
 * The light of the frame around the full screen preview: each cell of a small grid over the screen takes the colour
 * of the frame under it, or of the frame's nearest edge beside it, then the grid is blurred, saturated and dimmed for
 * the compositor to stretch over the screen, so no CSS filter runs on every frame. `glowFade` darkens it to black away
 * from the frame.
 */
export function makeGlow() {
  let grid = new Float32Array(0);
  let image: ImageData | null = null;
  return (canvas: HTMLCanvasElement | null, pixels: Uint8ClampedArray, width: number, height: number, playing: boolean, layout: GlowLayout | null) => {
    if (!canvas || !layout || width < 1 || height < 1 || layout.frame.w < 1 || layout.frame.h < 1) return;
    const { frame } = layout;
    const cols = COLS;
    const rows = Math.max(1, Math.round((COLS * layout.height) / layout.width));
    const cw = layout.width / cols;
    const ch = layout.height / rows;
    const sx = width / frame.w;
    const sy = height / frame.h;
    const next = new Float32Array(cols * rows * 3);
    for (let cy = 0; cy < rows; cy++) {
      const y0 = Math.min(Math.max(cy * ch, frame.y), frame.y + Math.max(0, frame.h - ch));
      const y1 = Math.min(y0 + ch, frame.y + frame.h);
      for (let cx = 0; cx < cols; cx++) {
        const x0 = Math.min(Math.max(cx * cw, frame.x), frame.x + Math.max(0, frame.w - cw));
        const x1 = Math.min(x0 + cw, frame.x + frame.w);
        let r = 0;
        let g = 0;
        let b = 0;
        for (let j = 0; j < TAPS; j++) {
          const py = Math.min(height - 1, Math.floor((y0 + ((j + 0.5) * (y1 - y0)) / TAPS - frame.y) * sy));
          for (let i = 0; i < TAPS; i++) {
            const px = Math.min(width - 1, Math.floor((x0 + ((i + 0.5) * (x1 - x0)) / TAPS - frame.x) * sx));
            const at = (py * width + px) * 4;
            r += pixels[at];
            g += pixels[at + 1];
            b += pixels[at + 2];
          }
        }
        const cell = (cy * cols + cx) * 3;
        next[cell] = r / (TAPS * TAPS);
        next[cell + 1] = g / (TAPS * TAPS);
        next[cell + 2] = b / (TAPS * TAPS);
      }
    }
    blur(next, cols, rows);
    const ease = playing && grid.length === next.length ? EASE : 1;
    if (ease < 1) for (let i = 0; i < next.length; i++) next[i] = grid[i] + (next[i] - grid[i]) * ease;
    grid = next;

    if (canvas.width !== cols || canvas.height !== rows || !image) {
      canvas.width = cols;
      canvas.height = rows;
      image = new ImageData(cols, rows);
    }
    const out = image.data;
    for (let cell = 0; cell < cols * rows; cell++) {
      const [red, green, blue] = [grid[cell * 3], grid[cell * 3 + 1], grid[cell * 3 + 2]];
      const luma = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
      out[cell * 4] = (luma + (red - luma) * SATURATE) * DIM;
      out[cell * 4 + 1] = (luma + (green - luma) * SATURATE) * DIM;
      out[cell * 4 + 2] = (luma + (blue - luma) * SATURATE) * DIM;
      out[cell * 4 + 3] = 255;
    }
    canvas.getContext("2d")?.putImageData(image, 0, 0);
    canvas.style.opacity = "1";
  };
}

/** How far in from each edge of the screen the black fades out, in CSS pixels, so no edge ever glows. */
const BORDER = 32;

/**
 * The black over the glow: none at the frame's middle, 55 % just past its sides, all of it by the reach past them,
 * and all of it at every edge of the screen.
 */
export function glowFade({ width, height, frame }: GlowLayout) {
  const rx = frame.w / 2 + REACH_X * width;
  const ry = frame.h / 2 + REACH_Y * height;
  return [
    `linear-gradient(to right, #000, transparent ${BORDER}px, transparent calc(100% - ${BORDER}px), #000)`,
    `linear-gradient(to bottom, #000, transparent ${BORDER}px, transparent calc(100% - ${BORDER}px), #000)`,
    `radial-gradient(ellipse ${rx}px ${ry}px at ${frame.x + frame.w / 2}px ${frame.y + frame.h / 2}px, transparent, rgb(0 0 0 / 0.55) 55%, #000)`,
  ].join(", ");
}
