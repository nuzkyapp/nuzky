import { parseNumber } from "./numbers";
import type { GraphicValue } from "./types";

/** The name a motion graphic's scene gives itself, as Nuzky shows it on the timeline and in the inspector. */
export function graphicName(scene: unknown) {
  const name = scene && typeof scene === "object" && "name" in scene ? scene.name : undefined;
  return typeof name === "string" && name.trim() ? name : "Graphic";
}

const ENGINE_SCENE_API = 2;

export type GraphicInput = { name: string; kind: "text"; value: string } | { name: string; kind: "number"; value: number; decimals: number };

type Node = Record<string, unknown>;
const isNode = (v: unknown): v is Node => !!v && typeof v === "object" && !Array.isArray(v);

function walk(node: unknown, out: Node[]) {
  if (!isNode(node)) return;
  out.push(node);
  if (Array.isArray(node.children)) for (const child of node.children) walk(child, out);
}

function shownText(node: Node) {
  if (Array.isArray(node.spans)) return node.spans.map((s) => (typeof s === "string" ? s : isNode(s) && typeof s.text === "string" ? s.text : "")).join("");
  return typeof node.text === "string" ? node.text : "";
}

function finalNumber(node: Node) {
  const v = node.value;
  if (typeof v === "number") return v;
  if (typeof v === "string") return Number(v);
  const last = Array.isArray(v) ? v[v.length - 1] : undefined;
  return isNode(last) && typeof last.value === "number" ? last.value : 0;
}

/** The looks a graphic Nuzky designed can take, as the engine names them. */
export const GRAPHIC_LOOKS = [
  { id: "studio", label: "Studio" },
  { id: "clean", label: "Clean" },
] as const;

export type GraphicDesign = { look: string; color: string; accent: string };

/** The look and colours of a graphic Nuzky designed, or null for one an agent wrote as a scene of its own. */
export function graphicDesign({ scene }: { scene: unknown }): GraphicDesign | null {
  if (!isNode(scene) || !isNode(scene.kit)) return null;
  const { look, color, accent } = scene.kit;
  if (typeof look !== "string" || typeof color !== "string") return null;
  const drawn = isNode(scene.theme) && typeof scene.theme.accent === "string" ? scene.theme.accent : color;
  return { look, color, accent: typeof accent === "string" ? accent : drawn };
}

/**
 * The inputs of a graphic's scene that the user can change, in the order their nodes appear: a text node's input
 * takes a text, a number node's a number; a 3D text with a value takes a number. Each starts at the clip's value for it, else at what the scene says. None
 * for a scene from a newer Nuzky or one whose inputs cannot be read.
 */
export function graphicInputs(content: { scene: unknown; values?: Record<string, GraphicValue> }): GraphicInput[] {
  const { scene, values } = content;
  if (!isNode(scene) || !isNode(scene.inputs)) return [];
  if (scene.api != null && (typeof scene.api !== "number" || scene.api > ENGINE_SCENE_API)) return [];
  const nodes: Node[] = [];
  if (isNode(scene.three) && Array.isArray(scene.three.objects)) for (const object of scene.three.objects) walk(object, nodes);
  const flat = nodes.length;
  walk(scene.root, nodes);
  const found: { at: number; input: GraphicInput }[] = [];
  for (const [name, id] of Object.entries(scene.inputs)) {
    if (typeof id !== "string") return [];
    const at = nodes.findIndex((n) => n.id === id);
    const node = nodes[at];
    const own = values?.[name];
    const counts = node?.type === "number" || (at < flat && node?.type === "text" && node.value != null);
    if (node?.type === "text" && !counts) found.push({ at, input: { name, kind: "text", value: typeof own === "string" ? own : shownText(node) } });
    else if (node && counts && Number.isFinite(finalNumber(node)))
      found.push({ at, input: { name, kind: "number", value: typeof own === "number" ? own : finalNumber(node), decimals: typeof node.decimals === "number" ? Math.min(6, Math.max(0, node.decimals)) : 0 } });
  }
  return found.sort((a, b) => a.at - b.at).map((f) => f.input);
}

/** Whether the graphic's 3D part puts the person of the footage in its scene. */
export function holdsPerson(scene: unknown) {
  const nodes: Node[] = [];
  if (isNode(scene) && isNode(scene.three) && Array.isArray(scene.three.objects)) for (const object of scene.three.objects) walk(object, nodes);
  return nodes.some((n) => n.type === "person");
}

/** The largest number the engine takes for an input. */
export const LARGEST_INPUT = 1e15 - 1;
const GROUPED_THOUSANDS = /^\s*-?\d{1,3}([,\s]\d{3})+\s*$/;

/** An input's name as its label: `jobTitle` and `job_title` read "Job title", `item2` reads "Item 2". */
export function inputLabel(name: string) {
  const words = name.replace(/([a-z])(\d+)$/, "$1 $2").replace(/[_-]+/g, " ").replace(/([a-z\d])([A-Z])(?=[a-z])/g, (_, end: string, start: string) => `${end} ${start.toLowerCase()}`);
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** The number typed for an input with `decimals`, NaN when it is none; in a whole number a comma groups thousands. */
export const readInput = (typed: string, decimals: number) => parseNumber(decimals === 0 && GROUPED_THOUSANDS.test(typed) ? typed.replace(/[,\s]/g, "") : typed);
