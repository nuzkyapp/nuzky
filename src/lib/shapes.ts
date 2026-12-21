import { LIMITS } from "./limits";
import { canvasUnit } from "./presets";
import type { Canvas, ShapeKind, ShapeStyle } from "./types";

/** The Shapes tab's tiles, in their order. */
export const SHAPES: { kind: ShapeKind; name: string }[] = [
  { kind: "rectangle", name: "Rectangle" },
  { kind: "roundedRectangle", name: "Rounded rectangle" },
  { kind: "ellipse", name: "Ellipse" },
  { kind: "arrow", name: "Arrow" },
  { kind: "line", name: "Line" },
];

export const shapeName = (kind: ShapeKind) => SHAPES.find((s) => s.kind === kind)?.name ?? "Shape";

/** "an ellipse", "a rounded rectangle". */
export const aShape = (kind: ShapeKind) => {
  const name = shapeName(kind).toLowerCase();
  return `${/^[aeiou]/.test(name) ? "an" : "a"} ${name}`;
};

/** A line or an arrow: one colour and a thickness, its height set by them. */
export const isLine = (kind: ShapeKind) => kind === "arrow" || kind === "line";


/** The engine's `SHAPE_COLOR`, which a new shape is drawn in. */
export const SHAPE_COLOR = "#ff453a";

/** How far the size sliders reach, in canvas sides: a shape can cover the whole picture twice over. */
const REACH = 2;
/** The thickest outline the sliders set, in pixels of a 1080p picture; an agent may go to 100. */
const THICKEST = 40;
/** The outline of a new shape, which one without a fill gets back when it had none. */
const NEW_OUTLINE = 12;

/** The longest a shape's side of the canvas side `side` goes: twice the picture, but never past the longest side the engine keeps. */
export const shapeReach = (canvas: Canvas, side: number) => Math.min(REACH * side, LIMITS.maxShapeSide * Math.min(canvas.width, canvas.height));

export const thickestOutline = (canvas: Canvas) => THICKEST * canvasUnit(canvas);

/**
 * What turning a shape's fill on or off changes. A new fill takes the outline's colour, so the shape reads as one solid
 * piece until it is changed. Without a fill a shape always keeps an outline, so it never disappears from the video.
 */
export const withFill = (s: ShapeStyle, on: boolean, canvas: Canvas): Partial<ShapeStyle> =>
  on ? { fill: s.fill ?? s.strokeColor } : { fill: null, strokeWidth: s.strokeWidth || NEW_OUTLINE * canvasUnit(canvas) };
