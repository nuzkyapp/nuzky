import type { Clip, Stabilize } from "./types";

// The phone app shares it, so this imports nothing of Tauri, the store or the DOM.

/** What Smooth starts at when Stabilization is turned on, right for most handheld footage. */
export const STABILIZE_STRENGTH = 0.5;

export const stabilizeOf = (clip: Clip): Stabilize => (clip.content.type === "media" ? (clip.content.stabilize ?? { type: "none" }) : { type: "none" });
