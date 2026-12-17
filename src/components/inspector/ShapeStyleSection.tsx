import { RotateCcw } from "lucide-react";
import { ownTransform } from "../../lib/keyframes";
import { LIMITS } from "../../lib/limits";
import { isLine } from "../../lib/shapes";
import { editClip, useCanvasUnit, useEditor } from "../../lib/store";
import type { Clip, EditCmd, ShapeStyle } from "../../lib/types";
import { Checkbox, ColorInput, IconButton, Section, Slider } from "../ui";
import { useFold } from "./folds";
import { QUIET } from "./Header";
import { CropFields, useCropped } from "./ShapeSection";

type Drawn = Extract<Clip["content"], { type: "shape" }>;

const px = (v: number) => String(Math.round(v));
const pct = (v: number) => String(Math.round(v));
/** How far the sliders reach, in canvas sides: a shape can cover the whole picture twice over. */
const REACH = 2;
/** The thickest outline the slider sets, in pixels of a 1080p picture; an agent may go to 100. */
const THICKEST = 40;
/** The outline of a new shape, which one without a fill gets back when it had none. */
const NEW_OUTLINE = 12;

/** Size, fill, outline and corners of a shape, then its crop. */
export function ShapeStyleSection({ clip, content }: { clip: Clip; content: Drawn }) {
  const canvas = useEditor((s) => s.snap!.project.canvas);
  const unit = useCanvasUnit();
  const { kind, style } = content;
  const line = isLine(kind);
  // Built from the latest confirmed style, so a second slider never overwrites the first.
  const set = (patch: Partial<ShapeStyle> | ((s: ShapeStyle) => Partial<ShapeStyle>), key: string) =>
    editClip(clip.id, (c) => (c.content.type === "shape" ? { type: "updateClip", clipId: c.id, shapeStyle: { ...c.content.style, ...(typeof patch === "function" ? patch(c.content.style) : patch) } } : null), `${clip.id}:shapeStyle:${key}`);
  const cropped = useCropped(clip);
  const fold = useFold("crop", cropped ? "Cropped" : "None", cropped);
  const uncrop = () =>
    editClip(clip.id, (c): EditCmd[] => {
      const whole = <T extends { crop?: unknown }>(t: T) => ({ ...t, crop: null });
      const cmds: EditCmd[] = [{ type: "updateClip", clipId: c.id, transform: whole(ownTransform(c)) }];
      if (c.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: c.id, keyframes: c.keyframes.map((k) => ({ ...k, transform: whole(k.transform) })) });
      return cmds;
    });
  // Twice the picture, but never past the longest side the engine keeps.
  const most = LIMITS.maxShapeSide * Math.min(canvas.width, canvas.height);
  const reach = (side: number) => Math.min(REACH * side, most);

  return (
    <>
      <Section title="Shape">
        {line ? (
          <Slider label="Length" value={style.width} min={1} max={reach(Math.max(canvas.width, canvas.height))} step={1} unit="px" format={px} onChange={(v) => set({ width: v }, "width")} />
        ) : (
          <>
            <Slider label="Width" value={style.width} min={1} max={reach(canvas.width)} step={1} unit="px" format={px} onChange={(v) => set({ width: v }, "width")} />
            <Slider label="Height" value={style.height} min={1} max={reach(canvas.height)} step={1} unit="px" format={px} onChange={(v) => set({ height: v }, "height")} />
          </>
        )}
        {kind === "roundedRectangle" && <Slider label="Corners" value={(style.radius ?? 0) * 100} min={0} max={100} step={1} unit="%" format={pct} onChange={(v) => set({ radius: v / 100 }, "radius")} />}
        {line ? (
          <>
            <Slider label="Thickness" value={style.strokeWidth} min={1} max={THICKEST * unit} step={1} unit="px" format={px} onChange={(v) => set({ strokeWidth: v }, "stroke")} />
            <ColorInput label="Color" name="Line color" value={style.strokeColor} onChange={(v) => set({ strokeColor: v }, "strokeColor")} />
          </>
        ) : (
          <>
            {/* A new fill takes the outline's colour, so the shape reads as one solid piece until it is changed. Without a
                fill a shape always keeps an outline, so it never disappears from the video. */}
            <Checkbox
              toggle
              label="Fill"
              checked={!!style.fill}
              onChange={(on) => set((s) => (on ? { fill: s.fill ?? s.strokeColor } : { fill: null, strokeWidth: s.strokeWidth || NEW_OUTLINE * unit }), "fill")}
            />
            {style.fill && <ColorInput label="Fill color" value={style.fill} onChange={(v) => set({ fill: v }, "fillColor")} />}
            <Slider label="Outline" value={style.strokeWidth} min={style.fill ? 0 : 1} max={THICKEST * unit} step={1} unit="px" format={px} onChange={(v) => set({ strokeWidth: v }, "stroke")} />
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
