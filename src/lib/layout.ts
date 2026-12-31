import { useSyncExternalStore } from "react";
import { create } from "zustand";
import { MAC } from "./system";

/** The editor's resizable panes: the library and inspector widths and the timeline height. */
export type Pane = "library" | "inspector" | "timeline";

const KEYS: Record<Pane, string> = { library: "nuzky.libraryWidth", inspector: "nuzky.inspectorWidth", timeline: "nuzky.timelineHeight" };
export const PANE_MIN: Record<Pane, number> = { library: 280, inspector: 300, timeline: 160 };
/** The share of the window the library and the timeline take until someone resizes them, close to CapCut's. */
const SHARE: Record<"library" | "timeline", number> = { library: 0.22, timeline: 0.38 };
/** The most the timeline takes in a short window: three tracks whole. */
const SHORT_TIMELINE_SHARE = 0.41;
/** From this height up the timeline starts at its share of the window, however few tracks it has. */
const ROOMY_H = 900;
const INSPECTOR_DEFAULT = 324;
/** The library's rail of icons at the editor's left edge, always shown. */
export const RAIL = 64;
/** The timeline's default height never goes under this, so a small window still shows two tracks whole. */
const TIMELINE_DEFAULT_MIN = 200;
/** The row of timeline tabs, once a project has two. */
const TABS_H = 32;
/** The narrowest preview whose transport still shows the current time in full; it keeps 300 px of height. */
export const PREVIEW_MIN = 340;
const PREVIEW_MIN_H = 300;
/** A window this high or lower gives the video and the panels what the timeline, the top bar and the footers can spare. */
export const SHORT_H = 720;
const shortWindow = matchMedia(`(max-height: ${SHORT_H}px)`);
const onShortWindow = (changed: () => void) => {
  shortWindow.addEventListener("change", changed);
  return () => shortWindow.removeEventListener("change", changed);
};
export const useShortWindow = () => useSyncExternalStore(onShortWindow, () => shortWindow.matches);
/** From this height down, ten readable items of the rail do not fit above the timeline, so the rail runs beside it too. */
export const RAIL_WHOLE_H = 820;
/** How far a window `h` high is from a short one (0) to one `to` high (1), so sizes between them change with the window and never jump. */
const between = (h: number, to: number) => Math.max(0, Math.min(1, (h - SHORT_H) / (to - SHORT_H)));
/** The top bar's height in a window `h` high. On macOS the window's own buttons sit in it at a fixed place, so it keeps its height. */
export const topBar = (h: number) => (MAC ? 60 : 48 + Math.round(12 * between(h, RAIL_WHOLE_H)));
export const GAP = 6;
export const MARGIN = 8;
/** The track headers at the timeline's left edge. */
export const HEADER_COL = 146;
export const TOP_CAPSULE = "h-[34px] shadow-[inset_0_1px_0_rgb(255_255_255/.05),inset_0_0_0_1px_rgb(255_255_255/.09)] contrast-more:shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)]";
export const TRANSPORT = "bar grid h-11 w-full max-w-[744px] grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center rounded-full shadow-[inset_0_1px_0_rgb(255_255_255/.05),inset_0_0_0_1px_rgb(255_255_255/.06)] contrast-more:shadow-[inset_0_0_0_1px_rgb(255_255_255/.35)]";
export const TRANSPORT_FG = "not-aria-pressed:not-aria-disabled:text-fg";
export const TRANSPORT_ICON = `h-9 w-9 ${TRANSPORT_FG}`;
export const TOP_ICON = "h-[34px] w-[34px] text-muted! hover:text-fg! aria-disabled:hover:text-muted!";
/** How much of the preview a library opened over it leaves in view. */
const PREVIEW_PEEK = 80;
const FOLDED_LIBRARY = 372;

const load = (pane: Pane) => {
  const v = Number(localStorage.getItem(KEYS[pane]));
  return v > 0 ? v : null;
};

/** What the user dragged each pane to; null follows the window. */
export const usePanes = create<Record<Pane, number | null>>(() => ({ library: load("library"), inspector: load("inspector"), timeline: load("timeline") }));

/** The timeline's height in a window `h` high until someone resizes it. `rows`: the height that shows its tracks. */
function timelineDefault(h: number, tabs: boolean, rows: number) {
  if (rows === Infinity) return Math.max(TIMELINE_DEFAULT_MIN + (tabs ? TABS_H : 0), Math.round(h * SHARE.timeline));
  const roomy = between(h, ROOMY_H);
  const most = h * (SHORT_TIMELINE_SHARE + (SHARE.timeline - SHORT_TIMELINE_SHARE) * roomy);
  const needed = Math.min(most, rows);
  return Math.round(needed + (most - needed) * roomy);
}

/** Remembers a size, or with null goes back to following the window. */
export function setPane(pane: Pane, size: number | null) {
  if (size === null) localStorage.removeItem(KEYS[pane]);
  else localStorage.setItem(KEYS[pane], String(size));
  usePanes.setState({ [pane]: size });
}

/**
 * The sizes the panes get in an editor `editorW` wide (the window less a docked AI column) and a
 * window `h` high, and the most each may take now. When the preview would get under 340 px, the
 * inspector gives up space first, then the library; each gets its size back when there is room.
 * `folded`: the library has no place beside the rail but opens over the preview, so `library` is the width
 * it opens at there and the inspector alone shares the room with the preview. `docked`: an AI column sits beside the
 * editor, so a gap rather than the window's margin separates them. `rows`: the height that shows every track of the
 * open timeline; the lower the window, the less over that the timeline starts at, so the video gets the rest.
 */
export function paneLayout(saved: Record<Pane, number | null>, editorW: number, h: number, folded = false, docked = false, tabs = false, rows = Infinity) {
  const room = editorW - RAIL - MARGIN - (docked ? GAP : MARGIN) - (folded ? 2 : 3) * GAP - PREVIEW_MIN;
  const wanted = (pane: "library" | "inspector") => Math.max(PANE_MIN[pane], saved[pane] ?? (pane === "library" ? Math.round(editorW * SHARE.library) : INSPECTOR_DEFAULT));
  const timelineMax = Math.max(PANE_MIN.timeline, h - topBar(h) - PREVIEW_MIN_H - GAP - MARGIN);
  const timeline = Math.min(timelineMax, Math.max(PANE_MIN.timeline, saved.timeline ?? timelineDefault(h, tabs, rows)));
  if (folded) {
    const inspector = Math.max(PANE_MIN.inspector, Math.min(wanted("inspector"), room));
    const over = Math.max(PANE_MIN.library, room - inspector + PREVIEW_MIN - PREVIEW_PEEK);
    return { library: Math.min(Math.max(PANE_MIN.library, saved.library ?? FOLDED_LIBRARY), over), inspector, timeline, max: { library: over, inspector: Math.max(PANE_MIN.inspector, room), timeline: timelineMax } };
  }
  const inspector = Math.max(PANE_MIN.inspector, Math.min(wanted("inspector"), room - wanted("library")));
  const library = Math.max(PANE_MIN.library, Math.min(wanted("library"), room - inspector));
  return {
    library,
    inspector,
    timeline,
    max: { library: Math.max(PANE_MIN.library, room - inspector), inspector: Math.max(PANE_MIN.inspector, room - library), timeline: timelineMax },
  };
}
