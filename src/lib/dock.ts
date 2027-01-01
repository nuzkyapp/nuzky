import { useEffect, useState } from "react";
import { create } from "zustand";
import { GAP, MARGIN, PANE_MIN, PREVIEW_MIN, RAIL, topBar } from "./layout";
import { useEditor } from "./store";

/** Where the AI panel sits: a full-height column at either edge, sharing the inspector's column, or floating. */
export type DockMode = "right" | "left" | "inspector" | "float";
/** What the column the AI panel shares with the inspector shows. */
export type Column = "ai" | "inspector";
export type Rect = { x: number; y: number; w: number; h: number };

export const DOCK_DEFAULT = 336;
export const DOCK_MIN = 300;
const DOCK_MAX = 640;
const FLOAT_MIN_W = 300;
const FLOAT_MIN_H = 320;
/**
 * The editor beside a docked panel: the window's margin, the rail, a 300 px inspector, the narrowest preview, and the gaps,
 * the last one before the panel. The library's pane beside the rail needs that much more: an open library without it opens
 * over the preview, and the cover editor, reels and the voiceover always keep it.
 */
const EDITOR_MIN = MARGIN + RAIL + PANE_MIN.inspector + PREVIEW_MIN + 3 * GAP;
const LIBRARY_ROOM = PANE_MIN.library + GAP;

type Saved = { open: boolean; mode: DockMode; width: number; float: Rect };
/** `libraryInline`: the cover editor, reels or the voiceover take the library's pane, which then stays beside the rail (LeftPanel keeps it). */
type Dock = Saved & { column: Column; libraryInline: boolean };
const KEY = "nuzky.aiPanel";
/** Saved places from before the right column became the default say so, so the inspector's place moves to it once. */
const PLACES = 2;

const defaultFloat = (): Rect => {
  const y = topBar(window.innerHeight) + GAP;
  return { x: window.innerWidth - MARGIN - 380, y, w: 380, h: Math.min(600, window.innerHeight - y - MARGIN) };
};

function load(): Saved {
  const fallback: Saved = { open: false, mode: "right", width: DOCK_DEFAULT, float: defaultFloat() };
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (!v || typeof v !== "object") return fallback;
    const f = v.float;
    const float = f && [f.x, f.y, f.w, f.h].every(Number.isFinite) ? f : fallback.float;
    return {
      open: v.open === true,
      mode: v.mode === "inspector" && v.places !== PLACES ? "right" : ["right", "left", "inspector", "float"].includes(v.mode) ? v.mode : "right",
      width: Number.isFinite(v.width) ? v.width : DOCK_DEFAULT,
      float,
    };
  } catch {
    return fallback;
  }
}

export const useDock = create<Dock>(() => ({ ...load(), column: "ai", libraryInline: false }));
useDock.subscribe((s) => localStorage.setItem(KEY, JSON.stringify({ open: s.open, mode: s.mode, width: s.width, float: s.float, places: PLACES })));

// Whatever opens the panel, such as a message sent from elsewhere, also shows the conversation where it shares the column.
const setDock = useDock.setState;
useDock.setState = ((partial: Partial<Dock> | ((s: Dock) => Partial<Dock>)) =>
  setDock(typeof partial === "object" && partial.open === true && !("column" in partial) ? { ...partial, column: "ai" } : partial)) as typeof useDock.setState;

/** Where the AI shares the column, the inspector shows in it. */
const sharedColumn = () => {
  const { open, mode } = useDock.getState();
  return open && shownMode(mode, window.innerWidth) === "inspector";
};

/** Ctrl+J: opens or closes the panel. Where the inspector shows in the column the AI shares, it shows the conversation instead. */
export function togglePanel() {
  if (!sharedColumn() || useDock.getState().column === "ai") return useDock.setState((s) => ({ open: !s.open, column: "ai" }));
  useDock.setState({ column: "ai" });
  requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-spot=ai-field] textarea")?.focus());
}

/** The widest a docked column can be in this window, or null when a column does not fit at all. `library`: beside the open library. */
export function dockMax(windowW: number, library = false): number | null {
  const room = windowW - EDITOR_MIN - (library || useDock.getState().libraryInline ? LIBRARY_ROOM : 0) - MARGIN;
  return room < DOCK_MIN ? null : Math.min(DOCK_MAX, room);
}

/** The widest the column gets now: it makes room for an open library that fits beside it. */
export const columnMax = (windowW: number, library = false) => (library ? dockMax(windowW, true) : null) ?? dockMax(windowW) ?? DOCK_MIN;

export const clampWidth = (w: number, windowW: number, library = false) => Math.round(Math.max(DOCK_MIN, Math.min(columnMax(windowW, library), w)));

/** Keeps a floating panel inside the window, at least its minimum size, with its header reachable. */
export function clampFloat(r: Rect, windowW = window.innerWidth, windowH = window.innerHeight): Rect {
  const w = Math.round(Math.max(FLOAT_MIN_W, Math.min(windowW - 2 * GAP, r.w)));
  const h = Math.round(Math.max(FLOAT_MIN_H, Math.min(windowH - 2 * GAP, r.h)));
  const x = Math.round(Math.max(GAP, Math.min(windowW - GAP - w, r.x)));
  const y = Math.round(Math.max(GAP, Math.min(windowH - GAP - h, r.y)));
  return { x, y, w, h };
}

export function useWindowSize() {
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  useEffect(() => {
    const onResize = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  return size;
}

/**
 * Where the panel shows in a window `windowW` wide. A column that no longer fits beside the editor shares the inspector's
 * column instead; the chosen place comes back once the window is wide enough. There it is as wide as the inspector.
 */
export const shownMode = (mode: DockMode, windowW: number): DockMode => ((mode === "left" || mode === "right") && dockMax(windowW) === null ? "inspector" : mode);

/** Shows the inspector: where the AI shares its column, the column switches to it. */
export function showInspector() {
  if (sharedColumn()) useDock.setState({ column: "inspector" });
}

export function useDockLayout() {
  const { open, mode, width, float, column, libraryInline } = useDock();
  const { w, h } = useWindowSize();
  const library = useEditor((s) => s.libraryOpen);
  const shown = shownMode(mode, w);
  const folded = open && shown !== "float" && !libraryInline;
  const fits = shown === "inspector" || dockMax(w, true) !== null;
  return {
    open,
    mode: shown,
    width: clampWidth(width, w, library),
    float: clampFloat(float, w, h),
    sideFits: dockMax(w) !== null,
    column,
    libraryInline,
    /** Docked, the AI takes the library's room: the library folds into its rail and opens from it. */
    folded,
    /** The library's pane has a place beside the rail; folded, it does while open where there is room, and else opens over the preview. */
    placed: !folded || (library && fits),
  };
}

export const DOCK_LABELS: Record<DockMode, string> = {
  right: "Dock right",
  left: "Dock left",
  inspector: "Share with the inspector",
  float: "Floating",
};

export const TOO_NARROW = "The window is too narrow for a column here. Make it wider, or share the inspector's column.";
