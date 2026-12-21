import { useEffect, useRef, useState, type ReactNode } from "react";
import type { TileSource } from "../../lib/tiles";
import { Ban } from "lucide-react";
import { ANIMATIONS, LOOPS, LOOP_ROUND_US } from "../../lib/presets";
import { editClip, useEditor } from "../../lib/store";
import { US } from "../../lib/time";
import type { AnimationKind, Clip, EditCmd, LoopKind } from "../../lib/types";
import { PictureGrid, PresetTile, Section, Segmented, Slider } from "../ui";

type Slot = "in" | "out" | "loop";

const DEFAULT_US = 500_000;
const NONE = "No animation";

/**
 * How far through each animation its tile's still is drawn, so no two tiles look alike when still: Pop at its
 * overshoot, those that turn or uncover the clip while they still do, the others half way, Typewriter part-typed.
 */
const SHOWN: Partial<Record<AnimationKind, number>> = { pop: 0.6, blur: 0.25, rise: 0.2, wipe: 0.2, bounce: 0.25, swing: 0.3, spin: 0.35, flip: 0.15 };
/** The same for a loop, in rounds: at its farthest from rest. */
const LOOP_SHOWN: Record<LoopKind, number> = { pulse: 0.5, bounce: 0.5, float: 0.25, sway: 0.25, shake: 0.07, jelly: 0.25, blink: 0.55, spin: 0.08 };
/** A tile plays its animation with this much of the clip still around it, so the move reads as one. */
const HOLD_US = 600_000;
/** A loop's tile plays whole rounds up to this long, so it goes round without a jump. */
const LOOP_PLAYED_US = 4 * US;

export function AnimationSection({ clip }: { clip: Clip }) {
  const [slot, setSlot] = useState<Slot>("in");
  const text = clip.content.type === "text";
  const dot = (set: boolean) => (set ? <span aria-label="set" className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null);
  const named = (kind: AnimationKind) => ANIMATIONS.find((a) => a.kind === kind)?.label;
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
          { id: "in", label: <>In{dot(!!clip.animIn)}</>, title: clip.animIn ? `In: ${named(clip.animIn.kind)}` : "Entry animation" },
          { id: "out", label: <>Out{dot(!!clip.animOut)}</>, title: clip.animOut ? `Out: ${named(clip.animOut.kind)}` : "Exit animation" },
          {
            id: "loop",
            label: <>Loop{dot(!!clip.animLoop)}</>,
            title: clip.animLoop ? `Loop: ${LOOPS.find((l) => l.kind === clip.animLoop!.kind)?.label}` : "Animation that repeats while the clip shows",
          },
        ]}
      />
  );
  return (
    <Section title="Animation" ref={section}>
      {slot === "loop" ? <LoopPresets clip={clip} choice={choice} /> : <EndPresets clip={clip} slot={slot} presets={ANIMATIONS.filter((a) => text || !a.textOnly)} choice={choice} />}
    </Section>
  );
}

/** The slot and its duration, which stay in view over the scrolling presets. */
function Pinned({ children }: { children: ReactNode }) {
  return <div className="sticky top-0 z-10 -mx-4 flex flex-col gap-2.5 bg-panel px-4 pb-2.5">{children}</div>;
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

/** A tile's picture of the clip with `cmd` applied, by what of the project it shows. */
function usePicture(clip: Clip) {
  const epoch = useEditor((s) => s.snap?.sessionEpoch);
  const revision = useEditor((s) => s.snap?.revision);
  return (name: string, cmd: EditCmd, atUs: number, fromUs: number, untilUs: number): TileSource => ({
    key: `animation ${epoch} ${revision} ${clip.id} ${name}`,
    scene: () => ({ type: "edits", cmds: [cmd], atUs, fromUs, untilUs }),
  });
}

function EndPresets({ clip, slot, presets, choice }: { clip: Clip; slot: "in" | "out"; presets: typeof ANIMATIONS; choice: ReactNode }) {
  const edit = useEditor((s) => s.edit);
  const picture = usePicture(clip);
  const current = slot === "in" ? clip.animIn : clip.animOut;
  const maxS = Math.max(0.1, Math.min(5, Math.floor((clip.durationUs / US) * 10) / 10));
  const durationUs = Math.min(current?.durationUs ?? DEFAULT_US, Math.round(maxS * US));
  const set = (kind: AnimationKind | null): EditCmd => ({ type: "setAnimation", clipId: clip.id, slot, animation: kind ? { kind, durationUs } : null });
  const end = clip.startUs + clip.durationUs;
  // The clip with the animation, drawn part way through it and playing it, as the export shows it.
  const shown = (kind: AnimationKind) => {
    const through = SHOWN[kind] ?? 0.5;
    // An exit is its entry backwards, Pop apart, which overshoots at the same point of both.
    const atUs = Math.round(slot === "in" ? clip.startUs + durationUs * through : end - durationUs * (kind === "pop" ? 1 - through : through));
    const [fromUs, untilUs] = slot === "in" ? [clip.startUs, clip.startUs + durationUs + HOLD_US] : [end - durationUs - HOLD_US, end];
    return picture(`${slot} ${kind} ${durationUs}`, set(kind), atUs, fromUs, untilUs);
  };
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
  // Another kind starts at its own pace, as a round of Spin and one of Shake have nothing in common.
  const set = (preset: (typeof LOOPS)[number] | null): EditCmd => ({
    type: "setLoop",
    clipId: clip.id,
    loop: !preset ? null : current?.kind === preset.kind ? current : { kind: preset.kind, durationUs: preset.durationUs },
  });
  const shown = (preset: (typeof LOOPS)[number]) => {
    const round = current?.kind === preset.kind ? current.durationUs : preset.durationUs;
    // Between the entry and the exit, so the tile shows the loop alone.
    const entered = Math.min(clip.animIn?.durationUs ?? 0, clip.durationUs / 2);
    const leaves = clip.durationUs - Math.min(clip.animOut?.durationUs ?? 0, clip.durationUs / 2);
    const played = Math.floor(Math.min(LOOP_PLAYED_US, leaves - entered) / round) * round || Math.min(LOOP_PLAYED_US, leaves - entered);
    const farthest = round * LOOP_SHOWN[preset.kind];
    const first = farthest + Math.max(0, Math.ceil((entered - farthest) / round)) * round;
    const at = first < leaves ? first : (entered + leaves) / 2;
    return picture(`loop ${preset.kind} ${round}`, set(preset), clip.startUs + at, clip.startUs + entered, clip.startUs + entered + played);
  };
  return (
    <>
      <Pinned>
        {choice}
        <Slider
          label="Each round"
          value={(current?.durationUs ?? DEFAULT_US) / US}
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
