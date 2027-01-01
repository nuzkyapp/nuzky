import { useEffect, useRef, useState } from "react";
import { Volume1, Volume2, VolumeX } from "lucide-react";
import { useKeyLabels } from "../../lib/keys";
import { TRANSPORT_FG } from "../../lib/layout";
import { setVolume, toggleMuted, usePreview } from "../../lib/preview";
import { IconButton, LockReason, RangeInput } from "../ui";

/** Long enough to cross from the button to the slider by a corner. */
const CLOSE_DELAY_MS = 200;

/** Mute in the transport, with the preview's volume above it while the pointer or the keyboard is there. */
export function VolumeControl() {
  const { withKey } = useKeyLabels();
  const { muted, volume, full } = usePreview();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const closing = useRef(0);
  const shown = muted ? 0 : volume;
  const percent = `${Math.round(shown * 100)}%`;
  const label = withKey(muted ? "Unmute the preview" : "Mute the preview", "mute");
  const Icon = muted ? VolumeX : volume < 0.5 ? Volume1 : Volume2;

  const show = () => {
    window.clearTimeout(closing.current);
    setOpen(true);
  };
  const closeSoon = () => {
    window.clearTimeout(closing.current);
    closing.current = window.setTimeout(() => {
      if (!ref.current?.querySelector(":focus-visible")) setOpen(false);
    }, CLOSE_DELAY_MS);
  };
  useEffect(() => () => window.clearTimeout(closing.current), []);

  return (
    // The volume changes nothing in the project, so it stays open to the user while an agent edits.
    <LockReason.Provider value={null}>
      <div
        ref={ref}
        data-volume
        className="relative"
        onPointerEnter={show}
        onPointerLeave={(e) => {
          // A drag may leave the slider; it closes once the button is let go outside.
          if (e.buttons === 0) return closeSoon();
          window.addEventListener("pointerup", (up) => !ref.current?.contains(up.target as Node) && closeSoon(), { once: true });
        }}
        onFocus={(e) => e.target.matches(":focus-visible") && show()}
        onBlur={(e) => !ref.current?.contains(e.relatedTarget) && !ref.current?.matches(":hover") && closeSoon()}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !open) return;
          e.preventDefault();
          e.stopPropagation();
          button.current?.focus();
          setOpen(false);
        }}
      >
        {/* In full screen the tooltip has no room below and would cover the slider. */}
        <IconButton ref={button} round label={label} title={full ? "" : label} active={muted} onClick={toggleMuted} className={TRANSPORT_FG}>
          <Icon size={18} />
        </IconButton>
        {open && (
          <div className="absolute bottom-full left-1/2 z-50 -translate-x-1/2 pb-3">
            <div data-exit className="overlay menu-in flex h-9 w-44 items-center gap-2.5 rounded-xl px-3">
              <RangeInput label="Preview volume" value={Math.round(shown * 100)} min={0} max={100} step={1} onChange={(v) => setVolume(v / 100)} valueText={percent} className="min-w-0 flex-1" />
              <span className="tabular w-9 shrink-0 text-right text-[12px] text-fg">{percent}</span>
            </div>
          </div>
        )}
      </div>
    </LockReason.Provider>
  );
}
