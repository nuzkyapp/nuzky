import { useState } from "react";
import type { TileSource } from "../../lib/tiles";
import { Ban } from "lucide-react";
import { ANIMATIONS, DEFAULT_ANIMATION_US } from "../../lib/presets";
import { editClip, useEditor } from "../../lib/store";
import { US } from "../../lib/time";
import type { AnimationKind, Clip } from "../../lib/types";
import { PictureGrid, PresetTile, Section, Segmented, Slider } from "../ui";
import { useFold } from "./folds";


/**
 * How far through each animation its tile's still is drawn, so no two tiles look alike when still: Pop at its
 * overshoot, the others half way, Typewriter part-typed.
 */
const SHOWN: Partial<Record<AnimationKind, number>> = { pop: 0.6 };
/** A tile plays its animation with this much of the clip still around it, so the move reads as one. */
const HOLD_US = 600_000;

const nameOf = (kind: AnimationKind) => ANIMATIONS.find((a) => a.kind === kind)?.label;

function summary(clip: Clip) {
  const said = (slot: string, a: Clip["animIn"]) => a && `${slot}: ${nameOf(a.kind)} ${(a.durationUs / US).toFixed(1)} s`;
  const parts = [said("In", clip.animIn), said("Out", clip.animOut)].filter(Boolean);
  return parts.length ? parts.join(" · ") : "None";
}

export function AnimationSection({ clip, fold = false }: { clip: Clip; fold?: boolean }) {
  const said = summary(clip);
  const folding = useFold("animation", said, said !== "None");
  const [slot, setSlot] = useState<"in" | "out">("in");
  const edit = useEditor((s) => s.edit);
  const text = clip.content.type === "text";
  const current = slot === "in" ? clip.animIn : clip.animOut;
  const maxS = Math.max(0.1, Math.min(5, Math.floor((clip.durationUs / US) * 10) / 10));
  const durationUs = Math.min(current?.durationUs ?? DEFAULT_ANIMATION_US, Math.round(maxS * US));

  const pick = (kind: AnimationKind | null) => edit({ type: "setAnimation", clipId: clip.id, slot, animation: kind ? { kind, durationUs } : null });
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const end = clip.startUs + clip.durationUs;
  // The clip with the animation, drawn half way through it and playing it, as the export shows it.
  const picture = (kind: AnimationKind): TileSource => {
    const through = SHOWN[kind] ?? 0.5;
    const atUs = Math.round(slot === "in" ? clip.startUs + durationUs * through : end - durationUs * (1 - through));
    const [fromUs, untilUs] = slot === "in" ? [clip.startUs, clip.startUs + durationUs + HOLD_US] : [end - durationUs - HOLD_US, end];
    return {
      key: `animation ${epoch} ${revision} ${clip.id} ${slot} ${kind} ${durationUs}`,
      scene: () => ({ type: "edits", cmds: [{ type: "setAnimation", clipId: clip.id, slot, animation: { kind, durationUs } }], atUs, fromUs, untilUs }),
    };
  };
  const dot = (set: boolean) => (set ? <span aria-label="set" className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null);

  return (
    <Section title="Animation" fold={fold ? folding : undefined}>
      <Segmented
        label="Animation slot"
        value={slot}
        onChange={setSlot}
        options={[
          { id: "in", label: <>In{dot(!!clip.animIn)}</>, title: clip.animIn ? `In: ${nameOf(clip.animIn.kind)}` : "Entry animation" },
          { id: "out", label: <>Out{dot(!!clip.animOut)}</>, title: clip.animOut ? `Out: ${nameOf(clip.animOut.kind)}` : "Exit animation" },
        ]}
      />
      <PictureGrid>
        <PresetTile label="None" selected={!current} onClick={() => pick(null)} title="No animation" canvas>
          <span className="absolute inset-0 flex items-center justify-center text-muted">
            <Ban size={18} />
          </span>
        </PresetTile>
        {ANIMATIONS.filter((a) => text || !a.textOnly).map((a) => (
          <PresetTile key={a.kind} label={a.label} selected={current?.kind === a.kind} onClick={() => pick(a.kind)} picture={picture(a.kind)} />
        ))}
      </PictureGrid>
      <Slider
        label="Duration"
        value={durationUs / US}
        min={0.1}
        max={maxS}
        step={0.1}
        unit="s"
        format={(v) => v.toFixed(1)}
        disabled={!current}
        title={current ? undefined : "Pick an animation first"}
        onChange={(v) =>
          editClip(
            clip.id,
            (c) => {
              const anim = slot === "in" ? c.animIn : c.animOut;
              return anim ? { type: "setAnimation", clipId: c.id, slot, animation: { ...anim, durationUs: Math.round(v * US) } } : null;
            },
            `${clip.id}:anim-${slot}`,
          )
        }
      />
    </Section>
  );
}
