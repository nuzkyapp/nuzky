import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Check, Rewind } from "lucide-react";
import { chooseSpeed, recordingVoiceover, stepSpeed } from "../../lib/actions";
import { useVoiceover } from "../../lib/voiceover";
import { chose } from "../../lib/exit";
import { SPEEDS, speedLabel, usePreview } from "../../lib/preview";
import { useEditor } from "../../lib/store";
import { useKeyLabels } from "../../lib/keys";

const capsOf = (chord: string | undefined) => (!chord ? [] : chord === "<" || chord === ">" ? ["⇧", chord] : chord.split(/\+(?!$)/).map((part) => (part === "Shift" ? "⇧" : part)));

/** The preview's playback speed in the middle of the transport: what it plays at now, and a menu to choose the speed Play uses. */
export function SpeedMenu({ disabled }: { disabled: boolean }) {
  const { key } = useKeyLabels();
  const playing = useEditor((s) => s.playing);
  const rate = usePreview((s) => s.rate);
  const speed = usePreview((s) => s.speed);
  const recording = useVoiceover((s) => recordingVoiceover(s.phase));
  const [open, setOpen] = useState<{ keyboard: boolean } | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const shown = playing ? Math.abs(rate) : speed;
  const backward = playing && rate < 0;
  const keys = [key("playBackward"), key("stop"), key("playForward")].filter(Boolean).join(", ");
  const title = recording ? "The voiceover records at 1×" : `Playback speed${keys ? ` (${keys})` : ""}`;

  const closeToTrigger = () => {
    setOpen(null);
    trigger.current?.focus();
  };

  useEffect(() => {
    if (!open) return;
    ref.current?.querySelector<HTMLElement>(open.keyboard ? "[aria-checked=true]" : "[role=menu]")?.focus();
    const close = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && setOpen(null);
    const escape = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      closeToTrigger();
    };
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", escape, true);
    return () => {
      window.removeEventListener("pointerdown", close);
      window.removeEventListener("keydown", escape, true);
    };
  }, [open]);

  const onMenuKey = (e: KeyboardEvent<HTMLDivElement>) => {
    e.stopPropagation();
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = [...e.currentTarget.querySelectorAll<HTMLElement>("[role=menuitemradio], [role=menuitem]")];
    const i = items.indexOf(document.activeElement as HTMLElement);
    items[(i + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus();
  };

  const step = (direction: -1 | 1, label: string, end: string) => {
    const at = direction > 0 ? SPEEDS[SPEEDS.length - 1] : SPEEDS[0];
    const last = speed === at;
    return (
      <button
        type="button"
        role="menuitem"
        aria-disabled={last || undefined}
        title={last ? end : undefined}
        onClick={(e) => {
          if (last) return;
          chose(e.currentTarget);
          stepSpeed(direction);
          closeToTrigger();
        }}
        className="flex h-[26px] w-full items-center gap-1 rounded-[7px] pr-2 pl-8 text-left hover:bg-white/[.08] focus-visible:bg-white/[.08] focus-visible:outline-offset-[-2px] aria-disabled:cursor-not-allowed aria-disabled:opacity-40 aria-disabled:hover:bg-transparent"
      >
        <span className="flex-1 text-[12px] text-muted">{label}</span>
        {capsOf(key(direction > 0 ? "faster" : "slower")).map((cap, i) => (
          <kbd key={i} className="flex h-[18px] min-w-[18px] items-center justify-center rounded-[5px] bg-white/[.08] px-[5px] font-sans text-[11px] font-medium text-muted shadow-[inset_0_-1px_0_rgb(255_255_255/.12)]">
            {cap}
          </kbd>
        ))}
      </button>
    );
  };

  return (
    <div className="relative" ref={ref}>
      <button
        ref={trigger}
        type="button"
        data-speed
        aria-haspopup="menu"
        aria-expanded={!!open}
        aria-label={`Playback speed: ${backward ? "backwards at " : ""}${speedLabel(shown)}`}
        title={title}
        disabled={disabled || recording}
        onClick={(e) => setOpen(open ? null : { keyboard: e.detail === 0 })}
        className={`tabular flex h-7 min-w-[46px] items-center justify-center gap-1 rounded-full px-2.5 text-[13px] font-semibold shadow-[inset_0_1px_0_rgb(255_255_255/.12)] transition-colors duration-[120ms] ease-out disabled:cursor-not-allowed disabled:opacity-40 ${
          open ? "bg-white/[.15]" : "bg-white/[.07] enabled:hover:bg-white/[.12]"
        } ${shown !== 1 || backward ? "text-accent" : "text-fg"}`}
      >
        {backward && <Rewind size={12} fill="currentColor" aria-hidden />}
        {speedLabel(shown)}
      </button>
      {open && (
        <div
          data-exit
          role="menu"
          aria-label="Playback speed"
          tabIndex={-1}
          onKeyDown={onMenuKey}
          className="overlay menu-in absolute outline-none bottom-[44px] left-1/2 z-50 w-44 origin-bottom -translate-x-1/2 rounded-xl p-1.5 shadow-[inset_0_0_0_1px_rgb(255_255_255/.1),0_1px_2px_rgb(0_0_0/.5),0_14px_36px_rgb(0_0_0/.65)]"
        >
          <p className="flex h-7 items-center px-2 text-[12px] font-semibold text-muted">Playback speed</p>
          {SPEEDS.map((s) => (
            <button
              key={s}
              type="button"
              role="menuitemradio"
              aria-checked={s === speed}
              onClick={(e) => {
                chose(e.currentTarget);
                chooseSpeed(s);
                closeToTrigger();
              }}
              className="flex h-[30px] w-full items-center gap-2 rounded-[7px] px-2 text-left hover:bg-white/[.08] focus-visible:bg-white/[.08] focus-visible:outline-offset-[-2px]"
            >
              <span className="flex w-4 shrink-0 justify-center">{s === speed && <Check size={14} className="text-accent" />}</span>
              <span className={`tabular flex-1 text-[13px] text-fg ${s === speed ? "font-semibold" : "font-medium"}`}>{speedLabel(s)}</span>
              {s === 1 && <span className="text-[12px] text-muted">Normal</span>}
            </button>
          ))}
          <div className="px-2 py-[5px]">
            <div className="h-px bg-white/[.08]" />
          </div>
          {step(-1, "Slower", `${speedLabel(SPEEDS[0])} is the slowest`)}
          {step(1, "Faster", `${speedLabel(SPEEDS[SPEEDS.length - 1])} is the fastest`)}
        </div>
      )}
    </div>
  );
}
