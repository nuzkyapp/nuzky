/** What a chroma key is and whether it takes anything out. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import type { ChromaKey, Clip } from "./types";

export type ScreenKey = Extract<ChromaKey, { type: "color" }>;

/** Where the values start; the engine fills them in the same way (`model::ChromaKey`). */
export const KEY_START = { strength: 0.5, softness: 0.5, spill: 0.5 };
/** A common green cloth, for a clip whose screen isn't found, until the user picks its colour. */
export const COMMON_GREEN = "#00b140";

export const KEY_AMOUNTS = [
  { key: "strength", label: "Strength", title: "More clears shadows and folds of the screen, less keeps clothes and hair near its color" },
  { key: "softness", label: "Softness", title: "How gradually the edge fades" },
  { key: "spill", label: "Remove tint", title: "Takes the screen's light off hair, skin and clothes. Less keeps clothes near the screen's color as they are." },
] as const;

export const keyOf = (clip: Clip): ScreenKey | null => (clip.content.type === "media" && clip.content.chromaKey?.type === "color" ? clip.content.chromaKey : null);

/** Whether a colour has a hue the key can take out, as `key::has_hue` decides. */
export function hasHue(color: string): boolean {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16) / 255);
  const y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return Math.hypot((b - y) / 1.8556, (r - y) / 1.5748) >= 0.04;
}

/** Whether a chroma key cuts the subject out of the clip, so its background needs no person's outline. */
export function isKeyed(clip: Clip): boolean {
  const key = keyOf(clip);
  return !!key && hasHue(key.color);
}
