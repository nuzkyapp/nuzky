import { Pause } from "lucide-react";
import { lockedProps } from "../ui";

export const TIMELINE_EMPTY = "Add a clip to the timeline first";

/** An icon button's label: `label`, or while `why` turns it off, `name` with the reason. */
export const labelOr = (name: string, label: string, why: string | null) => (why ? `${name}: ${why[0].toLowerCase()}${why.slice(1)}` : label);

export function TimeFace({ now, length, lengthClass = "" }: { now: string; length: string | null; lengthClass?: string }) {
  return (
    <span className="timecode flex min-w-0 items-baseline whitespace-nowrap pl-4 text-[15px]">
      <span className="font-semibold text-fg">{now.slice(0, -3)}</span>
      <span className="font-medium text-muted">{now.slice(-3)}</span>
      {length !== null && <span className={`ml-2.5 text-[13px] font-medium text-muted ${lengthClass}`}>/ {length}</span>}
    </span>
  );
}

export function PlayButton({ playing, label, title, disabledReason, onClick }: { playing: boolean; label: string; title: string; disabledReason: string | null; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={title}
      onClick={onClick}
      {...lockedProps(disabledReason)}
      className="m-px flex h-[38px] w-[38px] items-center justify-center rounded-full bg-fg text-well shadow-[0_1px_3px_rgb(0_0_0/.4)] transition-transform duration-[120ms] ease-out not-aria-disabled:active:scale-95 aria-disabled:cursor-not-allowed aria-disabled:opacity-40"
    >
      {playing ? (
        <Pause size={16} fill="currentColor" strokeWidth={0} />
      ) : (
        <svg aria-hidden width={13} height={16} viewBox="0 0 13 16" className="translate-x-[1.5px]">
          <path d="M0 1q0-2 2-1l10 7q2 1 0 2l-10 7q-2 1-2-1z" fill="currentColor" />
        </svg>
      )}
    </button>
  );
}
