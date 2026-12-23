import type { Shown, Snapshot, TimelineInfo } from "./types";

/** Where the user was on a timeline: the playhead, the zoom and how far it was scrolled. */
export interface TimelineView {
  timeUs: number;
  zoom: number;
  left: number;
  top: number;
}

const KEY = "nuzky.timelineViews";
/** Projects whose views are kept, and views of one project, the ones left longest ago going first. */
const MAX_PROJECTS = 30;
const MAX_VIEWS = 100;

type Kept = Record<string, Record<string, TimelineView>>;

function kept(): Kept {
  try {
    return (JSON.parse(localStorage.getItem(KEY) ?? "{}") as Kept | null) ?? {};
  } catch {
    return {};
  }
}

export const openTimelineOf = (snap: Snapshot | null | undefined): TimelineInfo | undefined => snap?.timelines.find((t) => t.open);

/** Whether both show the same timeline of the same project, so one can be told from the other by what changed on it. */
export const sameTimeline = (a: Snapshot | null | undefined, b: Snapshot | null | undefined) =>
  a?.sessionEpoch === b?.sessionEpoch && openTimelineOf(a)?.id === openTimelineOf(b)?.id;

/** How far the lanes are scrolled now; the Timeline keeps it up to date. */
export const scrolled = { left: 0, top: 0 };

/** Keeps where the user was on the timeline `snap` shows, for when they come back to it. */
export function leaveTimeline(snap: Snapshot, view: Omit<TimelineView, "left" | "top">) {
  const id = openTimelineOf(snap)?.id;
  if (!id) return;
  const { [snap.path]: views, ...others } = kept();
  const projects = Object.entries(others).slice(-(MAX_PROJECTS - 1));
  // Also of a timeline deleted meanwhile, which undo can bring back.
  const there = Object.entries(views ?? {}).filter(([known]) => known !== id).slice(-(MAX_VIEWS - 1));
  localStorage.setItem(KEY, JSON.stringify({ ...Object.fromEntries(projects), [snap.path]: { ...Object.fromEntries(there), [id]: { ...view, ...scrolled } } }));
}

/** Where the user was on the timeline `id` of the project at `path`; its start when they were not there yet. */
export const viewOf = (path: string, id: string): TimelineView | null => kept()[path]?.[id] ?? null;

const named = (names: string[]) => {
  const quoted = names.map((n) => `“${n}”`);
  return quoted.length > 1 ? `${quoted.slice(0, -1).join(", ")} and ${quoted[quoted.length - 1]}` : quoted[0];
};

/** What an undo, a redo or a restored version did to timelines the user was not looking at; null when to none. */
export function shownText(shown: Shown | null | undefined): string | null {
  if (!shown) return null;
  const parts = [
    shown.opened && `That was on ${named([shown.opened])}, so it's open now.`,
    shown.also.length > 0 && `It also changed ${named(shown.also)}.`,
    shown.gone.length > 0 && `It removed ${named(shown.gone)}.`,
  ].filter(Boolean);
  return parts.length ? parts.join(" ") : null;
}
