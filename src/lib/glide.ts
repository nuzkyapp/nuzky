import { useLayoutEffect, useRef, useState } from "react";

/** How the intro moves: fast off, settling without a bounce. */
export const EASE = "cubic-bezier(0.32, 0.72, 0, 1)";
export const GLIDE_MS = 480;
const ZIP_MS = 220;
const ZIP_STEP_MS = 90;
const ZIP_MOST_MS = 900;

const reduced = matchMedia("(prefers-reduced-motion: reduce)");

/** `EASE` as a function of time from 0 to 1. */
export function ease(t: number): number {
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  const axis = (a: number, b: number, u: number) => 3 * a * u * (1 - u) ** 2 + 3 * b * u * u * (1 - u) + u ** 3;
  let [low, high] = [0, 1];
  for (let i = 0; i < 18; i++) {
    const mid = (low + high) / 2;
    if (axis(0.32, 0, mid) < t) low = mid;
    else high = mid;
  }
  return axis(0.72, 1, (low + high) / 2);
}

const running = new Set<() => void>();

/**
 * How the gaps of one cut close: one alone with weight, several from the left like a zip, each in `each` ms and `step` ms
 * after the one before, squeezed so that many of them never take longer than `ZIP_MOST_MS`.
 */
export function zipTimes(gaps: number) {
  if (gaps <= 1) return { each: GLIDE_MS, step: 0, total: GLIDE_MS };
  const whole = ZIP_MS + ZIP_STEP_MS * (gaps - 1);
  const k = Math.min(1, ZIP_MOST_MS / whole);
  return { each: ZIP_MS * k, step: ZIP_STEP_MS * k, total: whole * k };
}

/** Calls `then` in `ms`, or at once when a key or a click ends the movements or the person asked for less of them. */
export function after(ms: number, then: () => void) {
  if (reduced.matches) return then();
  const end = () => {
    window.clearTimeout(timer);
    running.delete(end);
    then();
  };
  const timer = window.setTimeout(end, ms);
  running.add(end);
}

/** Takes everything the intro moves to its end: a key or a click never waits for a movement. */
export function finishMotion() {
  [...running].forEach((end) => end());
  for (const a of document.getAnimations()) if (a.id.startsWith("intro")) a.finish();
}

/**
 * `target`, reached over `GLIDE_MS` while `moves`, and at once otherwise. The change that turns `moves` off still glides, so what
 * the intro had apart settles as it ends, unless it `jumps` there.
 */
export function useGlide(target: number, moves: boolean, jumps = false): number {
  const [shown, setShown] = useState(target);
  const at = useRef({ value: target, target, moves });
  useLayoutEffect(() => {
    const was = at.current;
    const glides = (moves || (was.moves && !jumps)) && !reduced.matches;
    at.current = { value: was.value, target, moves };
    if (was.value === target) return;
    const from = was.value;
    const put = (value: number) => {
      at.current.value = value;
      setShown(value);
    };
    if (!glides) return put(target);
    let [began, frame] = [0, 0];
    const end = () => {
      cancelAnimationFrame(frame);
      running.delete(end);
      put(target);
    };
    const step = (now: number) => {
      began ||= now;
      const t = (now - began) / GLIDE_MS;
      if (t >= 1) return end();
      put(from + (target - from) * ease(t));
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    running.add(end);
    return () => {
      cancelAnimationFrame(frame);
      running.delete(end);
    };
  }, [target, moves, jumps]);
  const now = at.current;
  return !moves && !now.moves && now.target !== target ? target : shown;
}

/** Starts the movement with the first frame that shows it, so drawing what it moves for the first time takes nothing from it. */
export function fromFirstFrame(a: Animation): Animation {
  a.pause();
  requestAnimationFrame(() => a.playState === "paused" && a.play());
  return a;
}

/** Plays `frames` on `el` as one of the intro's movements, unless the person asked for less motion. */
export function move(el: Element | null | undefined, frames: Keyframe[] | PropertyIndexedKeyframes, options: KeyframeAnimationOptions = {}) {
  if (!el || reduced.matches) return null;
  return fromFirstFrame(el.animate(frames, { duration: GLIDE_MS, easing: EASE, fill: "backwards", id: "intro", ...options }));
}

/** How long what the intro leaves takes to go. */
export const LEAVE_MS = 240;

let left: { copy: HTMLElement; scrolls: [HTMLElement, number][] }[] = [];

const still = (img: HTMLImageElement) => {
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth;
  canvas.height = img.naturalHeight;
  canvas.className = img.className;
  canvas.style.opacity = "1";
  canvas.getContext("2d")?.drawImage(img, 0, 0);
  return canvas;
};

/** Takes a picture of everything marked `data-leaves` right before other things take its place, for `fadeLeft`. Images are drawn into it, as a copy of one shows nothing until it is decoded again. */
export function noteLeaving() {
  if (reduced.matches) return;
  left = [...document.querySelectorAll<HTMLElement>("[data-leaves]")].map((el) => {
    const copy = el.cloneNode(true) as HTMLElement;
    const { left, top, width, height } = el.getBoundingClientRect();
    const nodes = [...el.querySelectorAll<HTMLElement>("*")];
    const copies = [...copy.querySelectorAll<HTMLElement>("*")];
    const scrolls = nodes.flatMap((node, i): [HTMLElement, number][] => (node.scrollTop > 0 ? [[copies[i], node.scrollTop]] : []));
    for (const node of [copy, ...copies]) for (const name of node.getAttributeNames()) if (name === "id" || name === "role" || name.startsWith("data-") || name.startsWith("aria-")) node.removeAttribute(name);
    nodes.forEach((node, i) => node instanceof HTMLImageElement && node.naturalWidth > 0 && copies[i].replaceWith(still(node)));
    Object.assign(copy.style, { position: "fixed", inset: "auto", left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px`, margin: "0", zIndex: "45", pointerEvents: "none" });
    copy.inert = true;
    copy.ariaHidden = "true";
    return { copy, scrolls };
  });
}

/** Fades out what `noteLeaving` took a picture of, over what took its place. */
export function fadeLeft() {
  for (const { copy, scrolls } of left) {
    document.body.append(copy);
    for (const [node, top] of scrolls) node.scrollTop = top;
    const gone = () => copy.remove();
    move(copy, [{ opacity: 1 }, { opacity: 0 }], { duration: LEAVE_MS, fill: "both" })?.finished.then(gone, gone);
  }
  left = [];
}

export const lessMotion = () => reduced.matches;

let headUntil = 0;
/** The playhead's next jump is the intro's, so it runs there; one of the person's own is there at once. */
export const letHeadRun = () => void (headUntil = performance.now() + 400);
export const headRuns = () => performance.now() < headUntil;
