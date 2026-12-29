/** cubic-bezier(0.32, 0.72, 0, 1), the easing of the whole film. */
export function glide(x: number) {
  if (x <= 0) return 0;
  if (x >= 1) return 1;
  let t = x;
  for (let i = 0; i < 6; i++) {
    const at = 3 * (1 - t) * (1 - t) * t * 0.32 + t * t * t - x;
    const slope = 3 * (1 - t) * (1 - t) * 0.32 - 6 * (1 - t) * t * 0.32 + 3 * t * t;
    t = Math.min(1, Math.max(0, t - at / Math.max(slope, 1e-3)));
  }
  return 3 * (1 - t) * (1 - t) * t * 0.72 + 3 * (1 - t) * t * t + t * t * t;
}

export const soft = (x: number) => (x <= 0 ? 0 : x >= 1 ? 1 : x * x * (3 - 2 * x));
export const speedUp = (x: number) => x * x;
/** A heavy part that comes to rest: hardly past its place, then back. */
export const heavy = (x: number) => (x >= 1 ? 1 : 1 - Math.exp(-6.4 * x) * Math.cos(4.4 * x) * (1 - x * x * x));

export const mix = (a: number, b: number, t: number) => a + (b - a) * t;
export const clamp = (x: number, low = 0, high = 1) => Math.min(high, Math.max(low, x));

type Run = { from: number; to: number; at: number; ms: number; ease: (x: number) => number };

/** A number that moves in time on a clock of its own. */
export class Moving {
  run: Run | null = null;

  constructor(
    private clock: Clock,
    public value: number,
  ) {
    clock.all.push(this);
  }

  set(value: number) {
    this.run = null;
    this.value = value;
  }

  to(to: number, ms: number, ease = glide, delay = 0) {
    this.run = { from: this.value, to, at: this.clock.now + delay, ms, ease };
  }

  tick(now: number) {
    if (!this.run) return;
    const { from, to, at, ms, ease } = this.run;
    const x = (now - at) / ms;
    if (x < 0) return;
    this.value = x >= 1 ? to : mix(from, to, ease(x));
    if (x >= 1) this.run = null;
  }
}

/** The film's time, which stands still while nobody draws, and what is to happen in it. */
export class Clock {
  now = 0;
  all: Moving[] = [];
  private due: { at: number; run: () => void }[] = [];

  after(ms: number, run: () => void) {
    this.due.push({ at: this.now + ms, run });
    this.due.sort((a, b) => a.at - b.at);
  }

  tick(ms: number) {
    const end = this.now + ms;
    while (this.due.length > 0 && this.due[0].at <= end) {
      const next = this.due.shift()!;
      this.now = Math.max(this.now, next.at);
      for (const one of this.all) one.tick(this.now);
      next.run();
    }
    this.now = end;
    for (const one of this.all) one.tick(end);
  }

  get busy() {
    return this.due.length > 0 || this.all.some((one) => one.run);
  }

  /** Goes to the end of everything under way. */
  settle() {
    for (let i = 0; i < 50 && this.busy; i++) this.tick(400);
  }
}
