import builtInDefs from "../../assets/effects/effects.json";
import { NO_ADJUST, sameAdjust } from "./presets";
import { projectDuration } from "./project";
import type { Clip, EditCmd, Effect, EffectValue, Project } from "./types";

/** A setting of an effect: a number, a toggle or a colour. */
export type EffectParam = { id: string; label: string } & (
  | { type: "number"; min: number; max: number; step: number; default: number; unit?: string }
  | { type: "toggle"; default: boolean }
  | { type: "color"; default: string }
);

/** A look drawn over a clip's picture, Nuzky's own or a plugin's; `error` says why it does not draw on this computer. */
export type EffectKind = "effect" | "color" | "transition";

export interface PluginEffect {
  plugin: string;
  pluginName: string;
  version: string;
  id: string;
  name: string;
  /** `color` sees only its own pixel, so Filters lists it; `transition` goes on a cut. */
  kind: EffectKind;
  params: EffectParam[];
  error: string | null;
}

/** As `plugin_effects::BUILT_IN` in the engine: the plugin id of the effects built into Nuzky. */
export const BUILT_IN_PLUGIN = "nuzky";

/** The effects built into Nuzky (`assets/effects`), which every computer draws. */
export const BUILT_IN_EFFECTS: PluginEffect[] = (builtInDefs as { id: string; name: string; params: EffectParam[] }[]).map((e) => ({
  plugin: BUILT_IN_PLUGIN,
  pluginName: "Nuzky",
  version: "1",
  id: e.id,
  name: e.name,
  kind: "effect",
  params: e.params,
  error: null,
}));

/** As `MAX_CLIP_EFFECTS` in the engine. */
export const MAX_EFFECTS = 4;
export const EFFECTS_FULL = `A clip has at most ${MAX_EFFECTS} effects`;

export const sameEffect = (a: { plugin: string; effect: string }, b: PluginEffect) => a.plugin === b.plugin && a.effect === b.id;

/** The effect as it goes on a clip, `params` over its defaults. */
export const effectOf = (e: PluginEffect, params: Effect["params"] = {}): Effect => ({
  plugin: e.plugin,
  effect: e.id,
  name: e.name,
  version: e.version,
  params: { ...Object.fromEntries(e.params.map((p) => [p.id, p.default])), ...params },
});

/** The setting as the engine draws it: the clip's value within the effect's bounds, else the default. */
export function shownParam(param: EffectParam, effect: Effect): EffectValue {
  const v = effect.params[param.id];
  if (param.type === "number") return typeof v === "number" ? Math.min(param.max, Math.max(param.min, v)) : param.default;
  return typeof v === typeof param.default ? v : param.default;
}

/** The effects with the setting `id` of the one at `index` changed. */
export const withParam = (effects: Effect[], index: number, id: string, value: EffectValue): Effect[] => effects.map((e, i) => (i === index ? { ...e, params: { ...e.params, [id]: value } } : e));

/** Effects that hit at the start of their clip and die away over it, which a whole clip only stretches. */
const MOMENTS: string[] = ["flash", "punch", "light-leak"];

const builtIn = (id: string) => BUILT_IN_EFFECTS.find((e) => e.id === id)!;

/** Effects for one moment: those above, and looks that fade out over it. */
export const HITS: Effect[] = [
  effectOf(builtIn("flash")),
  effectOf(builtIn("punch"), { amount: 1 }),
  effectOf(builtIn("light-leak")),
  effectOf(builtIn("shake"), { amount: 1, fade: true }),
  effectOf(builtIn("glitch"), { amount: 1, fade: true }),
  effectOf(builtIn("zoom-blur"), { amount: 0.8, fade: true }),
];

/** The looks short videos use most come first; one the list does not name yet comes last. */
const ORDER = ["vhs", "glow", "old-film", "rgb-split", "focus", "grain", "mirror", "halftone", "fisheye", "glitch", "shake", "pixelate", "blur", "zoom-blur"];
const rank = (e: PluginEffect) => (ORDER.indexOf(e.id) + ORDER.length + 1) % (ORDER.length + 1);
export const LOOKS = BUILT_IN_EFFECTS.filter((e) => !MOMENTS.includes(e.id)).sort((a, b) => rank(a) - rank(b));

/** What an adjustment layer is called: its effects when they are all it does, as a hit is, else Adjustment. */
export function adjustmentName({ content: c, effects }: Clip): string {
  const only = c.type === "adjustment" && !!effects?.length && sameAdjust(c.adjust, NO_ADJUST) && c.lut?.type !== "file";
  return only ? effects.map((e) => e.name).join(", ") : "Adjustment";
}

/** How long a hit added from the Effects tab lasts. */
const HIT_US = 500_000;

/** The edit that puts `effect` on the whole picture for a moment from `timeUs`, never past the end of the video. */
export function hitEdit(project: Project, effect: Effect, timeUs: number): Extract<EditCmd, { type: "addAdjustment" }> {
  const end = projectDuration(project);
  const startUs = Math.round(Math.max(0, Math.min(timeUs, end - HIT_US)));
  return { type: "addAdjustment", startUs, durationUs: Math.min(HIT_US, end), adjust: null, effects: [effect] };
}
