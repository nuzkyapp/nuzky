import { create } from "zustand";
import { placeCmds, readLayouts, refusal, type LayoutPart, type SavedLayout } from "./layoutParts";
import { findClip, useEditor } from "./store";
import type { Clip } from "./types";

export * from "./layoutParts";

const KEY = "nuzky.layouts";

function load(): SavedLayout[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return readLayouts(v);
  } catch {
    return [];
  }
}

/** The user's own layouts, kept on this computer for every project. */
export const useSavedLayouts = create<{ layouts: SavedLayout[] }>(() => ({ layouts: load() }));

useSavedLayouts.subscribe((s, prev) => {
  if (s.layouts !== prev.layouts) localStorage.setItem(KEY, JSON.stringify(s.layouts));
});

/** Saves `layout` at `at` in the list, by default last; returns why it was refused, or null. */
export function saveLayout(layout: SavedLayout, at?: number): string | null {
  const name = layout.name.trim();
  const refused = refusal(useSavedLayouts.getState().layouts, name, null);
  if (refused) return refused;
  const layouts = [...useSavedLayouts.getState().layouts];
  layouts.splice(at ?? layouts.length, 0, { ...layout, name });
  useSavedLayouts.setState({ layouts });
  return null;
}

export function renameLayout(from: string, to: string): string | null {
  const name = to.trim();
  const refused = refusal(useSavedLayouts.getState().layouts, name, from);
  if (refused) return refused;
  useSavedLayouts.setState((s) => ({ layouts: s.layouts.map((l) => (l.name === from ? { ...l, name } : l)) }));
  return null;
}

export function deleteLayout(name: string) {
  useSavedLayouts.setState((s) => ({ layouts: s.layouts.filter((l) => l.name !== name) }));
}

/** Puts the clips `ids`, as the project has them when the edit runs, in `parts`, as one undo step. */
export function placeIn(ids: string[], parts: LayoutPart[]) {
  void useEditor.getState().edit((project) => {
    const clips = ids.map((id) => findClip(project, id)?.clip);
    return clips.every((c): c is Clip => !!c) ? placeCmds(project, clips, parts) : null;
  });
}
