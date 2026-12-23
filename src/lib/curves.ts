import { create } from "zustand";
import { CURVE_REACH, type Curve } from "./keyframes";
import { savedList } from "./savedList";
import type { Ease } from "./types";

export type SavedCurve = { name: string; curve: Curve };

const isCurve = (v: unknown): v is Curve =>
  Array.isArray(v) && v.length === 4 && v.every((n, i) => typeof n === "number" && (i % 2 === 0 ? n >= 0 && n <= 1 : n >= CURVE_REACH[0] && n <= CURVE_REACH[1]));

/** The curves in what an app kept, without any that cannot be read. */
const readCurves = (kept: unknown): SavedCurve[] => (Array.isArray(kept) ? kept.filter((c): c is SavedCurve => typeof c?.name === "string" && isCurve(c.curve)) : []);

export const savedCurves = savedList("nuzky.curves", "curve", readCurves);

/** The curve Copy took, for Paste between any two keyframes of any clip, also in another project. */
export const useCopiedCurve = create<{ ease: Ease | null }>(() => ({ ease: null }));
