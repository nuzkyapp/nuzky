import { useState } from "react";
import type { TileSource } from "../../lib/tiles";
import { Ban } from "lucide-react";
import { ANIMATIONS } from "../../lib/presets";
import { animationScene } from "../../lib/tileScenes";
import { editClip, useEditor } from "../../lib/store";
import { US } from "../../lib/time";
import type { AnimationKind, Clip } from "../../lib/types";
import { PictureGrid, PresetTile, Section, Segmented, Slider } from "../ui";

const DEFAULT_US = 500_000;

export function AnimationSection({ clip }: { clip: Clip }) {
  const [slot, setSlot] = useState<"in" | "out">("in");
  const edit = useEditor((s) => s.edit);
  const text = clip.content.type === "text";
  const current = slot === "in" ? clip.animIn : clip.animOut;
  const maxS = Math.max(0.1, Math.min(5, Math.floor((clip.durationUs / US) * 10) / 10));
  const durationUs = Math.min(current?.durationUs ?? DEFAULT_US, Math.round(maxS * US));

  const pick = (kind: AnimationKind | null) => edit({ type: "setAnimation", clipId: clip.id, slot, animation: kind ? { kind, durationUs } : null });
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  const picture = (kind: AnimationKind): TileSource => ({
    key: `animation ${epoch} ${revision} ${clip.id} ${slot} ${kind} ${durationUs}`,
    scene: () => animationScene(clip, slot, kind, durationUs),
  });
  const dot = (set: boolean) => (set ? <span aria-label="set" className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null);

  return (
    <Section title="Animation">
      <Segmented
        label="Animation slot"
        value={slot}
        onChange={setSlot}
        options={[
          { id: "in", label: <>In{dot(!!clip.animIn)}</>, title: clip.animIn ? `In: ${ANIMATIONS.find((a) => a.kind === clip.animIn!.kind)?.label}` : "Entry animation" },
          { id: "out", label: <>Out{dot(!!clip.animOut)}</>, title: clip.animOut ? `Out: ${ANIMATIONS.find((a) => a.kind === clip.animOut!.kind)?.label}` : "Exit animation" },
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
