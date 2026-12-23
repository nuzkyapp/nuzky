import { useEffect } from "react";
import { create } from "zustand";
import { stopPickingScreen, useKey } from "./chromaKey";
import { stopPicking, useFollow } from "./follow";
import type { Pt } from "./hit";
import { masksOf, transformAtPlayhead } from "./keyframes";
import { addMask, drawnMask, maskShape, newMask, redrawMask } from "./mask";
import { stopMarking, useObject } from "./object";
import { usePreview } from "./preview";
import { useReframe } from "./reframe";
import { aiLocked, editClip, findClip, useEditor } from "./store";
import type { Asset, MaskKind } from "./types";

interface Drawing {
  clipId: string;
  /** The mask whose shape it replaces; null draws another one. */
  index: number | null;
  /** Where the points are, in shares of the clip's upright picture. */
  points: Pt[];
}

interface MaskUi {
  /** The mask whose settings show, kept while its clip is selected. */
  chosen: { clipId: string; index: number } | null;
  /** The clip whose Mask section is open, which hands the preview's handles to its chosen mask. */
  open: string | null;
  /** Esc gave the handles back to the clip. */
  released: boolean;
  drawing: Drawing | null;
}

export const useMaskUi = create<MaskUi>(() => ({ chosen: null, open: null, released: false, drawing: null }));

useEditor.subscribe((s, prev) => {
  if (prev.snap && s.snap?.sessionEpoch !== prev.snap.sessionEpoch) useMaskUi.setState({ chosen: null, released: false, drawing: null });
});
useFollow.subscribe((s) => void (s.picking && stopDrawing()));
useKey.subscribe((s) => void (s.picking && stopDrawing()));
useObject.subscribe((s) => void (s.marking && stopDrawing()));

const chosenIn = (s: MaskUi, clipId: string, count: number) => Math.min(s.chosen?.clipId === clipId ? s.chosen.index : 0, count - 1);

/** Which of the clip's `count` masks is chosen: the first until another one is; -1 without any. */
export const useChosenMask = (clipId: string, count: number) => useMaskUi((s) => chosenIn(s, clipId, count));

/** The mask the preview's handles change, or -1 while they are the clip's. */
export const useHeldMask = (clipId: string | null, count: number) => useMaskUi((s) => (clipId && s.open === clipId && !s.released ? chosenIn(s, clipId, count) : -1));

export const chooseMask = (clipId: string, index: number) => useMaskUi.setState({ chosen: { clipId, index }, released: false, drawing: null });
export const releaseMask = () => useMaskUi.setState({ released: true });

/** Hands the preview's handles to the clip's masks while its section is open. */
export function useMaskSection(clipId: string, open: boolean) {
  useEffect(() => {
    if (!open) return;
    useMaskUi.setState({ open: clipId, released: false });
    return () => useMaskUi.setState({ open: null });
  }, [clipId, open]);
}

/** Adds a mask of this shape and chooses it; a drawn one opens the pen. */
export function addShape(clipId: string, kind: MaskKind, asset: Asset) {
  if (kind === "path") return startDrawing(clipId, null);
  stopDrawing();
  const count = masksNow(clipId).length;
  void editClip(clipId, (c) => addMask(c, newMask(kind, asset)));
  chooseMask(clipId, count);
}

/** Gives the mask another shape; drawing one opens the pen, and the mask stays as it is until that is done. */
export function changeShape(clipId: string, index: number, kind: MaskKind) {
  if (kind === "path") return startDrawing(clipId, index);
  stopDrawing();
  void editClip(clipId, (c) => maskShape(c, index, kind));
  chooseMask(clipId, index);
}

/** The clip's masks at the playhead, whose indices the section and the preview go by. */
function masksNow(clipId: string) {
  const { snap, timeUs } = useEditor.getState();
  const clip = snap && findClip(snap.project, clipId)?.clip;
  return clip ? masksOf(transformAtPlayhead(clip, timeUs)) : [];
}

/** Opens the pen over the clip at the playhead, or at its start. A playing video pauses first. */
function startDrawing(clipId: string, index: number | null) {
  if (aiLocked()) return;
  const open = () => {
    const { snap, timeUs, seek } = useEditor.getState();
    const clip = snap && findClip(snap.project, clipId)?.clip;
    if (!clip) return;
    if (timeUs < clip.startUs || timeUs >= clip.startUs + clip.durationUs) seek(clip.startUs);
    stopPicking();
    stopPickingScreen();
    stopMarking();
    useFollow.setState({ done: null });
    useReframe.setState({ done: null });
    usePreview.setState({ compare: null });
    useMaskUi.setState({ drawing: { clipId, index, points: [] } });
  };
  if (!useEditor.getState().playing) return open();
  const paused = useEditor.subscribe((s) => {
    if (s.playing) return;
    paused();
    open();
  });
  useEditor.getState().togglePlay();
}

export function stopDrawing() {
  if (useMaskUi.getState().drawing) useMaskUi.setState({ drawing: null });
}

const redraw = (change: (points: Pt[]) => Pt[]) => useMaskUi.setState((s) => (s.drawing ? { drawing: { ...s.drawing, points: change(s.drawing.points) } } : s));

export const undoPoint = () => redraw((points) => points.slice(0, -1));

export const addPoint = (point: Pt, most: number) => redraw((points) => (points.length < most ? [...points, point] : points));

export function whyNotDrawn({ points }: Drawing) {
  if (points.length < 3) return "A shape needs at least 3 points";
  return drawnMask(points) ? null : "These points are on one line or too far from the clip";
}

export function finishDrawing() {
  const { drawing } = useMaskUi.getState();
  const mask = drawing && drawnMask(drawing.points);
  if (!drawing || !mask || aiLocked()) return;
  const { clipId, index } = drawing;
  const masks = masksNow(clipId);
  const held = index === null ? undefined : masks[index];
  void editClip(clipId, (c) => (index !== null && held ? redrawMask(c, index, held, mask) : addMask(c, mask)));
  chooseMask(clipId, held ? index! : masks.length);
}
