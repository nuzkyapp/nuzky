import { create } from "zustand";
import { api, errorText, plainError } from "./api";
import { useFollow } from "./follow";
import { usePreview } from "./preview";
import { useReframe } from "./reframe";
import { aiLocked, currentEpoch, editClips, findClip, useEditor, whenIdle } from "./store";
import type { ChromaKey, Clip } from "./types";

export type ScreenKey = Extract<ChromaKey, { type: "color" }>;

/** Where the values start; the engine fills them in the same way (`model::ChromaKey`). */
const START = { strength: 0.5, softness: 0.5, spill: 0.5 };
/** A common green cloth, for a clip whose screen isn't found, until the user picks its colour. */
const COMMON_GREEN = "#00b140";

interface KeyState {
  /** Clips whose screen colour is being looked for. */
  finding: string[];
  /** Clips where no screen was found and no colour was picked since. */
  notFound: string[];
  /** The clip shown with its screen while its colour is picked for `ids`; `said` is why the last point gave none. */
  picking: { clipId: string; ids: string[]; said: string | null } | null;
}

export const useKey = create<KeyState>(() => ({ finding: [], notFound: [], picking: null }));

useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap?.sessionEpoch !== prev.snap.sessionEpoch) useKey.setState({ finding: [], notFound: [], picking: null });
});

// The preview shows one thing to pick at a time.
useFollow.subscribe((s) => {
  if (s.picking) stopPickingScreen();
});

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

const without = (all: string[], ids: string[]) => all.filter((id) => !ids.includes(id));

/** Changes the key of the clips that have one, or with a colour also of those that don't, as one undo step. */
export function setKey(ids: string[], change: Partial<Omit<ScreenKey, "type">>, coalesce?: string) {
  if (change.color) useKey.setState((s) => ({ notFound: without(s.notFound, ids) }));
  return editClips(
    ids,
    (clip) => {
      const now = keyOf(clip);
      const color = change.color ?? now?.color;
      if (clip.content.type !== "media" || !color) return null;
      return { type: "updateClip", clipId: clip.id, chromaKey: { type: "color", ...START, ...now, ...change, color } };
    },
    coalesce,
  );
}

export function turnOff(ids: string[]) {
  stopPickingScreen();
  useKey.setState((s) => ({ finding: without(s.finding, ids), notFound: without(s.notFound, ids) }));
  return editClips(ids, (clip) => (keyOf(clip) ? { type: "updateClip", clipId: clip.id, chromaKey: { type: "none" } } : null));
}

/** Finds the screen of each clip without a key and takes it out, as one undo step. A key already set stays as it is. */
export async function turnOn(clips: Clip[]) {
  if (aiLocked()) return;
  const ids = clips.filter((clip) => !keyOf(clip)).map((clip) => clip.id);
  useKey.setState((s) => ({ finding: [...without(s.finding, ids), ...ids] }));
  // Edits made just before, such as a trim, are part of what is looked at.
  await whenIdle();
  const epoch = currentEpoch();
  // Turning it off again, or another project, ends the look.
  const current = () => epoch === currentEpoch() && ids.every((id) => useKey.getState().finding.includes(id));
  try {
    const colors = await api.findScreens(ids, epoch);
    if (!current() || aiLocked()) return;
    const found = new Map(ids.map((id, i) => [id, colors[i]]));
    useKey.setState((s) => ({ notFound: [...without(s.notFound, ids), ...ids.filter((id) => !found.get(id))] }));
    await editClips(ids, (clip) =>
      clip.content.type === "media" ? { type: "updateClip", clipId: clip.id, chromaKey: { type: "color", ...START, color: found.get(clip.id) ?? COMMON_GREEN } } : null,
    );
  } catch (e) {
    if (current()) useEditor.getState().toast({ kind: "error", text: `The screen's color could not be found: ${plainError(errorText(e))}` });
  } finally {
    useKey.setState((s) => ({ finding: without(s.finding, ids) }));
  }
}

/** Shows the clip under the playhead, else the first of `ids`, with its screen in the preview, to pick the colour from. */
export function startPickingScreen(ids: string[]) {
  if (aiLocked()) return;
  const open = () => {
    const { snap, timeUs, seek } = useEditor.getState();
    const clips = ids.flatMap((id) => (snap && findClip(snap.project, id)?.clip) || []);
    const over = (clip: Clip) => timeUs >= clip.startUs && timeUs < clip.startUs + clip.durationUs;
    const clip = clips.find(over) ?? clips[0];
    if (!clip) return;
    if (!over(clip)) seek(clip.startUs);
    useFollow.setState({ picking: null, done: null });
    useReframe.setState({ done: null });
    usePreview.setState({ compare: null });
    useKey.setState({ picking: { clipId: clip.id, ids, said: null } });
  };
  if (!useEditor.getState().playing) return open();
  const paused = useEditor.subscribe((s) => {
    if (s.playing) return;
    paused();
    open();
  });
  useEditor.getState().togglePlay();
}

export function stopPickingScreen() {
  if (useKey.getState().picking) useKey.setState({ picking: null });
}

/** Takes the clip's colour at `at`, a point of its whole upright picture, and ends picking; a grey point says why not. */
export async function pickScreen(at: [number, number]) {
  const { picking } = useKey.getState();
  if (!picking || aiLocked()) return;
  const say = (said: string) => useKey.setState((s) => (s.picking === picking ? { picking: { ...picking, said } } : s));
  if (at.some((v) => v < 0 || v > 1)) return say("Click inside the clip");
  const epoch = currentEpoch();
  try {
    const color = await api.pickScreenColor(picking.clipId, useEditor.getState().timeUs, at, epoch);
    if (useKey.getState().picking !== picking || epoch !== currentEpoch()) return;
    if (!hasHue(color)) return say("That is gray. Click the green or blue screen");
    stopPickingScreen();
    document.querySelector<HTMLElement>("[data-pick-screen]")?.focus();
    void setKey(picking.ids, { color });
  } catch (e) {
    say(plainError(errorText(e)));
  }
}
