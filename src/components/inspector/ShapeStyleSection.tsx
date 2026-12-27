import { RotateCcw } from "lucide-react";
import { isCropped, uncropEdits } from "../../lib/crop";
import { isLine, shapeReach, thickestOutline, withFill } from "../../lib/shapes";
import { editClip, useEditor } from "../../lib/store";
import type { Clip, ShapeStyle } from "../../lib/types";
import { Checkbox, ColorInput, IconButton, Section, Slider } from "../ui";
import { useFold } from "./folds";
import { QUIET } from "./Header";
import { CropFields } from "./ShapeSection";

type Drawn = Extract<Clip["content"], { type: "shape" }>;

const px = (v: number) => String(Math.round(v));
const pct = (v: number) => String(Math.round(v));
/** Size, fill, outline and corners of a shape, then its crop. */
export function ShapeStyleSection({ clip, content }: { clip: Clip; content: Drawn }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const { kind, style } = content;
  const line = isLine(kind);
  // Built from the latest confirmed style, so a second slider never overwrites the first.
  const set = (patch: Partial<ShapeStyle> | ((s: ShapeStyle) => Partial<ShapeStyle>), key: string) =>
    editClip(clip.id, (c) => (c.content.type === "shape" ? { type: "updateClip", clipId: c.id, shapeStyle: { ...c.content.style, ...(typeof patch === "function" ? patch(c.content.style) : patch) } } : null), `${clip.id}:shapeStyle:${key}`);
  const cropped = isCropped(clip);
  const fold = useFold("crop", cropped ? "Cropped" : "None", cropped);
  const uncrop = () => editClip(clip.id, (c) => uncropEdits(c));
  return (
    <>
      <Section title="Shape">
        {line ? (
          <Slider label="Length" value={style.width} min={1} max={shapeReach(canvas, Math.max(canvas.width, canvas.height))} step={1} unit="px" format={px} onChange={(v) => set({ width: v }, "width")} />
        ) : (
          <>
            <Slider label="Width" value={style.width} min={1} max={shapeReach(canvas, canvas.width)} step={1} unit="px" format={px} onChange={(v) => set({ width: v }, "width")} />
            <Slider label="Height" value={style.height} min={1} max={shapeReach(canvas, canvas.height)} step={1} unit="px" format={px} onChange={(v) => set({ height: v }, "height")} />
          </>
        )}
        {kind === "roundedRectangle" && <Slider label="Corners" value={(style.radius ?? 0) * 100} min={0} max={100} step={1} unit="%" format={pct} onChange={(v) => set({ radius: v / 100 }, "radius")} />}
        {line ? (
          <>
            <Slider label="Thickness" value={style.strokeWidth} min={1} max={thickestOutline(canvas)} step={1} unit="px" format={px} onChange={(v) => set({ strokeWidth: v }, "stroke")} />
            <ColorInput label="Color" name="Line color" value={style.strokeColor} onChange={(v) => set({ strokeColor: v }, "strokeColor")} />
          </>
        ) : (
          <>
            <Checkbox toggle label="Fill" checked={!!style.fill} onChange={(on) => set((s) => withFill(s, on, canvas), "fill")} />
            {style.fill && <ColorInput label="Fill color" value={style.fill} onChange={(v) => set({ fill: v }, "fillColor")} />}
            <Slider label="Outline" value={style.strokeWidth} min={style.fill ? 0 : 1} max={thickestOutline(canvas)} step={1} unit="px" format={px} onChange={(v) => set({ strokeWidth: v }, "stroke")} />
            {style.strokeWidth > 0 && <ColorInput label="Outline color" value={style.strokeColor} onChange={(v) => set({ strokeColor: v }, "strokeColor")} />}
          </>
        )}
      </Section>
      <Section
        title="Crop"
        fold={fold}
        actions={
          <IconButton label="Reset crop" className={QUIET} disabled={!cropped} onClick={uncrop}>
            <RotateCcw size={14} />
          </IconButton>
        }
      >
        {clip.keyframes.length > 0 && <p className="text-[12px] text-muted">The crop follows the transform keyframes</p>}
        <CropFields clip={clip} />
      </Section>
    </>
  );
}
