import { TrianglesCenterlineDashedHorizontal, TrianglesCenterlineDashedVertical, type LucideIcon } from "lucide-react";
import { flipsOf, type FlipAxis } from "../../lib/flip";
import { flipClips } from "../../lib/store";
import type { Clip } from "../../lib/types";
import { lockedProps, useLockReason } from "../ui";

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
