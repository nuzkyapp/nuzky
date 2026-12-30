import type { ComponentProps, ReactNode } from "react";
import { systemKey } from "../../lib/keys";
import { MAC } from "../../lib/system";
import { Button } from "../ui";

/** Setup's buttons are 44 px capsules; `small` ones stand in a row of their own. */
export function Big({ small, className = "", ...rest }: ComponentProps<typeof Button> & { small?: boolean }) {
  const quiet = rest.variant !== "primary";
  return <Button pill className={`${small ? "h-[34px] px-3.5 text-[13px]" : `h-11 text-[15px] ${quiet ? "px-[18px]" : "px-[22px]"}`} ${quiet ? "wel-quiet" : ""} ${className}`} {...rest} />;
}

/** The question over its answers, which screen readers hear as the panel's name. */
export function Question({ title, children, compact, width }: { title: ReactNode; children?: ReactNode; compact: boolean; width?: number }) {
  return (
    <div className={`flex flex-col ${compact ? "gap-1.5" : "gap-2.5"}`}>
      <h1 id="welcome-question" data-in className={`font-bold leading-[1.12] text-fg ${compact ? "text-[30px] tracking-[-1px]" : "text-[36px] tracking-[-1.3px]"}`} style={{ maxWidth: compact ? undefined : width }}>
        {title}
      </h1>
      {children && (
        <p id="welcome-explanation" data-in className="text-[15px] leading-[1.5] text-muted">
          {children}
        </p>
      )}
    </div>
  );
}

const MAC_MARKS: Record<string, string> = { Ctrl: "⌘", Alt: "⌥", Shift: "⇧" };
const MAC_ORDER = ["Alt", "Shift", "Ctrl"];
/** A chord's modifiers and its key as this system prints them on its keyboard. */
export function marks(chord: string): { mods: string[]; key: string } {
  const parts = chord.split(/\+(?!$)/);
  const key = parts.pop() ?? "";
  if (!MAC) return { mods: parts, key };
  return { mods: parts.sort((a, b) => MAC_ORDER.indexOf(a) - MAC_ORDER.indexOf(b)).map((m) => MAC_MARKS[m] ?? m), key };
}

/** "⌘K" on a Mac and "Ctrl+K" elsewhere, in a sentence. */
export const spoken = (chord: string) => (MAC ? marks(chord).mods.join("") + marks(chord).key : systemKey(chord));

/** A chord as key caps, one per key; three keys share a cap, so a column of them stays narrow. */
export function Caps({ chord, dim }: { chord: string | undefined; dim?: boolean }) {
  if (!chord) return <span className="text-[13px] text-muted">None</span>;
  const { mods, key } = marks(chord);
  const caps = mods.length > 1 ? [[...mods.map((m) => (m === "Shift" ? "⇧" : m)), key].join(MAC ? "" : " ")] : [...mods, key];
  return (
    <span className={`flex shrink-0 gap-1 ${dim ? "opacity-[.62]" : ""}`}>
      {caps.map((cap) => (
        <kbd key={cap} className="wel-cap flex h-7 items-center rounded-[7px] px-2 font-sans text-[13px] font-semibold whitespace-nowrap text-fg">
          {cap}
        </kbd>
      ))}
    </span>
  );
}

/** A switch as large as setup's rows. */
export function BigSwitch({ label, checked, onChange, describedBy }: { label: string; checked: boolean; onChange: (on: boolean) => void; describedBy?: string }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} aria-describedby={describedBy} onClick={() => onChange(!checked)} className={`relative h-[26px] w-[42px] shrink-0 rounded-full transition-colors duration-150 ${checked ? "bg-accent-strong" : "bg-white/[.16]"}`}>
      <span className={`absolute top-[3px] left-[3px] size-5 rounded-full bg-white transition-transform duration-200 ease-[cubic-bezier(.32,.72,0,1)] ${checked ? "translate-x-4" : ""}`} />
    </button>
  );
}

/** Arrow keys, Home and End along a list of answers, as in a group of radio buttons. */
export function answerKeys(e: React.KeyboardEvent<HTMLElement>) {
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("[role=radio]")];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  const to = { ArrowDown: at + 1, ArrowRight: at + 1, ArrowUp: at - 1, ArrowLeft: at - 1, Home: 0, End: rows.length - 1 }[e.key];
  if (to === undefined || !rows.length) return;
  e.preventDefault();
  rows[Math.max(0, Math.min(rows.length - 1, to))]?.focus();
}

export const chosenRow = "bg-accent/[.14] shadow-[inset_0_0_0_1.5px_var(--color-accent)]";
export const idleRow = "hover:bg-white/[.04]";
