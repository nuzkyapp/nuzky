/**
 * All the snow of setup on one canvas over the take: powder the board throws, crumbs a fresh cut sheds and a sparse
 * snowfall while the take waits for its cut. Nothing is drawn while nothing falls or the window is hidden.
 */
type Fleck = {
  sprite: HTMLCanvasElement;
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  /** Its height in shares of its width, so no fleck is a round dot. */
  flat: number;
  grow: number;
  turn: number;
  spin: number;
  alpha: number;
  age: number;
  life: number;
  /** Pulls it down, px/s². */
  weight: number;
  /** How much of its speed the air takes each second. */
  drag: number;
  sway: number;
  falling: boolean;
};

const rand = (from: number, to: number) => from + Math.random() * (to - from);
const pick = <T>(all: T[]) => all[Math.floor(Math.random() * all.length)];

/** An irregular clump: soft dabs around a middle, white where the sun is and faintly blue below. */
function clump(size: number, dabs: number, spread: number, softness: number, grain = 1) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const c = canvas.getContext("2d");
  if (!c) return canvas;
  for (let i = 0; i < dabs; i++) {
    const angle = rand(0, Math.PI * 2);
    const far = Math.sqrt(Math.random()) * spread * size;
    const x = size / 2 + Math.cos(angle) * far;
    const y = size / 2 + Math.sin(angle) * far * 0.8;
    const r = size * rand(0.045, 0.16) * grain;
    const shade = Math.max(0, Math.min(1, (y / size - 0.35) * 1.6));
    const tone = `${Math.round(255 - 62 * shade)}, ${Math.round(255 - 40 * shade)}, ${Math.round(255 - 9 * shade)}`;
    const dab = c.createRadialGradient(x, y, 0, x, y, r);
    dab.addColorStop(0, `rgba(${tone}, ${softness})`);
    dab.addColorStop(0.45, `rgba(${tone}, ${softness * 0.6})`);
    dab.addColorStop(1, `rgba(${tone}, 0)`);
    c.fillStyle = dab;
    c.fillRect(0, 0, size, size);
  }
  return canvas;
}

/** Far, middle and near crumbs. */
const DEPTHS: { size: [number, number]; alpha: number; weight: number }[] = [
  { size: [3, 4.5], alpha: 0.55, weight: 8000 },
  { size: [5, 7], alpha: 0.85, weight: 12000 },
  { size: [7.5, 10], alpha: 1, weight: 16000 },
];
/** The share of their speed the air takes from crumbs each second, about what a parting piece loses. */
const AIR = 14;
const AMBIENT = 46;
const FASTEST_STEP_S = 1 / 24;
const MAX_FLECKS = 520;

export type Snow = ReturnType<typeof startSnow>;

export function startSnow(canvas: HTMLCanvasElement) {
  const context = canvas.getContext("2d");
  const crumbs = Array.from({ length: 7 }, () => clump(32, 9, 0.24, 0.85));
  const flakes = Array.from({ length: 9 }, () => clump(40, 13, 0.3, 0.9, 1.9));
  const puffs = Array.from({ length: 5 }, () => clump(96, 54, 0.36, 0.2));
  let flecks: Fleck[] = [];
  let falling = false;
  let frame = 0;
  let last = 0;
  let w = 0;
  let h = 0;
  let scale = 1;
  let timers: number[] = [];

  const add = (fleck: Partial<Fleck> & Pick<Fleck, "x" | "y" | "size" | "life">) => {
    if (flecks.length >= MAX_FLECKS) return;
    flecks.push({ sprite: pick(crumbs), vx: 0, vy: 0, flat: rand(0.5, 0.95), grow: 0, turn: rand(0, 6.3), spin: rand(-3, 3), alpha: 1, age: 0, weight: 0, drag: 0, sway: 0, falling: false, ...fleck });
  };

  const snowflake = (anywhere: boolean) => {
    const near = Math.random() ** 2.2;
    add({
      x: rand(-0.05, 1.05) * w,
      y: anywhere ? rand(0, h) : -8,
      vx: rand(-9, 4) * (0.5 + near),
      vy: 14 + 34 * near,
      size: 2.2 + 5.5 * near,
      alpha: 0.35 + 0.5 * near,
      spin: rand(-0.6, 0.6),
      life: Infinity,
      sway: rand(4, 14) * (0.4 + near),
      falling: true,
    });
  };

  const draw = (now: number) => {
    frame = 0;
    if (!context || document.hidden) return;
    const step = Math.min(FASTEST_STEP_S, (now - last) / 1000 || 0);
    last = now;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, canvas.width, canvas.height);
    if (falling && flecks.filter((f) => f.falling).length < AMBIENT && Math.random() < 0.3) snowflake(false);
    flecks = flecks.filter((f) => {
      f.age += step;
      if (f.age > f.life || f.y > h + 12) return false;
      const air = Math.exp(-f.drag * step);
      f.vx *= air;
      f.vy = f.vy * air + f.weight * step;
      f.x += (f.vx + (f.sway ? Math.sin(f.age * 0.9 + f.turn) * f.sway : 0)) * step;
      f.y += f.vy * step;
      f.size += f.grow * step;
      const rest = f.life === Infinity ? 1 : 1 - f.age / f.life;
      const seen = f.falling ? Math.min(1, f.age * 1.5) * (falling ? 1 : Math.max(0, (f.alpha -= step * 0.9))) : Math.min(1, rest * 1.8);
      if (f.falling && !falling && f.alpha <= 0) return false;
      context.globalAlpha = Math.max(0, Math.min(1, f.alpha * seen));
      const angle = f.turn + f.spin * f.age;
      const [cos, sin] = [Math.cos(angle) * scale, Math.sin(angle) * scale];
      context.setTransform(cos, sin, -sin, cos, f.x * scale, f.y * scale);
      context.drawImage(f.sprite, -f.size / 2, (-f.size * f.flat) / 2, f.size, f.size * f.flat);
      return true;
    });
    if (falling || flecks.length) wake();
  };
  const wake = () => {
    if (!frame) frame = requestAnimationFrame(draw);
  };
  const begin = () => {
    if (!frame) last = performance.now();
    wake();
  };
  const seenAgain = () => !document.hidden && (falling || flecks.length > 0) && begin();
  document.addEventListener("visibilitychange", seenAgain);

  return {
    resize(width: number, height: number) {
      [w, h] = [width, height];
      scale = Math.min(window.devicePixelRatio || 1, 1.5);
      canvas.width = Math.round(w * scale);
      canvas.height = Math.round(h * scale);
      if (flecks.length || falling) begin();
    },
    /** The slow snowfall while the take waits, on or off; off, what is in the air fades. */
    fall(on: boolean) {
      if (on === falling) return;
      falling = on;
      if (on) for (let i = 0; i < AMBIENT; i++) snowflake(true);
      begin();
    },
    /** Powder thrown up at `x`, `y`, leaning towards `lean` (-1 back, 1 ahead); `force` in px/s. */
    powder(x: number, y: number, force: number, lean: number, amount = 1) {
      for (let i = 0; i < 120 * amount; i++) {
        const reach = Math.random() ** 1.6;
        const angle = -Math.PI / 2 + lean * 0.7 + rand(-0.85, 0.85);
        const speed = force * (0.28 + 0.95 * reach);
        add({ x: x + rand(-46, 46), y: y + rand(-6, 3), vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed, size: rand(5, 15 - 7 * reach), life: rand(0.45, 1.1), weight: rand(760, 1150), drag: rand(0.7, 1.9), alpha: rand(0.8, 1) });
      }
      for (let i = 0; i < 46 * amount; i++) {
        const angle = -Math.PI / 2 + lean * 0.8 + rand(-1, 1);
        const speed = force * rand(0.1, 0.62);
        add({ sprite: pick(puffs), x: x + rand(-54, 54), y: y + rand(-8, 6), vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed * 0.42, size: rand(16, 46), grow: rand(30, 90), spin: rand(-0.8, 0.8), life: rand(0.25, 0.6), weight: 150, drag: 2.4, alpha: rand(0.5, 0.95) });
      }
      begin();
    },
    /** Snow that breaks off an edge at `x` with `left` px still to go: clumps are carried along, stay just behind it and drop, in three depths. */
    crumble(x: number, height: number, left: number, clumps: number) {
      const behind = -Math.sign(left);
      for (let i = 0; i < clumps; i++) {
        const y = height * rand(0, 0.97);
        const carried = 1 - 0.22 * Math.random() ** 1.8;
        for (let n = Math.round(rand(2, 5)); n > 0; n--) {
          const depth = pick(DEPTHS);
          add({
            sprite: pick(flakes),
            x: x + behind * rand(0, 34),
            y: y + rand(-15, 15),
            vx: left * AIR * carried * rand(0.97, 1),
            vy: rand(-60, 60),
            size: rand(...depth.size),
            alpha: depth.alpha,
            weight: depth.weight * rand(0.8, 1.2),
            drag: AIR,
            life: rand(0.38, 0.52),
          });
        }
      }
      begin();
    },
    /** Runs `then` after `ms`, unless the movement it belongs to is ended first. */
    after(ms: number, then: () => void) {
      timers.push(window.setTimeout(then, ms));
    },
    /** Forgets what was still to be thrown. */
    settle() {
      timers.forEach((t) => window.clearTimeout(t));
      timers = [];
    },
    stop() {
      timers.forEach((t) => window.clearTimeout(t));
      cancelAnimationFrame(frame);
      document.removeEventListener("visibilitychange", seenAgain);
      flecks = [];
      falling = false;
    },
  };
}
