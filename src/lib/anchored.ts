import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from "react";

/**
 * Keeps a list with a search field at the control that opened it: below it when there is room, otherwise above, always
 * inside the window. The field takes the keyboard once it shows, and a click elsewhere closes the list.
 */
export function useAnchored(anchor: HTMLElement, { width, height, align = "start", onClose }: { width: number; height: number; align?: "start" | "end"; onClose: () => void }): { ref: RefObject<HTMLDivElement | null>; search: RefObject<HTMLInputElement | null>; pos: CSSProperties } {
  const ref = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [pos, setPos] = useState<CSSProperties>({ visibility: "hidden" });

  useLayoutEffect(() => {
    const r = anchor.getBoundingClientRect();
    const wide = Math.max(r.width, width);
    const left = Math.max(8, Math.min(align === "end" ? r.right - wide : r.left, window.innerWidth - wide - 8));
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    if (below >= 240 || below >= above) setPos({ left, width: wide, top: r.bottom + 4, maxHeight: Math.min(height, below) });
    else setPos({ left, width: wide, bottom: window.innerHeight - r.top + 4, maxHeight: Math.min(height, above) });
  }, [anchor, width, height, align]);

  // After positioning: a hidden field cannot take focus.
  useEffect(() => {
    if (pos.visibility !== "hidden") search.current?.focus();
  }, [pos]);

  useEffect(() => {
    const outside = (e: Event) => !ref.current?.contains(e.target as Node) && !anchor.contains(e.target as Node) && onClose();
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
    };
  }, [anchor, onClose]);

  return { ref, search, pos };
}
