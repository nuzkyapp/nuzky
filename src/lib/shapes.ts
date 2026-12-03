import type { ShapeKind } from "./types";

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

