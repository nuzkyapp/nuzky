import { reducedMotion } from "../../lib/tiles";

export const EASE = "cubic-bezier(0.32, 0.72, 0, 1)";

/** How far a spring has come at `t` (0 to 1) of its time: it passes its end by about a hundredth and rests. */
const springAt = (damping: number, turns: number) => (t: number) => (t <= 0 ? 0 : t >= 1 ? 1 : 1 - Math.exp(-damping * t) * (Math.cos(turns * t) + (damping / turns) * Math.sin(turns * t)));
/** The same spring as an easing. An older WebKit without `linear()` gets the plain curve. */
const springStops = (damping: number, turns: number) =>
  !CSS.supports("animation-timing-function", "linear(0, 1)") ? EASE : `linear(${Array.from({ length: 41 }, (_, i) => springAt(damping, turns)(i / 40).toFixed(4)).join(", ")})`;

/** The pieces' weight as a function of time, for movements computed as a whole. */
export const weight = springAt(7.2, 4.6);
const within = (t: number) => Math.max(0, Math.min(1, t));
export const speedsUp = (t: number) => within(t) ** 2.4;
export const slowsDown = (t: number) => 1 - (1 - within(t)) ** 3.2;

/** Plays `at(ms)` sampled 60 times a second, so parts that must keep together move on one clock. */
export function playSampled(el: Element | null | undefined, ms: number, at: (t: number) => Keyframe, delay = 0) {
  const count = Math.ceil(ms / 16);
  return play(el, Array.from({ length: count + 1 }, (_, i) => at((i / count) * ms)), { duration: ms, delay, easing: "linear" });
}

/** Weight with almost no overshoot. */
export const SPRING = springStops(7.2, 4.6);
/** The same with a little give, for a landing. */
export const SPRING_SOFT = springStops(5.4, 7);

type Play = KeyframeAnimationOptions;

/** Runs keyframes on an element, holding the first one through the delay; nothing at all with reduced motion. */
export function play(el: Element | null | undefined, frames: Keyframe[], options: Play) {
  if (!el || reducedMotion.matches) return null;
  return el.animate(frames, { fill: "backwards", easing: EASE, ...options });
}

const endless = (a: Animation) => a.effect?.getComputedTiming().endTime === Infinity;

/** Takes every movement under `root` straight to its end; true when something was still moving. */
export function finishMoves(root: Element) {
  const moving = root.getAnimations({ subtree: true }).filter((a) => a.playState !== "finished" && !endless(a));
  moving.forEach((a) => a.finish());
  return moving.length > 0;
}

export const STAGGER_MS = 34;
/** Everything marked `data-in` under `root` comes in one after another. */
export function enter(root: Element | null, delay: number) {
  if (!root) return;
  if (reducedMotion.matches) return void root.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160, easing: "ease-out" });
  [...root.querySelectorAll("[data-in]")].forEach((el, i) =>
    play(el, [{ opacity: 0, transform: "translateY(10px)" }, { opacity: 1, transform: "none" }], { duration: 320, delay: delay + i * STAGGER_MS }),
  );
}
