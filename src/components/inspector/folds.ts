import { create } from "zustand";
import type { Fold } from "../ui";

export type FoldId = "transform" | "shape" | "stabilize" | "enhance" | "crop" | "mask" | "background" | "object" | "key" | "eyes" | "motion" | "animation" | "finish" | "curve" | "voiceEffect" | "equalizer" | "room";

/** Which sections of a clip's inspector are open, kept while another clip is selected. Transform starts open. */
const useFolds = create<Record<FoldId, boolean>>(() => ({ transform: true, stabilize: false, enhance: false, shape: false, crop: false, mask: false, background: false, object: false, key: false, eyes: false, motion: false, animation: false, finish: false, curve: false, voiceEffect: false, equalizer: false, room: false }));

/** Opens a section, as a command that leads to it does. */
export const openFold = (id: FoldId) => useFolds.setState({ [id]: true });

export function useFold(id: FoldId, summary: string, set: boolean): Fold {
  const open = useFolds((s) => s[id]);
  return { open, summary, set, onToggle: () => useFolds.setState({ [id]: !open }) };
}

/** "Rounded, cropped" from ["rounded", "cropped"]; "None" when nothing is set. */
export const summaryOf = (parts: string[]) => (parts.length === 0 ? "None" : parts.join(", ").replace(/^./, (c) => c.toUpperCase()));
