import { useEffect, useLayoutEffect, useRef } from "react";
import type { Layout } from "./layout";
import { EASE, SPRING, SPRING_SOFT, play } from "./motion";
import { LETTERS, LETTER_SIZE, RANGE, RIDERS, SLOPE, TRACKS } from "./scene";
import type { Snow } from "./snow";
import { Land, Letters, Picture, Rider, Ridge, Shadow, Sky } from "./Take";

/** When the rider passes each pose, in ms, and where he comes in from. */
const PASSES = [640, 950, 1240, 1520, 1800, 2080];
const ENTERS = { at: 260, x: -150, y: 584 };
const LANDS = PASSES[5];
/** The angle of the board in each pose, so one pose turns into the next. */
const BOARD = [-2, -20, 17, 74, 9, 0];
const frameTimes = Array.from({ length: Math.ceil((LANDS - ENTERS.at) / 16) + 1 }, (_, i) => Math.min(LANDS, ENTERS.at + i * 16));

/** The rider's place at `t`: along the slope to the lip, then the arc of the jump through every pose. */
export function rideAt(t: number) {
  const points = [ENTERS, ...RIDERS.map(({ x, y }, i) => ({ at: PASSES[i], x, y }))];
  const i = Math.max(0, Math.min(points.length - 2, points.findLastIndex((p) => p.at <= t)));
  const [a, b] = [points[i], points[i + 1]];
  const span = b.at - a.at;
  const u = Math.max(0, Math.min(1, (t - a.at) / span));
  const slope = (n: number, axis: "x" | "y") => {
    const [before, after] = [points[Math.max(0, n - 1)], points[Math.min(points.length - 1, n + 1)]];
    return ((after[axis] - before[axis]) / (after.at - before.at || 1)) * span;
  };
  const along = (axis: "x" | "y") => {
    const onSnow = axis === "y" && i === 0;
    if (onSnow) return a.y + (b.y - a.y) * u;
    const leaving = axis === "y" && i === 1 ? (b.y - a.y) * 1.35 : slope(i, axis);
    const landing = axis === "y" && i === points.length - 2 ? (b.y - a.y) * 1.2 : slope(i + 1, axis);
    const [u2, u3] = [u * u, u * u * u];
    return (2 * u3 - 3 * u2 + 1) * a[axis] + (u3 - 2 * u2 + u) * leaving + (-2 * u3 + 3 * u2) * b[axis] + (u3 - u2) * landing;
  };
  return { x: along("x"), y: along("y") };
}

/** When the playhead passes `x` units of the strip. */
export const passedAt = (x: number) => frameTimes.find((t) => rideAt(t).x >= x) ?? LANDS;

/** When each letter of the word starts to climb, hangs and drops. */
const RISES = LETTERS["ONE TAKE"].map(({ x, w }, i) => {
  const start = Math.max(0, passedAt(x + w / 2) - 150);
  return { start, climb: 330 + (i % 3) * 24, drop: 420 + ((i * 2) % 3) * 30 };
});
/** The last letter touches down; what is left of its drop is only its weight. */
const WORD_STANDS = Math.max(...RISES.map(({ start, climb, drop }) => start + climb + drop * 0.6));
const PLAYHEAD_LEAVES = WORD_STANDS + 200;
/** When the playhead has come back to the first cut and the key drops in. */
export const KEY_DROPS = PLAYHEAD_LEAVES + 300;
export const OPENING_MS = KEY_DROPS + 500;

/** Where the playhead stands in the opening, in units: over the rider, then back at the first cut. */
export function playheadFrames(stripX: (units: number) => number, cut: number): Keyframe[] {
  const at = (x: number, t: number, easing = "linear") => ({ transform: `translate3d(${stripX(Math.max(0, x))}px, 0, 0)`, offset: t / OPENING_MS, easing });
  return [at(0, 0), ...frameTimes.map((t) => at(rideAt(t).x, t)), at(rideAt(LANDS).x, PLAYHEAD_LEAVES, EASE), at(cut, KEY_DROPS), at(cut, OPENING_MS)];
}

/** The rider flying from pose to pose, and the moment each pose is the one seen. */
function fly(l: Layout, runner: HTMLElement, scene: HTMLElement) {
  const { z } = l;
  const span = LANDS - ENTERS.at;
  const offset = (t: number) => (t - ENTERS.at) / span;
  const timing = { delay: ENTERS.at, duration: span, easing: "linear", fill: "none" as const };
  const turns = [ENTERS.at, ...PASSES.slice(0, 5).map((t, i) => (t + PASSES[i + 1]) / 2), LANDS];
  runner.querySelectorAll<HTMLElement>("[data-pose]").forEach((el, pose) => {
    const { x, y } = RIDERS[pose];
    const [from, to] = [turns[pose], turns[pose + 1]];
    const lean = (t: number) => {
      const key = PASSES[pose];
      const other = t < key ? BOARD[Math.max(0, pose - 1)] : BOARD[Math.min(5, pose + 1)];
      const edge = t < key ? from : to;
      const share = edge === key ? 0 : Math.min(1, Math.abs(t - key) / Math.abs(edge - key));
      return ((other - BOARD[pose]) / 2) * share;
    };
    const frames = frameTimes.map((t) => {
      const at = rideAt(t);
      return { offset: offset(t), opacity: t >= from && (t < to || pose === 5) ? 1 : 0, transform: `translate3d(${(at.x - x) * z}px, ${(at.y - y) * z}px, 0) rotate(${lean(t).toFixed(2)}deg)` };
    });
    play(el, frames, timing);
  });
  scene.querySelectorAll<HTMLElement>("[data-ghost]").forEach((el, pose) => {
    play(el, [{ opacity: 0 }, { opacity: 0 }], { duration: PASSES[pose], easing: "linear" });
  });
}

/** How far under its place a letter is hidden behind the mountains, in units. */
export const DEEP = 232;
/** Each letter climbs from behind the mountains as the rider passes over it, hangs above them and drops in front. */
function raise(l: Layout, scene: HTMLElement) {
  const { z } = l;
  const [deep, high] = [`translate3d(0, ${DEEP * z}px, 0)`, `translate3d(0, ${-126 * z}px, 0)`];
  const all = (layer: string) => scene.querySelectorAll<HTMLElement>(`[data-letter=${layer}]`);
  const [behind, front] = [all("behind"), all("front")];
  RISES.forEach(({ start, climb, drop }, i) => {
    play(behind[i], [{ transform: deep, opacity: 1 }, { transform: high, opacity: 1 }], { delay: start, duration: climb, easing: "cubic-bezier(0.22, 0.7, 0.3, 1)" });
    play(front[i], [{ transform: high, opacity: 0 }, { transform: high, opacity: 0 }], { duration: start + climb, easing: "linear" });
    play(front[i], [{ transform: high, opacity: 1 }, { transform: "none", opacity: 1 }], { delay: start + climb, duration: drop, easing: i % 2 ? SPRING : SPRING_SOFT, fill: "none" });
  });
}

/** The take filming itself, once: it lies over the finished pieces and ends exactly on them. */
export function Opening({ l, snow, done }: { l: Layout; snow: React.RefObject<Snow | null>; done: () => void }) {
  const scene = useRef<HTMLDivElement>(null);
  const runner = useRef<HTMLDivElement>(null);
  const finished = useRef(done);
  finished.current = done;
  const first = useRef(l);
  useLayoutEffect(() => {
    const [el, rider, layout] = [scene.current, runner.current, first.current];
    if (!el || !rider) return;
    const { z } = layout;
    const at = (x: number, y: number) => [layout.x + x * z, layout.y + y * z] as const;
    fly(layout, rider, el);
    raise(layout, el);
    const light = play(el, [{ opacity: 0 }, { opacity: 1 }], { duration: 420, easing: "ease-out" });
    play(el.querySelector("[data-camera]"), [{ transform: "translate3d(0, 0, 0)" }, { transform: `translate3d(0, ${6 * z}px, 0)`, offset: 0.16, easing: SPRING_SOFT }, { transform: "translate3d(0, 0, 0)" }], { delay: LANDS, duration: 620, easing: "ease-out", fill: "none" });
    play(el.querySelector("[data-ghost='5'] > :last-child"), [{ transform: `translate3d(0, ${9 * z}px, 0) scale(1.02, 0.95)` }, { transform: "none" }], { delay: LANDS, duration: 560, easing: SPRING_SOFT, fill: "none" });
    el.querySelectorAll("[data-trace]").forEach((trace, i) => play(trace, [{ opacity: 0 }, { opacity: 1 }], { delay: i ? LANDS : 420, duration: 260, easing: "ease-out" }));
    const s = snow.current;
    for (let t = ENTERS.at + 40; t < PASSES[0]; t += 45) s?.after(t, () => s.powder(...at(rideAt(t).x - 60, 674), 120 * z, -0.7, 0.1));
    s?.after(PASSES[0] + 30, () => s.powder(...at(176, 676), 560 * z, 0.3, 1.2));
    s?.after(LANDS, () => s.powder(...at(1310, 676), 720 * z, 0.2, 1.8));
    const end = el.animate([{}, {}], { duration: OPENING_MS });
    end.onfinish = () => finished.current();
    return () => {
      end.onfinish = null;
      end.cancel();
      light?.cancel();
      s?.settle();
    };
  }, [snow]);
  useEffect(() => {
    if (l !== first.current) finished.current();
  }, [l]);

  const { z } = first.current;
  return (
    <div ref={scene} aria-hidden data-opening className="pointer-events-none absolute inset-x-0 top-0 overflow-hidden" style={{ height: first.current.stage, fontSize: LETTER_SIZE }}>
      <div data-camera className="absolute" style={{ left: first.current.x, top: first.current.y }}>
        <Sky z={z} />
        <Land l={first.current} box={RANGE} />
        <Letters z={z} word="ONE TAKE" layer="behind" hidden />
        <Ridge z={z} />
        <Letters z={z} word="ONE TAKE" layer="front" />
        <Land l={first.current} box={SLOPE} />
        {TRACKS.map((track, i) => (
          <div key={track.src} data-trace={i}>
            <Picture z={z} box={track} />
          </div>
        ))}
        {RIDERS.map((_, pose) => (
          <div key={pose} data-ghost={pose}>
            {pose === 0 && <Shadow z={z} which={0} />}
            {pose === 5 && <Shadow z={z} which={1} />}
            <div className="absolute">
              <Rider z={z} pose={pose} />
            </div>
          </div>
        ))}
        <div ref={runner}>
          {RIDERS.map(({ x, y }, pose) => (
            <div key={pose} data-pose={pose} className="absolute top-0 left-0 opacity-0 will-change-transform" style={{ transformOrigin: `${x * z}px ${y * z}px` }}>
              <Rider z={z} pose={pose} />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
