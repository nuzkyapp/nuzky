import { useShallow } from "zustand/react/shallow";
import { flipCrop, flipsOf } from "../../lib/flip";
import { ownTransform } from "../../lib/keyframes";
import { RotateCcw } from "lucide-react";
import { NO_CROP, NO_SHAPE } from "../../lib/presets";
import { editClip, readoutTime, setClipTransform, transformAtPlayhead, transformEdit, useCanvasUnit, useEditor } from "../../lib/store";
import type { Asset, Canvas, Clip, Crop, EditCmd, Shape, Transform } from "../../lib/types";
import { ColorInput, IconButton, NumberInput, Section, Segmented, Slider } from "../ui";
import { summaryOf, useFold } from "./folds";
import { QUIET } from "./Header";

type Media = Extract<Clip["content"], { type: "media" }>;
type Kind = "rectangle" | "rounded" | "circle";

/** Every edge keeps at least this much of the picture between it and the opposite one. */
const MIN_VISIBLE = 0.05;
/** The corners of a new picture in picture, so Rounded brings that look back. */
const ROUNDED = 0.15;
const pct = (v: number) => String(Math.round(v));
/** Crop edges move in steps of 0.5 %, so the field shows the half. */
const half = (v: number) => String(Math.round(v * 2) / 2);

const kindOf = (radius: number): Kind => (radius <= 0 ? "rectangle" : radius >= 1 ? "circle" : "rounded");

/** The crop cut further on its longer side, around its centre, so what is left is square. */
export function squareCrop(crop: Crop, asset: Asset): Crop {
  const w = asset.width * (1 - crop.left - crop.right);
  const h = asset.height * (1 - crop.top - crop.bottom);
  if (w > h) {
    const cut = (w - h) / 2 / asset.width;
    return { ...crop, left: crop.left + cut, right: crop.right + cut };
  }
  const cut = (h - w) / 2 / asset.height;
  return { ...crop, top: crop.top + cut, bottom: crop.bottom + cut };
}

/**
 * Circle needs a square: the crop cut further on its longer side, and the layer moved so its side nearer the
 * canvas edge stays where it was. A picture in picture in a corner stays in the corner; a centred layer stays centred.
 */
function circleCrop(t: Transform, asset: Asset, canvas: Canvas): Partial<Transform> {
  const crop = t.crop ?? NO_CROP;
  const square = squareCrop(crop, asset);
  const fit = Math.min(canvas.width / asset.width, canvas.height / asset.height);
  const [w, h] = [asset.width * fit * t.scale, asset.height * fit * t.scale];
  const side = (v: number) => (v > 0.01 ? 1 : v < -0.01 ? -1 : 0);
  const dx = side(t.x) > 0 ? (square.right - crop.right) * w : side(t.x) < 0 ? (crop.left - square.left) * w : 0;
  const dy = side(t.y) > 0 ? (square.bottom - crop.bottom) * h : side(t.y) < 0 ? (crop.top - square.top) * h : 0;
  const r = (t.rotation * Math.PI) / 180;
  return { crop: square, x: t.x + (dx * Math.cos(r) - dy * Math.sin(r)) / canvas.width, y: t.y + (dx * Math.sin(r) + dy * Math.cos(r)) / canvas.height };
}

/** Sets one edge, keeping a strip of the picture between it and the opposite edge. */
export function withEdge(crop: Crop, edge: keyof Crop, value: number): Crop {
  const opposite = { left: "right", right: "left", top: "bottom", bottom: "top" } as const;
  return { ...crop, [edge]: Math.max(0, Math.min(1 - MIN_VISIBLE - crop[opposite[edge]], value)) };
}

const EDGES: { key: keyof Crop; label: string }[] = [
  { key: "left", label: "Left" },
  { key: "right", label: "Right" },
  { key: "top", label: "Top" },
  { key: "bottom", label: "Bottom" },
];

/** Left, Right, Top and Bottom, two to a row, at the playhead, each the side the clip's box shows there after a flip. */
export function CropFields({ clip }: { clip: Clip }) {
  const flips = flipsOf(clip);
  // Plain values, so playback re-renders the fields only when a keyframed crop moves.
  const crop = useEditor(useShallow((s) => flipCrop(transformAtPlayhead(clip, readoutTime(s)).crop ?? NO_CROP, flips)));
  const setEdge = (edge: keyof Crop, v: number) =>
    setClipTransform(clip.id, (t) => ({ crop: flipCrop(withEdge(flipCrop(t.crop ?? NO_CROP, flips), edge, v / 100), flips) }), `${clip.id}:crop:${edge}`);
  return (
    <div className="grid grid-cols-2 gap-2" role="group" aria-label="Crop">
      {EDGES.map((e) => (
        <span key={e.key} className="relative flex items-center">
          <span aria-hidden className={`pointer-events-none absolute left-2 text-[12px] ${crop[e.key] > 0 ? "text-fg" : "text-muted"}`}>
            {e.label}
          </span>
          <NumberInput label={`Crop ${e.key}`} value={crop[e.key] * 100} min={0} max={95} step={0.5} format={half} onChange={(v) => setEdge(e.key, v)} className="h-7 w-full pr-[18px] pl-14" />
          <span aria-hidden className="pointer-events-none absolute right-1.5 text-[11px] text-muted">
            %
          </span>
        </span>
      ))}
    </div>
  );
}

/** Whether the clip's crop cuts anything, at the playhead or in a keyframe. */
export function useCropped(clip: Clip) {
  const crop = useEditor(useShallow((s) => transformAtPlayhead(clip, readoutTime(s)).crop ?? NO_CROP));
  return Object.values(crop).some((v) => v > 0) || clip.keyframes.some((k) => k.transform.crop && Object.values(k.transform.crop).some((v) => v > 0));
}

export function ShapeSection({ clip, content, asset }: { clip: Clip; content: Media; asset?: Asset }) {
  // Plain values, so playback re-renders the section only when a keyframed crop moves.
  const crop = useEditor(useShallow((s) => transformAtPlayhead(clip, readoutTime(s)).crop ?? NO_CROP));
  const shape = content.shape ?? NO_SHAPE;
  const keyed = clip.keyframes.length > 0;
  const unit = useCanvasUnit();
  const plain = !content.shape && Object.values(crop).every((v) => v === 0) && !clip.keyframes.some((k) => k.transform.crop);

  // Built from the latest confirmed shape, so a second slider never overwrites the first.
  const setShape = (patch: Partial<Shape>, key: string) =>
    editClip(clip.id, (c) => (c.content.type === "media" ? { type: "updateClip", clipId: c.id, shape: { ...NO_SHAPE, ...c.content.shape, ...patch } } : null), `${clip.id}:shape:${key}`);
  // A circle needs a square: picking it crops the longer side too, in the same undo step.
  const pickKind = (kind: Kind) =>
    editClip(clip.id, (c, _track, project): EditCmd[] | null => {
      if (c.content.type !== "media") return null;
      const radius = kind === "circle" ? 1 : kind === "rounded" ? ROUNDED : 0;
      const cmds: EditCmd[] = [{ type: "updateClip", clipId: c.id, shape: { ...NO_SHAPE, ...c.content.shape, radius } }];
      if (kind === "circle" && asset) cmds.push(transformEdit(c, project, useEditor.getState().timeUs, (t) => circleCrop(t, asset, project.canvas)));
      return cmds;
    });
  // Shows the whole picture with plain edges again, in every keyframe too.
  const reset = () =>
    editClip(clip.id, (c): EditCmd[] => {
      const whole = <T extends { crop?: Crop | null }>(t: T) => ({ ...t, crop: null });
      const cmds: EditCmd[] = [{ type: "updateClip", clipId: c.id, transform: whole(ownTransform(c)), shape: NO_SHAPE }];
      if (c.keyframes.length > 0) cmds.push({ type: "setKeyframes", clipId: c.id, keyframes: c.keyframes.map((k) => ({ ...k, transform: whole(k.transform) })) });
      return cmds;
    });
  const kind = kindOf(shape.radius);
  const cropped = useCropped(clip);
  const said = summaryOf([kind !== "rectangle" && kind, cropped && "cropped", shape.borderWidth > 0 && "border", shape.shadow > 0 && "shadow"].filter((p): p is string => !!p));
  const fold = useFold("shape", said, said !== "None");

  return (
    <Section
      title="Crop and shape"
      fold={fold}
      actions={
        <IconButton label="Reset crop and shape" className={QUIET} disabled={plain} onClick={reset}>
          <RotateCcw size={14} />
        </IconButton>
      }
    >
      {keyed && <p className="text-[12px] text-muted">The crop follows the transform keyframes</p>}
      <CropFields clip={clip} />
      <Segmented
        label="Shape"
        value={kind}
        onChange={pickKind}
        options={[
          { id: "rectangle", label: "Rectangle", title: "Square corners" },
          { id: "rounded", label: "Rounded", title: "Rounded corners" },
          { id: "circle", label: "Circle", title: "Round, with the crop made square" },
        ]}
      />
      {kind === "rounded" && (
        <Slider label="Corners" value={shape.radius * 100} min={1} max={99} step={1} unit="%" format={pct} onChange={(v) => setShape({ radius: v / 100 }, "radius")} />
      )}
      <Slider label="Border" neutral={0} value={shape.borderWidth} min={0} max={40 * unit} step={1} unit="px" format={pct} onChange={(v) => setShape({ borderWidth: v }, "border")} />
      {shape.borderWidth > 0 && <ColorInput label="Border color" value={shape.borderColor} onChange={(v) => setShape({ borderColor: v }, "borderColor")} />}
      <Slider label="Shadow" neutral={0} value={shape.shadow * 100} min={0} max={100} step={1} unit="%" format={pct} onChange={(v) => setShape({ shadow: v / 100 }, "shadow")} />
    </Section>
  );
}
