/** Skin tones of emoji. The phone app shares it, so it imports nothing of Tauri, the store or the DOM. */
import type { StickerItem } from "./types";

/** 0 is the yellow default; 1–5 light to dark, the order of `StickerItem.tones`. */
export type SkinTone = 0 | 1 | 2 | 3 | 4 | 5;

export const skinTone = (n: number) => (Number.isInteger(n) && n >= 0 && n <= 5 ? n : 0) as SkinTone;

/** Noto's own skin colours, so the swatch matches the emoji it picks. */
export const TONES: { name: string; color: string }[] = [
  { name: "Default", color: "#fcc21b" },
  { name: "Light", color: "#fadcbc" },
  { name: "Medium-light", color: "#e0bb95" },
  { name: "Medium", color: "#bf8f68" },
  { name: "Medium-dark", color: "#9b643d" },
  { name: "Dark", color: "#70534a" },
];

/** The key that `item` shows with the chosen skin tone. */
export const toned = (item: StickerItem, tone: SkinTone) => (tone && item.tones ? item.tones[tone - 1] : item.key);
