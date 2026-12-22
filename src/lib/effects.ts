import builtInDefs from "../../assets/effects/effects.json";
import type { Effect, EffectValue } from "./types";

/** A setting of an effect: a number, a toggle or a colour. */
export type EffectParam = { id: string; label: string } & (
  | { type: "number"; min: number; max: number; step: number; default: number; unit?: string }
  | { type: "toggle"; default: boolean }
  | { type: "color"; default: string }
);

/** A look drawn over a clip's picture, Nuzky's own or a plugin's; `error` says why it does not draw on this computer. */
export interface PluginEffect {
  plugin: string;
  pluginName: string;
  version: string;
  id: string;
  name: string;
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
