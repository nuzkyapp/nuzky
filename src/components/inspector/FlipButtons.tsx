import { TrianglesCenterlineDashedHorizontal, TrianglesCenterlineDashedVertical, type LucideIcon } from "lucide-react";
import { flipsOf, type FlipAxis } from "../../lib/flip";
import { flipClips } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { NumberInput, lockedProps, useLockReason } from "../ui";

/** lucide's flip-horizontal-2 and flip-vertical-2 as the mockups draw them: the mirror line between two triangles. */
const AXES: { axis: FlipAxis; label: string; Icon: LucideIcon }[] = [
  { axis: "horizontal", label: "Flip horizontally", Icon: TrianglesCenterlineDashedVertical },
  { axis: "vertical", label: "Flip vertically", Icon: TrianglesCenterlineDashedHorizontal },
];

/** Flip horizontally and Flip vertically of a video or image; each shows on while set. */
export function FlipButtons({ clip }: { clip: Clip }) {
  const lock = useLockReason();
  const flips = flipsOf(clip);
  return (
    <>
      {AXES.map(({ axis, label, Icon }, i) => {
        const on = flips[i];
        return (
          <button
            key={axis}
            type="button"
            aria-label={label}
            aria-pressed={on}
            title={label}
            data-flip={axis}
            onClick={() => void flipClips([clip.id], axis)}
            {...lockedProps(lock)}
            className={`flex h-[26px] w-[30px] shrink-0 items-center justify-center rounded-[6px] transition-colors duration-[120ms] ease-out ${
              on ? "bg-accent/[.18] text-accent" : "bg-white/[.043] text-[#d4d4da]"
            } ${lock ? "cursor-not-allowed opacity-40" : `active:brightness-75 ${on ? "" : "hover:bg-white/[.08] hover:text-fg"}`}`}
          >
            <Icon size={14} />
          </button>
        );
      })}
    </>
  );
}

/** A video's or image's rotation: its field without a slider, as the preview's handle turns it, then the flips. */
export function RotationRow({ clip, rotation, onChange }: { clip: Clip; rotation: number; onChange: (v: number) => void }) {
  const lock = useLockReason();
  const turned = !lock && Math.round(rotation) !== 0;
  return (
    <div data-peek-row className="flex min-h-7 items-center gap-2" title={lock ?? undefined}>
      <span className={`w-20 shrink-0 truncate text-[12px] leading-4 ${turned ? "text-fg" : "text-muted"}`}>Rotation</span>
      <span className="relative flex shrink-0 items-center">
        <NumberInput label="Rotation value" value={rotation} min={-180} max={180} step={1} format={(v) => String(Math.round(v))} onChange={onChange} className="w-16 pr-[18px]" />
        <span aria-hidden className="pointer-events-none absolute right-1.5 text-[11px] text-muted">
          °
        </span>
      </span>
      <span className="min-w-0 flex-1" />
      <FlipButtons clip={clip} />
    </div>
  );
}
