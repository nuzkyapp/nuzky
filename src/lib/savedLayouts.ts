import { placeCmds, readLayouts, type LayoutPart } from "./layoutParts";
import { savedList } from "./savedList";
import { findClip, useEditor } from "./store";
import type { Clip } from "./types";

export * from "./layoutParts";

export const savedLayouts = savedList("nuzky.layouts", "layout", readLayouts);

/** Puts the clips `ids`, as the project has them when the edit runs, in `parts`, as one undo step. */
export function placeIn(ids: string[], parts: LayoutPart[]) {
  void useEditor.getState().edit((project) => {
    const clips = ids.map((id) => findClip(project, id)?.clip);
    return clips.every((c): c is Clip => !!c) ? placeCmds(project, clips, parts) : null;
  });
}
