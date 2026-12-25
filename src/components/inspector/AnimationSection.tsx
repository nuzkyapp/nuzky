import { useEffect, useRef, useState, type ReactNode } from "react";
import type { TileSource } from "../../lib/tiles";
import { Ban } from "lucide-react";
import { ANIMATIONS, DEFAULT_ANIMATION_US, LOOPS, LOOP_ROUND_US } from "../../lib/presets";
import { editClip, maxAnimationUs, useEditor } from "../../lib/store";
import { animationScene, loopOf, loopScene } from "../../lib/tileScenes";
import { US } from "../../lib/time";
import type { AnimationKind, Clip, EditCmd, TileScene } from "../../lib/types";
import { PictureGrid, PresetTile, Section, Segmented, Slider } from "../ui";
import { useFold } from "./folds";

type Slot = "in" | "out" | "loop";

const NONE = "No animation";

const nameOf = (kind: AnimationKind) => ANIMATIONS.find((a) => a.kind === kind)?.label;
const loopName = (clip: Clip) => LOOPS.find((l) => l.kind === clip.animLoop?.kind)?.label;

function summary(clip: Clip) {
  const said = (slot: string, a: Clip["animIn"]) => a && `${slot}: ${nameOf(a.kind)} ${(a.durationUs / US).toFixed(1)} s`;
  const parts = [said("In", clip.animIn), said("Out", clip.animOut), clip.animLoop && `Loop: ${loopName(clip)}`].filter(Boolean);
  return parts.length ? parts.join(" · ") : "None";
}

export function AnimationSection({ clip, fold = false }: { clip: Clip; fold?: boolean }) {
  const said = summary(clip);
  const folding = useFold("animation", said, said !== "None");
  const [slot, setSlot] = useState<Slot>("in");
  const text = clip.content.type === "text";
  const dot = (set: boolean) => (set ? <span aria-label="set" className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null);
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    section.current?.querySelector(`[aria-pressed="true"]:not([data-seg]):not([title="${NONE}"])`)?.scrollIntoView({ block: "nearest" });
  }, [slot, clip.id]);
  const choice = (
      <Segmented
        label="Animation slot"
        value={slot}
        onChange={setSlot}
        options={[
          { id: "in", label: <>In{dot(!!clip.animIn)}</>, title: clip.animIn ? `In: ${nameOf(clip.animIn.kind)}` : "Entry animation" },
          { id: "out", label: <>Out{dot(!!clip.animOut)}</>, title: clip.animOut ? `Out: ${nameOf(clip.animOut.kind)}` : "Exit animation" },
          {
            id: "loop",
            label: <>Loop{dot(!!clip.animLoop)}</>,
            title: clip.animLoop ? `Loop: ${loopName(clip)}` : "Animation that repeats while the clip shows",
          },
        ]}
      />
  );
  return (
    <Section title="Animation" fold={fold ? folding : undefined} ref={section}>
      {slot === "loop" ? <LoopPresets clip={clip} choice={choice} /> : <EndPresets clip={clip} slot={slot} presets={ANIMATIONS.filter((a) => text || !a.textOnly)} choice={choice} />}
    </Section>
  );
}

/** The slot and its duration, which stay in view over the scrolling presets. */
function Pinned({ children }: { children: ReactNode }) {
  return <div className="sticky top-0 z-10 -mx-3 flex flex-col gap-2.5 bg-[color-mix(in_srgb,white_2.5%,var(--color-panel))] px-3 pb-2.5">{children}</div>;
}

/** The scrolling presets; one scrolled to, or reached with Shift+Tab, stops under the pinned rows rather than behind them. */
function Presets({ children }: { children: ReactNode }) {
  return (
    <div className="[&_button]:scroll-mt-[92px]">
      <PictureGrid>{children}</PictureGrid>
    </div>
  );
}

function None({ selected, onClick }: { selected: boolean; onClick: () => void }) {
  return (
    <PresetTile label="None" selected={selected} onClick={onClick} title={NONE} canvas>
      <span className="absolute inset-0 flex items-center justify-center text-muted">
        <Ban size={18} />
      </span>
    </PresetTile>
  );
}

/** A tile's picture of a scene of the clip, by what of the project it shows. */
function usePicture(clip: Clip) {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  return (name: string, scene: () => TileScene): TileSource => ({ key: `animation ${epoch} ${revision} ${clip.id} ${name}`, scene });
}

function EndPresets({ clip, slot, presets, choice }: { clip: Clip; slot: "in" | "out"; presets: typeof ANIMATIONS; choice: ReactNode }) {
  const edit = useEditor((s) => s.edit);
  const picture = usePicture(clip);
  const current = slot === "in" ? clip.animIn : clip.animOut;
  const maxS = maxAnimationUs(clip.durationUs) / US;
  const durationUs = Math.min(current?.durationUs ?? DEFAULT_ANIMATION_US, Math.round(maxS * US));
  const set = (kind: AnimationKind | null): EditCmd => ({ type: "setAnimation", clipId: clip.id, slot, animation: kind ? { kind, durationUs } : null });
  const shown = (kind: AnimationKind) => picture(`${slot} ${kind} ${durationUs}`, () => animationScene(clip, slot, kind, durationUs));
  return (
    <>
      <Pinned>
        {choice}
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
      </Pinned>
      <Presets>
        <None selected={!current} onClick={() => edit(set(null))} />
        {presets.map((a) => (
          <PresetTile key={a.kind} label={a.label} selected={current?.kind === a.kind} onClick={() => edit(set(a.kind))} picture={shown(a.kind)} />
        ))}
      </Presets>
    </>
  );
}

function LoopPresets({ clip, choice }: { clip: Clip; choice: ReactNode }) {
  const edit = useEditor((s) => s.edit);
  const picture = usePicture(clip);
  const current = clip.animLoop ?? null;
  const [min, max] = LOOP_ROUND_US;
  const set = (preset: (typeof LOOPS)[number] | null): EditCmd => ({ type: "setLoop", clipId: clip.id, loop: preset && loopOf(clip, preset) });
  const shown = (preset: (typeof LOOPS)[number]) => picture(`loop ${preset.kind} ${loopOf(clip, preset).durationUs}`, () => loopScene(clip, preset));
  return (
    <>
      <Pinned>
        {choice}
        <Slider
          label="Each round"
          value={(current?.durationUs ?? DEFAULT_ANIMATION_US) / US}
          min={min / US}
          max={max / US}
          step={0.1}
          unit="s"
          format={(v) => v.toFixed(1)}
          disabled={!current}
          title={current ? undefined : "Pick an animation first"}
          onChange={(v) =>
            editClip(clip.id, (c) => (c.animLoop ? { type: "setLoop", clipId: c.id, loop: { ...c.animLoop, durationUs: Math.round(v * US) } } : null), `${clip.id}:anim-loop`)
          }
        />
      </Pinned>
      <Presets>
        <None selected={!current} onClick={() => edit(set(null))} />
        {LOOPS.map((l) => (
          <PresetTile key={l.kind} label={l.label} selected={current?.kind === l.kind} onClick={() => edit(set(l))} picture={shown(l)} />
        ))}
      </Presets>
    </>
  );
}
