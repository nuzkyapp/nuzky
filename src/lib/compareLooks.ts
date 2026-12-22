import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { putLook, useAgent } from "./agent";
import type { Look } from "./agentTeam";
import { api, errorText, plainError } from "./api";
import { COMPARING, useEditor } from "./store";

/**
 * Comparing the versions several agents made: the preview plays one of them in place of the project, and switching goes
 * on at the same moment, playing or not. The project stays as it is, and locked, until one is used or the comparison ends.
 */
interface LooksState {
  looks: Look[];
  /** A telling frame of each version, null for one that could not be drawn. */
  stills: Record<number, string | null>;
  using: boolean;
}

export const useLooks = create<LooksState>(() => ({ looks: [], stills: {}, using: false }));

const epoch = () => useEditor.getState().snap?.sessionEpoch;
const show = (version: number | null) => invoke<number>("agent_show_look", { version, expectedEpoch: epoch() });

/** Why the versions cannot be compared now, or null. */
export function compareBlocked(): string | null {
  if (useAgent.getState().status !== "idle") return "Wait for the answer, or stop it";
  if (useEditor.getState().comparing !== null) return "The versions are open under the preview";
  if (useEditor.getState().aiRun) return "Another agent is editing. Wait for it, or stop it in the top bar";
  return null;
}

export async function openLooks(looks: Look[], first = looks[0].version) {
  if (compareBlocked()) return;
  useLooks.setState({ looks, stills: {}, using: false });
  useEditor.getState().select([]);
  if (!(await showLook(first))) return;
  const asked = epoch();
  // One after another, as each starts a renderer.
  for (const { version } of looks) {
    if (epoch() !== asked || !useLooks.getState().looks.some((l) => l.version === version)) return;
    const still = await invoke<string>("agent_look_still", { version, expectedEpoch: asked }).catch((e) => (console.error("agent_look_still", e), null));
    useLooks.setState((s) => ({ stills: { ...s.stills, [version]: still } }));
  }
}

/** The latest version asked for, so an earlier answer does not take its place. */
let asked = 0;

export async function showLook(version: number): Promise<boolean> {
  const mine = ++asked;
  try {
    const durationUs = await show(version);
    if (mine === asked) useEditor.setState({ comparing: { version, durationUs } });
    return true;
  } catch (e) {
    useEditor.getState().toast({ kind: "error", text: `That version didn't open. ${plainError(errorText(e))}` });
    return false;
  }
}

/** Switches to the version `by` places away, at the same moment. */
export function stepLook(by: number) {
  const { looks } = useLooks.getState();
  const at = looks.findIndex((l) => l.version === useEditor.getState().comparing?.version);
  const next = looks[Math.max(0, Math.min(looks.length - 1, at + by))];
  if (next && next !== looks[at]) void showLook(next.version);
}

/** Back to the project as it is. */
export function closeLooks() {
  if (useEditor.getState().comparing === null) return;
  asked++;
  if (useEditor.getState().playing) void api.pause();
  useEditor.setState((s) => ({ comparing: null, toasts: s.toasts.filter((t) => t.text !== COMPARING) }));
  useLooks.setState({ looks: [], stills: {}, using: false });
  void show(null).catch((e) => console.error("agent_show_look", e));
}

export async function takeLook() {
  const { looks, using } = useLooks.getState();
  const look = looks.find((l) => l.version === useEditor.getState().comparing?.version);
  if (!look || using) return;
  useLooks.setState({ using: true });
  if (await putLook(look)) closeLooks();
  else useLooks.setState({ using: false });
}

// Another project, the projects or an agent at work show the project again.
useEditor.subscribe((s, prev) => {
  if (s.comparing === null) return;
  if (s.snap?.sessionEpoch !== prev.snap?.sessionEpoch) useEditor.setState({ comparing: null });
  else if (s.view === "home" || (s.aiRun && !useLooks.getState().using)) closeLooks();
});
