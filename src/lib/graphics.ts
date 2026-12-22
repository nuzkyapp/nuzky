import { parseNumber } from "./numbers";
import type { GraphicValue } from "./types";

/** The name a motion graphic's scene gives itself, as Nuzky shows it on the timeline and in the inspector. */
export function graphicName(scene: unknown) {
  const name = scene && typeof scene === "object" && "name" in scene ? scene.name : undefined;
  return typeof name === "string" && name.trim() ? name : "Graphic";
}

const ENGINE_SCENE_API = 3;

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

/**
 * The inputs of a graphic's scene that the user can change, in the order their nodes appear: a text node's input
 * takes a text, a number node's a number; a 3D text with a value takes a number. Each starts at the clip's value for it, else at what the scene says. None
 * for a scene from a newer Nuzky or one whose inputs cannot be read.
 */
export function graphicInputs(content: { scene: unknown; values?: Record<string, GraphicValue> }): GraphicInput[] {
  const { scene, values } = content;
  if (isNode(scene) && isNode(scene.fields)) return fieldInputs(scene.fields, values);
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

/** The words and numbers of colour fields, named by their beat and cell as the engine reads them (`input_mut` in `crates/engine/src/graphics/fields`). */
function fieldInputs(fields: Node, values?: Record<string, GraphicValue>): GraphicInput[] {
  const found: GraphicInput[] = [];
  const text = (name: string, value: unknown) => {
    const own = values?.[name];
    if (typeof value === "string") found.push({ name, kind: "text", value: typeof own === "string" ? own : value });
  };
  (Array.isArray(fields.beats) ? fields.beats : []).filter(isNode).forEach((beat, at) => {
    text(`title ${at + 1}`, beat.title);
    text(`note ${at + 1}`, beat.note);
    (Array.isArray(beat.cells) ? beat.cells : []).filter(isNode).forEach((cell, k) => {
      const name = `number ${at + 1}.${k + 1}`;
      const own = values?.[name];
      if (typeof cell.value === "number") {
        const decimals = typeof cell.decimals === "number" ? cell.decimals : (String(cell.value).split(".")[1] ?? "").length;
        found.push({ name, kind: "number", value: typeof own === "number" ? own : cell.value, decimals: Math.min(3, Math.max(0, decimals)) });
      }
      text(`text ${at + 1}.${k + 1}`, cell.text);
    });
  });
  return found;
}

/** Whether the graphic is the whole frame, with nothing to move: colour fields, of which the video is one. */
export const fillsFrame = (scene: unknown) => isNode(scene) && isNode(scene.fields);

/** The models that find the speaker for the graphic: with what they hold in a 3D scene, their outline before colour fields, none otherwise. */
export function personModels(scene: unknown): "person" | "background" | null {
  if (!isNode(scene)) return null;
  if (isNode(scene.fields)) return "background";
  const nodes: Node[] = [];
  if (isNode(scene.three) && Array.isArray(scene.three.objects)) for (const object of scene.three.objects) walk(object, nodes);
  return nodes.some((n) => n.type === "person") ? "person" : null;
}

/** The largest number the engine takes for an input. */
export const LARGEST_INPUT = 1e15 - 1;
const GROUPED_THOUSANDS = /^\s*-?\d{1,3}([,\s]\d{3})+\s*$/;

/** An input's name as its label: `jobTitle` and `job_title` read "Job title". */
export function inputLabel(name: string) {
  const words = name.replace(/[_-]+/g, " ").replace(/([a-z\d])([A-Z])(?=[a-z])/g, (_, end: string, start: string) => `${end} ${start.toLowerCase()}`);
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** The number typed for an input with `decimals`, NaN when it is none; in a whole number a comma groups thousands. */
export const readInput = (typed: string, decimals: number) => parseNumber(decimals === 0 && GROUPED_THOUSANDS.test(typed) ? typed.replace(/[,\s]/g, "") : typed);
