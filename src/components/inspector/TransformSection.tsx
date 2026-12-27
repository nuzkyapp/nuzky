import { useShallow } from "zustand/react/shallow";
import { ChevronLeft, ChevronRight, Diamond } from "lucide-react";
import { flipsOf } from "../../lib/flip";
import { fillScale, framingOf } from "../../lib/framing";
import { clipOffset, curveIndex, keyframeIndexAt, keyframeTolerance, ownTransform, transformAt, upsertKeyframe } from "../../lib/keyframes";
import { useKeyLabels } from "../../lib/keys";
import { useSweep } from "../../lib/moveSweep";
import { editClip, readoutTime, resetEdits, setClipTransform, useEditor } from "../../lib/store";
import type { Asset, Clip, EditCmd, Transform } from "../../lib/types";
import { IconButton, NumberInput, PropertyField, ROW_LABEL, Section, Segmented, Slider, useLockReason } from "../ui";
import { FlipButtons } from "./FlipButtons";
import { FollowButton } from "./FollowButton";
import { KeyframeCurve } from "./KeyframeCurve";
import { ZoomOnClicksButton } from "./ZoomOnClicksButton";
import { summaryOf, useFold } from "./folds";
import { QUIET } from "./Header";

function KeyframeControls({ clip, at }: { clip: Clip; at: AtPlayhead }) {
  const { seek } = useEditor.getState();
  const fps = useEditor((s) => s.snap!.project.canvas.fps);
  const tol = keyframeTolerance(fps);
  const { prevUs, nextUs, inside, atIndex } = at;
  const has = atIndex >= 0;

  // Built from the latest confirmed keyframes, so a keyframe added a moment ago is kept.
  const toggle = () =>
    editClip(clip.id, (c): EditCmd | EditCmd[] => {
      const offset = clipOffset(c, useEditor.getState().timeUs);
      const i = keyframeIndexAt(c, offset, tol);
      if (i < 0) return { type: "setKeyframes", clipId: c.id, keyframes: upsertKeyframe(c, offset, transformAt(c, ownTransform(c), offset), tol) };
      const rest = c.keyframes.filter((_, j) => j !== i);
      const remove: EditCmd = { type: "setKeyframes", clipId: c.id, keyframes: rest };
      // Removing the last keyframe keeps its values as the clip's fixed transform.
      return rest.length > 0 ? remove : [{ type: "updateClip", clipId: c.id, transform: c.keyframes[i].transform }, remove];
    });

  const keyed = clip.keyframes.length > 0;
  return (
    <>
      {keyed && (
        <IconButton label="Previous keyframe" className={QUIET} disabled={prevUs === null} onClick={() => prevUs !== null && seek(clip.startUs + prevUs)}>
          <ChevronLeft size={14} />
        </IconButton>
      )}
      <IconButton
        label={!inside ? "Move the playhead over this clip to add a keyframe" : has ? "Remove keyframe at playhead" : "Add keyframe at playhead"}
        className={QUIET}
        active={has}
        disabled={!inside}
        onClick={toggle}
      >
        <Diamond size={13} fill={has ? "currentColor" : "none"} />
      </IconButton>
      {keyed && (
        <IconButton label="Next keyframe" className={QUIET} disabled={nextUs === null} onClick={() => nextUs !== null && seek(clip.startUs + nextUs)}>
          <ChevronRight size={14} />
        </IconButton>
      )}
    </>
  );
}

type Moves = Pick<Transform, "x" | "y" | "scale" | "rotation" | "opacity">;

/** What the playhead decides in the Transform section, as plain values. */
interface AtPlayhead {
  inside: boolean;
  atIndex: number;
  /** The keyframe whose curve the playhead is nearest (`curveIndex`), or -1. */
  curve: number;
  prevUs: number | null;
  nextUs: number | null;
}

function movesAt(clip: Clip, timeUs: number): Moves {
  const { x, y, scale, rotation, opacity } = transformAt(clip, ownTransform(clip), clipOffset(clip, timeUs));
  return { x, y, scale, rotation, opacity };
}

function atPlayhead(clip: Clip, timeUs: number, fps: number): AtPlayhead {
  const offset = clipOffset(clip, timeUs);
  const tol = keyframeTolerance(fps);
  const inside = timeUs >= clip.startUs && timeUs <= clip.startUs + clip.durationUs;
  return {
    inside,
    atIndex: inside ? keyframeIndexAt(clip, offset, tol) : -1,
    curve: curveIndex(clip, offset, tol),
    prevUs: [...clip.keyframes].reverse().find((k) => k.tUs < offset - tol)?.tUs ?? null,
    nextUs: clip.keyframes.find((k) => k.tUs > offset + tol)?.tUs ?? null,
  };
}

export const resetTransform = (clipId: string) =>
  editClip(clipId, (c, track, project) => resetEdits(c, track, useEditor.getState().timeUs, project.canvas));

/** What the folded Transform says is set: "Scale 116 % · moved · flipped · 2 keyframes". */
function summary(t: Moves, keyframes: number, flipped: boolean) {
  const parts = [
    Math.abs(t.scale - 1) > 1e-4 && `scale ${Math.round(t.scale * 100)} %`,
    (Math.abs(t.x) > 1e-4 || Math.abs(t.y) > 1e-4) && "moved",
    Math.abs(t.rotation) > 1e-4 && `rotated ${Math.round(t.rotation)}°`,
    flipped && "flipped",
    keyframes > 0 && `${keyframes} keyframe${keyframes === 1 ? "" : "s"}`,
  ].filter((p): p is string => !!p);
  return summaryOf(parts).replace(/, /g, " · ");
}

/**
 * `caption`: says that this moves the one caption, since its style can go to every caption. `fold`: the section
 * folds, as in a video's or image's tab with other sections under it. `follow`: offers Follow under Fit and Fill.
 */
export function TransformSection({
  clip,
  asset,
  caption = false,
  fold = false,
  follow = false,
  onCrop,
}: {
  clip: Clip;
  asset?: Asset;
  caption?: boolean;
  fold?: boolean;
  follow?: boolean;
  onCrop?: () => void;
}) {
  const { withKey } = useKeyLabels();
  const canvas = useEditor((s) => s.snap!.project.canvas);
  // Plain values, so playback re-renders the section only when a keyframed value moves or a keyframe is passed.
  const transform = useEditor(useShallow((s) => movesAt(clip, readoutTime(s))));
  // While a move is shown the playhead runs along it and comes back; what an edit does is told from there.
  const homeUs = useSweep((s) => (s.clipId === clip.id ? s.homeUs : null));
  const at = useEditor(useShallow((s) => atPlayhead(clip, homeUs ?? readoutTime(s), canvas.fps)));
  const { atIndex } = at;
  const set = (patch: Partial<Transform>, key: string) => setClipTransform(clip.id, patch, `${clip.id}:${key}`);
  const keyed = clip.keyframes.length > 0;
  const fill = fillScale(asset, canvas);
  const said = summary(transform, clip.keyframes.length, flipsOf(clip).some(Boolean));
  const folding = useFold("transform", said, said !== "None");

  return (
    <>
      <Section title="Transform" fold={fold ? folding : undefined} actions={<KeyframeControls clip={clip} at={at} />}>
        {caption && <p className="-mt-1 text-[12px] text-muted">Moves this caption only. Position of all captions, in the Text tab, moves every caption.</p>}
        {keyed && (
          <div className="-mt-1 flex min-h-6 items-center justify-between gap-2">
            <p className="tabular text-[12px] text-muted">{atIndex >= 0 ? `Edits change keyframe ${atIndex + 1}` : "Edits add a keyframe"}</p>
            {at.curve >= 0 && <span className="tabular text-[12px] text-muted">{`Move ${at.curve + 1} → ${at.curve + 2}`}</span>}
          </div>
        )}
        {at.curve >= 0 && <KeyframeCurve clip={clip} index={at.curve} />}
        <Slider label="Scale" neutral={100} value={transform.scale * 100} min={10} max={400} step={1} unit="%" format={(v) => String(Math.round(v))} onChange={(v) => set({ scale: v / 100 }, "scale")} />
        <PositionRow x={transform.x} y={transform.y} onChange={(axis, v) => set({ [axis]: v }, axis)} />
        <RotateRow value={transform.rotation} onChange={(v) => set({ rotation: v }, "rot")} flip={asset && asset.kind !== "audio" ? clip : undefined} />
        {asset && asset.kind !== "audio" && (
          <div className="flex min-h-[26px] items-center gap-2">
            <span data-row-label className={`${ROW_LABEL} text-muted`}>
              Frame
            </span>
            <div className="min-w-0 flex-1">
              <Segmented
                label="Frame"
                value={framingOf(transform, fill)}
                onChange={(id) => (id === "crop" ? onCrop?.() : id === "fit" ? set({ scale: 1, x: 0, y: 0 }, "fit") : set({ scale: fill, x: 0, y: 0 }, "fill"))}
                options={[
                  { id: "fit", label: "Fit", title: "Show the whole picture inside the frame" },
                  { id: "fill", label: "Fill", title: "Fill the frame, cutting off what spills over" },
                  ...(onCrop ? [{ id: "crop", label: "Crop…", title: withKey("Crop the picture in the preview", "crop") }] : []),
                ]}
              />
            </div>
          </div>
        )}
        {follow && asset && <ZoomOnClicksButton clip={clip} asset={asset} />}
        {follow && asset && <FollowButton clip={clip} asset={asset} />}
      </Section>
      <Section>
        <Slider label="Opacity" neutral={100} value={transform.opacity * 100} min={0} max={100} step={1} unit="%" format={(v) => String(Math.round(v))} onChange={(v) => set({ opacity: v / 100 }, "opacity")} />
      </Section>
    </>
  );
}

export function RotateRow({ value, onChange, flip, mixed = false }: { value: number; onChange: (v: number) => void; flip?: Clip; mixed?: boolean }) {
  const lock = useLockReason();
  const turned = !lock && (mixed || Math.abs(value) > 1e-4);
  return (
    <div data-peek-row className="flex min-h-[26px] items-center gap-2" title={lock ?? undefined}>
      <span data-row-label className={`${ROW_LABEL} ${turned ? "text-fg" : "text-muted"}`}>
        Rotate
      </span>
      <PropertyField className="w-16" unit="°">
        <NumberInput bare label="Rotation value" value={value} min={-180} max={180} step={1} format={(v) => String(Math.round(v))} onChange={onChange} mixed={mixed} />
      </PropertyField>
      {flip && (
        <>
          <span className="min-w-0 flex-1" />
          <FlipButtons clip={flip} />
        </>
      )}
    </div>
  );
}

export function PositionRow({ x, y, onChange, mixed }: { x: number; y: number; onChange: (axis: "x" | "y", v: number) => void; mixed?: { x: boolean; y: boolean } }) {
  const lock = useLockReason();
  const moved = !lock && (mixed?.x || mixed?.y || Math.abs(x) > 1e-4 || Math.abs(y) > 1e-4);
  return (
    <div className="flex min-h-[26px] items-center gap-2" title={lock ?? undefined}>
      <span data-row-label className={`${ROW_LABEL} truncate ${moved ? "text-fg" : "text-muted"}`}>
        Position
      </span>
      <div className="grid min-w-0 flex-1 grid-cols-2 gap-2">
        {(["x", "y"] as const).map((axis) => (
          <PropertyField key={axis} className="w-full min-w-0" lead={<span aria-hidden className="text-faint">{axis.toUpperCase()}</span>}>
            <NumberInput
              bare
              label={`Position ${axis.toUpperCase()} value`}
              value={(axis === "x" ? x : y) * 100}
              min={-100}
              max={100}
              step={0.5}
              format={(v) => String(Math.round(v * 10) / 10)}
              onChange={(v) => onChange(axis, v / 100)}
              mixed={mixed?.[axis]}
            />
          </PropertyField>
        ))}
      </div>
    </div>
  );
}
