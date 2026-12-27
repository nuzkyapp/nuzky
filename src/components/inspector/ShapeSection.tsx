import { useShallow } from "zustand/react/shallow";
import { flipCrop, flipsOf } from "../../lib/flip";
import { RotateCcw } from "lucide-react";
import { NO_CROP, NO_SHAPE } from "../../lib/presets";
import { EDGES, cornerEdits, cornersOf, isCropped, uncropEdits, withEdge, type Corners } from "../../lib/crop";
import { cancelCrop, finishCrop, typeCrop, useCropping } from "../../lib/cropUi";
import { editClip, readoutTime, setClipTransform, transformAtPlayhead, useCanvasUnit, useEditor } from "../../lib/store";
import type { Clip, Crop, Shape } from "../../lib/types";
import { ColorInput, IconButton, NumberInput, Section, Segmented, Slider } from "../ui";
import { summaryOf, useFold } from "./folds";
import { QUIET } from "./Header";

type Media = Extract<Clip["content"], { type: "media" }>;

const pct = (v: number) => String(Math.round(v));
/** Crop edges move in steps of 0.5 %, so the field shows the half. */
const half = (v: number) => String(Math.round(v * 2) / 2);

/** Left, Right, Top and Bottom, two to a row, at the playhead, each the side the clip's box shows there after a flip. */
export function CropFields({ clip }: { clip: Clip }) {
  const flips = flipsOf(clip);
  // While the preview shows the crop, the fields are that crop's.
  const chosen = useCropping((s) => (s.at?.clipId === clip.id ? s.at.crop : null));
  // Plain values, so playback re-renders the fields only when a keyframed crop moves.
  const crop = useEditor(useShallow((s) => flipCrop(chosen ?? transformAtPlayhead(clip, readoutTime(s)).crop ?? NO_CROP, flips)));
  const setEdge = (edge: keyof Crop, v: number) => {
    const cut = (from: Crop | null | undefined) => flipCrop(withEdge(flipCrop(from ?? NO_CROP, flips), edge, v / 100), flips);
    if (chosen) typeCrop(cut(chosen));
    else void setClipTransform(clip.id, (t) => ({ crop: cut(t.crop) }), `${clip.id}:crop:${edge}`);
  };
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

export function ShapeSection({ clip, content }: { clip: Clip; content: Media }) {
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
  const pickKind = (corners: Corners) => {
    finishCrop();
    void editClip(clip.id, (c, _track, project) => cornerEdits(c, project, useEditor.getState().timeUs, corners));
  };
  // Shows the whole picture with plain edges again, in every keyframe too.
  const reset = () => {
    cancelCrop();
    void editClip(clip.id, (c) => uncropEdits(c, NO_SHAPE));
  };
  const kind = cornersOf(shape.radius);
  const cropped = isCropped(clip);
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
