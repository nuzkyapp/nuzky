import type { Quads } from './quads';
import { clamp } from './motion';

type Fleck = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  /** How much it grows each second, as a cloud of powder does. */
  grows: number;
  turn: number;
  spin: number;
  age: number;
  life: number;
  alpha: number;
  drag: number;
  falls: number;
  kind: number;
  /** How much longer than high it is, along its `turn`. */
  long: number;
  /** How long it keeps its strength before it fades: 1 fades from the start. */
  holds: number;
  /** It lies behind the riders. */
  behind: boolean;
};

type Flake = { x: number; y: number; depth: number; phase: number; kind: number };

const between = (a: number, b: number) => a + Math.random() * (b - a);
const MOST = 260;
const GRAVITY = 520;
/** A clump fills about half of its picture. */
const CLUMP = 1.9;

/** Snow in the units of what it is drawn over: thrown up, broken off or falling slowly. */
export class Snow {
  private flecks: Fleck[] = [];
  private flakes: Flake[] = [];

  constructor(falling = 0) {
    for (let i = 0; i < falling; i++)
      this.flakes.push({ x: Math.random(), y: Math.random(), depth: 0.25 + 0.75 * (i / falling) ** 2, phase: between(0, 6.28), kind: i % 4 });
  }

  get still() {
    return this.flecks.length === 0;
  }

  clear() {
    this.flecks = [];
  }

  private add(fleck: Partial<Fleck> & Pick<Fleck, 'x' | 'y' | 'vx' | 'vy' | 'size' | 'life'>) {
    if (this.flecks.length >= MOST) return;
    this.flecks.push({
      grows: 0,
      turn: between(0, 6.28),
      spin: between(-3, 3),
      age: 0,
      alpha: 1,
      drag: 1.4,
      falls: 1,
      kind: Math.floor(Math.random() * 12),
      long: 1,
      holds: 3,
      behind: false,
      ...fleck,
    });
  }

  /** One cloud of the stretched fan a board draws behind it, with the grains that fly out of it. */
  fan(x: number, y: number, size: number, turn: number, grains: number) {
    this.add({ x, y, vx: 34 * Math.cos(turn), vy: 34 * Math.sin(turn) - 10, size, grows: 40, turn, spin: 0, long: 1.5, life: 0.5, alpha: 0.55, holds: 1.1, falls: 0.05, behind: true });
    for (let i = 0; i < grains; i++) {
      this.add({ x: x + between(-0.6, 0.6) * size, y: y + between(-0.3, 0.3) * size, vx: between(-120, 70), vy: between(-170, 10), size: between(1, 4), life: between(0.35, 0.7), behind: i % 2 > 0 });
    }
  }

  /** Snow a landing throws to both sides of a board `half` as long, and up; in front of it only a thin veil. */
  splash(x: number, y: number, half: number, force: number) {
    for (const side of [-1, 1]) {
      for (let i = 0; i < 20; i++) {
        const out = (i + Math.random()) / 20;
        const vx = side * (40 + 400 * out) * force;
        const vy = -(300 - 190 * out) * between(0.55, 1.1) * force;
        this.add({ x: x + side * half * between(0.5, 1), y: y - 4, vx, vy, size: between(26, 44), grows: between(55, 100), turn: Math.atan2(vy, vx), spin: 0, long: 1.35, life: between(0.5, 0.95), alpha: between(0.75, 1), holds: 1.9, drag: 4.2, falls: 0.42, behind: true });
      }
      for (let i = 0; i < 46; i++)
        this.add({ x: x + side * half * between(0.2, 1.05), y: y + between(-3, 2), vx: side * between(20, 320) * force, vy: -between(110, 340) * force, size: between(1.2, 3.6) * CLUMP, life: between(0.45, 1), drag: 1.1, behind: i % 3 > 0 });
    }
    for (let i = 0; i < 4; i++)
      this.add({ x: x + (i / 1.5 - 1) * half, y: y - 2, vx: (i / 1.5 - 1) * 90, vy: -between(20, 60), size: between(26, 38), grows: 70, turn: 0, spin: 0, long: 1.4, life: between(0.35, 0.6), alpha: 0.16, holds: 1.9, drag: 3, falls: 0.2 });
  }

  /** Crumbs that break off a fresh cut, thrown at `vy` with the edge they were on, and gone before anybody reads what
   * stands there. */
  crumbs(x: number, y: number, width: number, count: number, vy = 0, spread = 10) {
    for (let i = 0; i < count; i++)
      this.add({ x: x + between(-0.5, 0.5) * width, y: y + between(-spread, spread), vx: between(-60, 60), vy: vy * between(0.05, 1) + between(-50, 50), size: between(3, 6) * CLUMP, life: between(0.14, 0.28), alpha: between(0.55, 1), drag: 1.5 });
  }

  tick(s: number) {
    for (const f of this.flecks) {
      const slows = Math.exp(-f.drag * s);
      f.vx *= slows;
      f.vy = f.vy * slows + GRAVITY * f.falls * s;
      f.x += f.vx * s;
      f.y += f.vy * s;
      f.size += f.grows * s;
      f.turn += f.spin * s;
      f.age += s;
    }
    if (this.flecks.some((f) => f.age >= f.life)) this.flecks = this.flecks.filter((f) => f.age < f.life);
  }

  draw(quads: Quads, behind = false) {
    for (const f of this.flecks) {
      if (f.behind !== behind) continue;
      const t = f.age / f.life;
      const alpha = f.alpha * clamp(t * 14) * clamp((1 - t) * f.holds);
      quads.sprite(f.grows ? `puff${f.kind % 3}` : `grain${f.kind % 4}`, f.x, f.y, { width: f.size * f.long, height: f.size, turn: f.turn, alpha });
    }
  }

  /** The slow snowfall over a field `width` by `height`, near flakes larger and faster. */
  drawFalling(quads: Quads, now: number, left: number, width: number, height: number, alpha: number) {
    if (alpha <= 0) return;
    for (const f of this.flakes) {
      const s = now / 1000;
      const y = ((f.y + (s * (10 + 26 * f.depth)) / height) % 1.06) * height - 0.03 * height;
      const sway = Math.sin(s * (0.35 + 0.3 * f.depth) + f.phase) * (5 + 9 * f.depth);
      const x = left + ((f.x + (s * 3 * f.depth) / width) % 1) * width + sway;
      const size = 2 + 5.2 * f.depth;
      quads.sprite(`grain${f.kind}`, x, y, { width: size, height: size, turn: f.phase + s * 0.4, alpha: alpha * (0.3 + 0.5 * f.depth) });
    }
  }
}
