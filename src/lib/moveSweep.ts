import { create } from "zustand";
import { currentEpoch, useEditor } from "./store";
import { US } from "./time";
import type { Clip } from "./types";

/** The longest one pass takes; a slower move is swept faster, so its whole curve shows while a handle is held. */
const LONGEST_MS = 2000;
/** How long the end of a move stays before the next pass, so where it lands can be read. */
const REST_MS = 300;

/** The keyframe, by its clip and time, whose move is being shown or dragged; the curve controls stay on it meanwhile. */
export const useSweep = create<{ clipId: string; tUs: number } | { clipId: null; tUs: null }>(() => ({ clipId: null, tUs: null }));

interface Sweep {
  fromUs: number;
  toUs: number;
  /** Where the playhead was, and goes back to. */
  homeUs: number;
  epoch: string | undefined;
  held: boolean;
  /** Something changed during this pass, so another one shows it from the start. */
  again: boolean;
  /** The store's count of seeks after the sweep's own last one; another count means someone else moved the playhead. */
  seeks: number;
  started: number;
  frame: number;
}
let sweep: Sweep | null = null;

/** What acts at the playhead must find it where the user left it: a slider would add a keyframe in mid-sweep. */
function interrupt(e: Event) {
  const target = e.target as Element | null;
  const shapes = e instanceof KeyboardEvent ? /^(Shift|Tab)$/.test(e.key) || (e.key.startsWith("Arrow") && target?.closest?.("[data-curve-handle], input")) : true;
  if (!shapes || !target?.closest?.("[data-curve-controls]")) stop();
}

function stop() {
  if (!sweep) return;
  const { homeUs, epoch, seeks, frame } = sweep;
  sweep = null;
  cancelAnimationFrame(frame);
  window.removeEventListener("pointerdown", interrupt, true);
  window.removeEventListener("keydown", interrupt, true);
  useSweep.setState({ clipId: null, tUs: null });
  const now = useEditor.getState();
  if (epoch === currentEpoch() && now.seeks === seeks && !now.playing) now.seek(homeUs);
}

function step(now: number) {
  if (!sweep) return;
  const editor = useEditor.getState();
  if (sweep.epoch !== currentEpoch() || editor.playing || editor.seeks !== sweep.seeks) return stop();
  const lasts = Math.min(LONGEST_MS, ((sweep.toUs - sweep.fromUs) / US) * 1000);
  const passed = now - sweep.started;
  if (passed >= lasts + REST_MS) {
    if (!sweep.held && !sweep.again) return stop();
    sweep.again = false;
    sweep.started = now;
  }
  const share = Math.min(1, Math.max(0, now - sweep.started) / lasts);
  const at = sweep.fromUs + share * (sweep.toUs - sweep.fromUs);
  if (at !== editor.timeUs) editor.seek(at);
  sweep.seeks = useEditor.getState().seeks;
  sweep.frame = requestAnimationFrame(step);
}

/**
 * Shows in the preview how the clip moves from the keyframe at `tUs` to the next one: the playhead runs between them,
 * once, or over and over while `held`, and returns to where it was. Not while the video plays, which shows it anyway,
 * nor for someone who asked the system for less motion.
 */
export function sweepMove(clip: Clip, tUs: number, held = false) {
  const { playing, timeUs, seeks } = useEditor.getState();
  const next = clip.keyframes.find((k) => k.tUs > tUs);
  // Trimming keeps keyframes outside the clip, where nothing shows.
  const [fromUs, toUs] = [tUs, next?.tUs ?? tUs].map((t) => clip.startUs + Math.min(clip.durationUs - 1, Math.max(0, t)));
  if (playing || toUs <= fromUs || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  if (sweep && useSweep.getState().clipId === clip.id && useSweep.getState().tUs === tUs) {
    sweep.held = held;
    sweep.again = !held;
    return;
  }
  stop();
  window.addEventListener("pointerdown", interrupt, true);
  window.addEventListener("keydown", interrupt, true);
  useSweep.setState({ clipId: clip.id, tUs });
  sweep = { fromUs, toUs, homeUs: timeUs, epoch: currentEpoch(), held, again: false, seeks, started: performance.now(), frame: requestAnimationFrame(step) };
}

/** Lets the pass that runs end, and the playhead return. */
export function releaseSweep() {
  if (sweep) sweep.held = false;
}
