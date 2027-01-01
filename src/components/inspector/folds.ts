import { create } from "zustand";
import type { Fold } from "../ui";

export type FoldId = "crop" | "finish" | "curve" | "voiceEffect" | "equalizer" | "room";

/** Which sections of a clip's inspector are open, kept while another clip is selected. */
const useFolds = create<Partial<Record<FoldId, boolean>>>(() => ({}));

export function useFold(id: FoldId, summary: string, set: boolean): Fold {
  const open = useFolds((s) => !!s[id]);
  return { open, summary, set, onToggle: () => useFolds.setState({ [id]: !open }) };
}
