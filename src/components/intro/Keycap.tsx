import { useEffect, useState } from "react";
import { CornerDownLeft, MousePointerClick, Scissors } from "lucide-react";
import { chordsOf } from "../../lib/keys";
import { MAC } from "../../lib/system";

const GLYPHS: Record<string, string> = { Shift: "⇧", ...(MAC ? { Cmd: "⌘", Option: "⌥" } : {}) };

/** The caps of a chord as this system names it: ⌘ and B, or Ctrl and B. */
const capsOf = (chord: string) => chord.split(/\+(?!$)/).map((part) => GLYPHS[part] ?? part);

/** Whether the keys of `chords`, as they are stored, are held down now. */
function useHeld(chords: string[]) {
  const [held, setHeld] = useState(false);
  const list = chords.join(" ");
  useEffect(() => {
    const down = (e: KeyboardEvent) => chordsOf(e).some((c) => list.split(" ").includes(c)) && setHeld(true);
    const up = () => setHeld(false);
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    window.addEventListener("blur", up);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
      window.removeEventListener("blur", up);
    };
  }, [list]);
  return held;
}

function Cap({ children, wide = false }: { children: React.ReactNode; wide?: boolean }) {
  return (
    <span className={`keycap ${wide ? "px-3 text-[14px]" : "w-[42px] text-[18px] [@media(max-height:720px)]:w-9"}`}>
      <span className="keycap-face">{children}</span>
    </span>
  );
}

/**
 * The key that makes the drawn move, large enough to be found on the keyboard; a click on it makes the move too. It goes
 * down with the real key. Without a key for the action it shows the action's scissors, for `pointer` a click.
 */
export function Keycap({ chord, stored = [], label, pointer = false, onClick }: { /** As this system names it. */ chord?: string; stored?: string[]; label: string; pointer?: boolean; onClick?: () => void }) {
  const held = useHeld(stored);
  const caps = pointer ? [<MousePointerClick key="p" size={20} strokeWidth={2.2} />] : chord === "Enter" ? [<CornerDownLeft key="e" size={20} strokeWidth={2.4} />] : chord ? capsOf(chord) : [<Scissors key="s" size={19} strokeWidth={2.2} />];
  const body = caps.map((cap, i) => (
    <Cap key={i} wide={typeof cap === "string" && cap.length > 1}>
      {cap}
    </Cap>
  ));
  const look = `keycaps flex shrink-0 gap-1.5 rounded-[11px] ${held ? "is-held" : ""}`;
  if (!onClick)
    return (
      <span aria-hidden className={look}>
        {body}
      </span>
    );
  return (
    <button type="button" aria-label={label} title={label} data-intro-key onClick={onClick} className={look}>
      {body}
    </button>
  );
}
