import { create } from "zustand";
import { currentEpoch, useEditor } from "./store";
import { US } from "./time";
import type { Clip } from "./types";

/** The longest one pass takes; a slower move is swept faster, so its whole curve shows while a handle is held. */
const LONGEST_MS = 2000;
/** How long the end of a move stays before the next pass, so where it lands can be read. */
const REST_MS = 300;

/** The clip whose move is being shown and where the playhead goes back to: what acts at the playhead is told from there. */
export const useSweep = create<{ clipId: string | null; homeUs: number }>(() => ({ clipId: null, homeUs: 0 }));

interface Sweep {
  clipId: string;
  tUs: number;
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
/** The last thing the person did was press something outside the curve controls, which a pass must not run under. */
let elsewhere = false;
const inControls = (e: Event) => !!(e.target as Element | null)?.closest?.("[data-curve-controls]");
if (typeof window !== "undefined") {
  window.addEventListener(
    "pointerdown",
    (e) => {
      elsewhere = !inControls(e);
      // A number still being typed belongs to the move it was typed for: it is kept before the press can move the
      // playhead to another move or select another clip.
      const field = document.activeElement;
      if (elsewhere && field instanceof HTMLInputElement && field.closest("[data-curve-controls]")) field.blur();
    },
    true,
  );
  window.addEventListener("keydown", () => (elsewhere = false), true);
}

/** What acts at the playhead must find it where the user left it: a slider would add a keyframe in mid-sweep. */
function interrupt(e: Event) {
  const shapes = e instanceof KeyboardEvent ? /^(Shift|Tab)$/.test(e.key) || (e.key.startsWith("Arrow") && (e.target as Element).closest("[data-curve-handle], input")) : true;
  if (!shapes || !inControls(e)) stop();
}

function stop() {
  if (!sweep) return;
  const { homeUs, epoch, seeks, frame } = sweep;
  sweep = null;
  cancelAnimationFrame(frame);
  window.removeEventListener("pointerdown", interrupt, true);
  window.removeEventListener("keydown", interrupt, true);
  useSweep.setState({ clipId: null });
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
 * nor for someone who asked the system for less motion, nor when a typed number was left by pressing something else.
 */
export function sweepMove(clip: Clip, tUs: number, held = false) {
  const next = clip.keyframes.find((k) => k.tUs > tUs);
  // Trimming keeps keyframes outside the clip, where nothing shows.
  const [fromUs, toUs] = [tUs, next?.tUs ?? tUs].map((t) => clip.startUs + Math.min(clip.durationUs - 1, Math.max(0, t)));
  if (elsewhere || useEditor.getState().playing || toUs <= fromUs || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  if (sweep?.clipId === clip.id && sweep.tUs === tUs) {
    sweep.held = held;
    sweep.again = !held;
    return;
  }
  stop();
  const { timeUs: homeUs, seeks } = useEditor.getState();
  window.addEventListener("pointerdown", interrupt, true);
  window.addEventListener("keydown", interrupt, true);
  useSweep.setState({ clipId: clip.id, homeUs });
  sweep = { clipId: clip.id, tUs, fromUs, toUs, homeUs, epoch: currentEpoch(), held, again: false, seeks, started: performance.now(), frame: requestAnimationFrame(step) };
}

/** Lets the pass that runs end, and the playhead return. */
export function releaseSweep() {
  if (sweep) sweep.held = false;
}
