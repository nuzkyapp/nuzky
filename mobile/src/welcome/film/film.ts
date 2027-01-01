import type { ExpoWebGLRenderingContext as GL } from 'expo-gl';

import take from '../../../assets/welcome/take.json';
import { link, picture, target, type Program } from './gl';
import { Clock, Moving, clamp, glide, heavy, mix, soft, speedUp } from './motion';
import { Quads, SPRITES } from './quads';
import { FAR, NEAR, PAPER, PIECE, RECT, SPRITE, SPRITE_VERTEX } from './shaders';
import { Snow } from './snow';

/** The pictures the film is made of, in the order `Film` takes them. */
export const PICTURES = [
  require('../../../assets/welcome/sky.png'),
  require('../../../assets/welcome/drop.jpg'),
  require('../../../assets/welcome/drop-mask.jpg'),
  require('../../../assets/welcome/sprites.jpg'),
  require('../../../assets/welcome/sprites-mask.jpg'),
] as number[];

/** The take is drawn in units of its design, a screen of 390 by 844. */
const HEIGHT = 844;
const MIDDLE = 195;
/** The least of the take's width that covers a screen without its edges showing. */
const WIDEST = 450;
/** How much of what a low screen has no room for goes from the top, as the words under the last rider need theirs. */
const FROM_TOP = 0.8;
/** The least of the take over the first cut, so the scissors show on a screen that is wider than tall. */
const OVER_CUT = 50;
/** Where the take is cut, from the first question to the last. */
const CUTS = [222, 368, 510, 632];
const EDGES = [0, ...CUTS, HEIGHT];
/** Half of the space between two clips of the finished take, and the clips' corners. */
const TRIM = 2;
const CLIP_CORNER = 10;
const GAP_CORNER = 22;
const BEHIND = [0.0235, 0.0235, 0.0275] as const;
const LINE = [1, 0.345, 0.216] as const;

/** Where the scissors cut while they wait at the edge, and what of their picture lies before that point. */
const REST = 23;
const BLADES = 173;
const SCREW = { x: 139.5, y: 69.2 };
/** How far the scissors go between two snips, and how far their blades turn to close. */
const SNIP = 64;
const CLOSED = 0.112;

const RIDERS = (['takeoff', 'grab', 'method', 'descent', 'landed'] as const).map((name) => {
  const s = take.sprites[name];
  return { name, x: s.cx, y: s.cy, ox: s.ox, oy: s.oy, foot: s.h - s.oy - 6, turn: (-s.rot * Math.PI) / 180 };
});
const LANDED = RIDERS.length - 1;
/** When the rider reaches each pose, in seconds from the opening's start; how the way there bends and how far it turns. */
const HOPS = [
  { at: 0.72, bend: -10, spin: 0.5 },
  { at: 1.06, bend: 34, spin: 0.75 },
  { at: 1.38, bend: -26, spin: 1.05 },
  { at: 1.68, bend: 30, spin: -0.8 },
  { at: 1.96, bend: -14, spin: 0.55 },
];
const ENTRY = { at: 0.2, x: -96, y: 6, turn: -0.9 };
const SLIDE = { x: 30, y: -3, s: 0.42 };
const SHUTTER = 1 / 42;
const SMEAR = 7;
const SETTLED = 2.35;
/** ONE TAKE turns into NICE CUT a letter after the other: the old one sinks and fades, the new one rises from where it
 * went, as the letters came in the opening. In milliseconds, and how deep in the take's units. */
const TURN = { apart: 35, sinks: 200, rises: 280, overlap: 80, deep: 130 };
const TURNS_MS = 6 * TURN.apart + TURN.sinks - TURN.overlap + TURN.rises;
const RESTS_MS = 200;
/** The clouds of the fan at the start: how far on its way the board is, and how big each is. */
const FAN = [
  { on: 0, size: 110 },
  { on: 0.31, size: 94 },
  { on: 0.56, size: 78 },
  { on: 0.76, size: 62 },
  { on: 0.9, size: 46 },
  { on: 1, size: 30 },
].map(({ on, size }) => ({ at: 0.44 + 0.26 * on, size }));
/** How far past the edge the scissors' handles fly once the cut is done, and in what time. */
const PAST = 60;
const HANDLES = 152;
const FLY_MS = 160;
/** How long the old question has to itself before the picture closes over it. */
const CLOSES_AFTER_MS = 70;
/** The most a rider leans with the paper they stand on. */
const LEAN = (12 * Math.PI) / 180;
const BOARD = 60;
const RISE = { ONE: 0.36, TAKE: 0.92 } as Record<string, number>;

const LETTERS = take.letters.map((letter) => {
  const row = letter.word === 'ONE' || letter.word === 'NICE' ? 0 : 1;
  const same = take.letters.filter((other) => other.word === letter.word);
  const s = SPRITES[letter.sprite];
  const before = row === 0 ? 0 : letter.word === 'TAKE' ? 3 : 4;
  return { ...letter, row, order: same.indexOf(letter), n: before + same.indexOf(letter), old: letter.word === 'ONE' || letter.word === 'TAKE', w: s.w, h: s.h };
});

export type Stage = {
  width: number;
  height: number;
  /** The status bar's height. */
  top: number;
  /** Where the picture parts for each question: the gap's top and bottom on the screen. */
  gaps: [number, number][];
};

export type Sounds = {
  snip: () => void;
  parted: () => void;
  shut: (clip: number) => void;
  landed: () => void;
  /** The letters say NICE CUT, and did for a moment. */
  turned: () => void;
};

/**
 * The take of setup on the phone: one jump filmed in one go, which the person cuts. Step 0 is the whole take with the
 * scissors, 1 to 4 a question in the gap of a cut, 5 the finished take in five clips.
 */
export class Film {
  readonly clock = new Clock();
  step = 0;
  /** Without breathing, snow and the way there: the person asked the system for less motion. */
  calm = false;
  private stage: Stage = { width: 390, height: HEIGHT, top: 54, gaps: [] };
  private scale = 1;
  /** Of the surface. expo-gl names its size only from the start, also once the window has another one. */
  private density = 1;
  private cropped = 0;
  private left = 0;

  private opening = -1;
  private flown = SETTLED + 1;
  private snows = new Snow(30);
  private crumbs = new Snow();
  private jolt = this.moving(0);
  private bump = this.moving(1);
  private nice = this.moving(0);
  private nudges = RIDERS.map(() => this.moving(0));

  private cut = 0;
  private up = this.moving(0);
  private down = this.moving(0);
  private done = this.moving(0);
  private shade = this.moving(0);
  private flash = this.moving(0);
  private lit = this.moving(0);
  /** How far the paper is cut, in points from the side the scissors came from. */
  private tip = this.moving(REST);
  private tools = this.moving(0);
  private hint = this.moving(0);
  private side: 1 | -1 = 1;
  private held = false;
  private snips = 0;
  private crumbled = REST;

  private pieces = false;
  private spread = CUTS.map(() => this.moving(0));
  private trim = this.moving(0);
  private zoom = this.moving(0);

  private gl: GL | null = null;
  private far!: Program;
  private near!: Program;
  private sprites!: Program;
  private paper!: Program;
  private piece!: Program;
  private corners!: WebGLBuffer;
  private quads!: Quads;
  private pictures: WebGLTexture[] = [];
  private take!: { image: WebGLTexture; frame: WebGLFramebuffer };
  private sized = '';

  constructor(private sounds: Sounds) {}

  private moving(value: number) {
    return new Moving(this.clock, value);
  }

  /** Takes a new surface: the first one, or another after the app came back. */
  attach(gl: GL, files: string[]) {
    this.far = link(gl, RECT, FAR, ['a_corner']);
    this.near = link(gl, RECT, NEAR, ['a_corner']);
    this.paper = link(gl, RECT, PAPER, ['a_corner']);
    this.piece = link(gl, RECT, PIECE, ['a_corner']);
    this.sprites = link(gl, SPRITE_VERTEX, SPRITE, ['a_at', 'a_uv', 'a_colour', 'a_tint']);
    this.corners = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, this.corners);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
    this.quads = new Quads(gl);
    this.pictures = files.map((file) => picture(gl, file));
    this.sized = '';
    this.density = gl.drawingBufferWidth / this.stage.width;
    this.gl = gl;
  }

  /** Draws everything there is once and waits for it, so that nothing is loaded while the film runs. */
  warm() {
    const { gl } = this;
    if (!gl) return;
    const { pieces, flown } = this;
    this.flown = SETTLED + 1;
    this.pieces = true;
    this.draw(false);
    this.pieces = false;
    this.tools.set(1);
    this.draw(false);
    this.tools.set(0);
    this.pieces = pieces;
    this.flown = flown;
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
  }

  /** Returns once what was sent to be drawn is taken over. */
  wait() {
    this.gl?.getError();
  }

  detach() {
    this.gl = null;
  }

  place(stage: Stage) {
    this.stage = stage;
    this.scale = Math.max(stage.height / HEIGHT, stage.width / WIDEST);
    this.cropped = Math.min((HEIGHT - stage.height / this.scale) * FROM_TOP, CUTS[0] - OVER_CUT);
    this.left = MIDDLE - stage.width / this.scale / 2;
    if (this.step >= 1 && this.step <= 4 && !this.clock.busy) this.part(this.step, 0);
  }

  /** Where a height of the take lies on the screen. */
  y(unit: number) {
    return (unit - this.cropped) * this.scale;
  }

  get busy() {
    return this.clock.busy || this.opening >= 0 || this.held;
  }

  get moves() {
    return this.busy || !this.calm;
  }

  /** Plays the jump from the dark, and then lays the scissors at the first cut. */
  open() {
    this.step = 0;
    this.opening = this.clock.now;
    this.flown = 0;
    this.lit.set(0);
    this.lit.to(1, 700, soft, 40);
    this.tools.set(0);
    this.clock.after(2250, () => this.tools.to(1, 620));
  }

  /** The end of whatever is under way; a tap or a button never waits for it. */
  settle() {
    const cutShort = this.opening >= 0 && this.flown < SETTLED;
    this.opening = -1;
    this.flown = SETTLED + 1;
    this.clock.settle();
    this.lit.set(1);
    if (cutShort) this.snows.clear();
  }

  /** Shows a step without the way to it. */
  show(step: number) {
    this.settle();
    this.step = step;
    this.pieces = step === 5;
    this.nice.set(step === 5 ? 1 : 0);
    this.trim.set(step === 5 ? 1 : 0);
    if (step === 5) this.sounds.turned();
    this.zoom.set(0);
    this.done.set(step === 0 ? 0 : 1);
    this.tip.set(REST);
    this.crumbled = REST;
    this.tools.set(step === 0 ? 1 : 0);
    this.side = 1;
    this.shade.set(step >= 2 && step <= 4 ? 1 : 0);
    this.up.set(0);
    this.down.set(0);
    if (step >= 1 && step <= 4) this.part(step, 0);
  }

  /** Goes on to a step, or back to one. */
  go(step: number) {
    this.settle();
    const from = this.step;
    this.step = step;
    if (step === 0) return this.backToScissors();
    if (from === 0) return this.finishCut(true);
    if (step === 5) return this.finale();
    const closing = this.close(from);
    this.clock.after(closing, () => {
      this.pieces = false;
      this.trim.set(0);
      this.nice.set(0);
      this.part(step, 300);
    });
  }

  private close(from: number) {
    if (from === 5) return 0;
    this.up.to(0, 210, soft, CLOSES_AFTER_MS);
    this.down.to(0, 210, soft, CLOSES_AFTER_MS);
    this.shade.to(0, 160, soft, CLOSES_AFTER_MS);
    return CLOSES_AFTER_MS + 214;
  }

  /** The picture parts at the cut of question `step`. */
  private part(step: number, ms: number) {
    const cut = this.y(CUTS[step - 1]);
    const [top, bottom] = this.stage.gaps[step - 1] ?? [cut, cut];
    this.cut = cut;
    this.done.set(1);
    if (ms === 0) {
      this.up.set(cut - top);
      this.down.set(bottom - cut);
      return;
    }
    this.up.set(0);
    this.down.set(0);
    this.spark();
    this.up.to(cut - top, ms + 60, glide, 50);
    this.down.to(bottom - cut, ms + 60, glide, 50);
    this.shade.to(step >= 2 ? 1 : 0, 260, soft, 60);
    for (const i of [step - 1, step]) {
      this.nudges[i].set(1);
      this.nudges[i].to(0, 620, glide, 40);
    }
    this.dust();
    this.sounds.parted();
  }

  /** A hairline of light runs down the cut. */
  private spark() {
    this.flash.set(0);
    this.flash.to(1.7, 130, (x) => x);
  }

  /** Crumbs off both edges while they part. */
  private dust() {
    if (this.calm) return;
    const { width } = this.stage;
    for (const ms of [20, 45, 70])
      this.clock.after(ms, () => {
        this.crumbs.crumbs(width / 2, this.cut - this.up.value, width, 4, -420);
        this.crumbs.crumbs(width / 2, this.cut + this.down.value, width, 4, 760);
      });
  }

  private backToScissors() {
    const closing = this.close(this.pieces ? 5 : 1);
    this.clock.after(closing, () => {
      this.pieces = false;
      this.trim.set(0);
      this.nice.set(0);
      this.done.set(0);
      this.tip.set(REST);
      this.crumbled = REST;
      this.side = 1;
      this.tools.set(0);
      this.tools.to(1, 520);
    });
  }

  /** The last answer: the take closes, its clips snap shut one after another, and the letters turn on the last beat. */
  private finale() {
    const closing = this.close(4);
    this.clock.after(closing, () => {
      this.pieces = true;
      this.trim.set(0);
      this.trim.to(1, 150, soft);
      for (const gap of this.spread) {
        gap.set(0);
        gap.to(1, 210, glide);
      }
      this.spread.forEach((gap, i) =>
        this.clock.after(250 + i * 150, () => {
          gap.to(0, 190, (x) => 1 - (1 - speedUp(x)));
          this.clock.after(186, () => {
            this.sounds.shut(i);
            this.jolt.set(1);
            this.jolt.to(0, 220, soft);
            if (i === CUTS.length - 1) this.cheer();
          });
        }),
      );
    });
  }

  private cheer() {
    this.nice.to(1, TURNS_MS, (x) => x);
    this.clock.after(TURNS_MS + RESTS_MS, this.sounds.turned);
    this.bump.set(0);
    this.bump.to(1, 760, heavy);
    const { x, y, foot } = RIDERS[LANDED];
    this.snows.splash(x, y + foot, 84, 0.9);
    this.sounds.landed();
  }

  /** The last clip grows over the whole screen, which becomes the editor. */
  leave() {
    this.settle();
    this.zoom.to(1, 360);
  }

  /** The finger takes the scissors, on its way right (1) or left (-1). */
  grab(side: 1 | -1) {
    this.settle();
    this.hint.set(0);
    this.held = true;
    if (this.side !== side) {
      this.side = side;
      this.crumbled = REST;
      this.tools.set(0.2);
      this.tools.to(1, 160);
    }
  }

  /** The scissors follow the finger, which moved `dx` since it took them. */
  drag(dx: number) {
    const { width } = this.stage;
    const tip = clamp(REST + dx, REST, width + 60);
    this.tip.set(tip);
    const snips = Math.floor(tip / SNIP + 0.5);
    if (snips !== this.snips) {
      if (snips > this.snips) this.sounds.snip();
      this.snips = snips;
    }
    while (this.crumbled + 15 < tip) {
      this.crumbled += 15;
      const open = this.opened() / 2;
      const at = this.side > 0 ? this.crumbled : width - this.crumbled;
      if (!this.calm) this.crumbs.crumbs(at, this.y(CUTS[0]) - open * 0.06, 14, 1, 0, 4);
    }
  }

  /** Before the middle the paper closes again; behind it the cut finishes by itself. Answers whether it does. */
  release() {
    this.held = false;
    const finishes = this.tip.value >= this.stage.width / 2;
    if (finishes) {
      this.step = 1;
      this.finishCut(false);
    } else {
      const far = (this.tip.value - REST) / this.stage.width;
      this.tip.to(REST, 260 + 420 * far, glide);
      this.crumbled = REST;
    }
    return finishes;
  }

  private finishCut(whole: boolean) {
    const { width } = this.stage;
    const cut = this.y(CUTS[0]);
    const [top, bottom] = this.stage.gaps[0];
    const from = this.tip.value;
    const run = whole ? 640 : 40 + 220 * clamp((width - from) / width);
    if (whole) for (let i = 1; i <= 4; i++) this.clock.after((run * i) / 5, this.sounds.snip);
    this.tip.to(Math.max(width, from), run, (x) => x * (0.55 + 0.45 * x));
    this.clock.after(run, () => {
      const open = this.opened() / 2;
      this.cut = cut;
      this.up.set(open);
      this.down.set(open);
      this.parting = true;
      this.tip.to(width + PAST + HANDLES * this.scale, FLY_MS, (x) => x * (0.7 + 0.3 * x));
      this.up.to(cut - top, 430);
      this.down.to(bottom - cut, 430);
      this.done.to(1, 330, soft);
      this.nudges[0].set(0.8);
      this.nudges[1].set(0.8);
      this.nudges[0].to(0, 700);
      this.nudges[1].to(0, 700);
      this.dust();
      this.sounds.parted();
      this.clock.after(440, () => {
        this.parting = false;
        this.tools.set(0);
        this.tip.set(REST);
        this.crumbled = REST;
      });
    });
  }

  private parting = false;

  /** How wide the paper stands open at the side the scissors came from. */
  private opened() {
    const x = clamp((this.tip.value - REST) / (242 - REST), 0, 3);
    return 170 * this.scale * (x < 1 ? 1 - (1 - x) ** 1.7 : 1 + 0.16 * Math.min(x - 1, 1.2));
  }

  tick(ms: number) {
    this.clock.tick(ms);
    const s = ms / 1000;
    if (this.opening >= 0) this.fly((this.clock.now - this.opening) / 1000);
    this.snows.tick(s);
    this.crumbs.tick(s);
  }

  private fly(now: number) {
    const before = this.flown;
    this.flown = now;
    const reached = (at: number) => before < at && now >= at;
    FAN.forEach(({ at, size }, i) => {
      if (!reached(at)) return;
      const p = this.flight(at);
      const turn = Math.atan2(RIDERS[0].y - ENTRY.y, RIDERS[0].x - ENTRY.x);
      this.snows.fan(p.x - 12, p.y + 60, size, turn, i < 4 ? 5 : 4);
    });
    if (reached(HOPS[LANDED].at)) {
      const { x, y, foot } = RIDERS[LANDED];
      this.snows.splash(x - SLIDE.x, y + foot, 84, 1);
      this.jolt.set(1);
      this.jolt.to(0, 460, (t) => 1 - Math.exp(-5 * t) * Math.cos(9 * t) * (1 - t));
      this.bump.set(0);
      this.bump.to(1, 620, heavy);
      this.sounds.landed();
    }
    if (now > SETTLED + 0.6) this.opening = -1;
  }

  /** Where the rider is at a moment of the opening, and in which pose. */
  private flight(now: number) {
    const i = HOPS.findIndex((hop) => now < hop.at);
    if (i < 0) {
      const last = RIDERS[LANDED];
      const t = glide((now - HOPS[LANDED].at) / SLIDE.s);
      return { x: last.x - SLIDE.x * (1 - t), y: last.y + SLIDE.y * (1 - t), turn: 0, pose: LANDED, next: LANDED, blend: 0 };
    }
    const to = RIDERS[i];
    const from = i > 0 ? RIDERS[i - 1] : { ...ENTRY };
    const start = i > 0 ? HOPS[i - 1].at : ENTRY.at;
    const t = clamp((now - start) / (HOPS[i].at - start));
    const e = i === 0 ? t : t - 0.1 * Math.sin(2 * Math.PI * t);
    const end = i === LANDED ? { x: to.x - SLIDE.x, y: to.y + SLIDE.y } : to;
    const { spin, bend } = HOPS[i];
    const arc = 4 * e * (1 - e);
    const x = mix(from.x, end.x, e) + bend * arc;
    const y = mix(from.y, end.y, i === 0 ? e : e * (0.82 + 0.18 * e));
    const pose = i === 0 ? 0 : e < 0.5 ? i - 1 : i;
    const turn = i === 0 ? mix(from.turn, to.turn, e) : e < 0.5 ? from.turn + spin * e : to.turn - spin * (1 - e);
    return { x, y, turn, pose, next: i === 0 ? 0 : i, blend: i === 0 ? 0 : clamp((e - 0.45) / 0.1) };
  }

  /** How far the open paper moves a point of the closed picture, both on the screen, up or down. */
  private bend(x: number, y: number) {
    const { cut, up, down } = this.gap();
    const done = this.done.value;
    const tip = this.tip.value;
    const t = clamp((tip - (this.side > 0 ? x : this.stage.width - x)) / Math.max(tip, 1));
    const upper = y < cut;
    const opened = (upper ? up : down) * mix(t ** 0.8 * soft(clamp(t / 0.16)), 1, done);
    const far = (upper ? 300 : 440) * this.scale;
    const away = Math.abs(cut - y);
    const eases = (reach: number) => soft(clamp(reach / far)) * (1 - done);
    let reach = away;
    for (let i = 0; i < 8; i++) reach = Math.max(0, away - opened * eases(reach));
    return (upper ? -1 : 1) * opened * (1 - eases(reach));
  }

  /** The riders do not bend with the paper: each moves and leans as a whole with the place under the boots. */
  private loose(i: number, x: number, y: number, turn: number, scaleY: number, scaleX: number) {
    const { name, ox, oy, foot } = RIDERS[i];
    const { scale } = this;
    const [bootX, bootY] = [(x - this.left) * scale, this.y(y + foot)];
    const slope = (this.bend(bootX + BOARD * scale, bootY) - this.bend(bootX - BOARD * scale, bootY)) / (2 * BOARD * scale);
    const lean = Math.max(-LEAN, Math.min(LEAN, Math.atan(slope)));
    const up = foot * scale * scaleY;
    const at = { x: bootX + up * Math.sin(lean), y: bootY + this.bend(bootX, bootY) - up * Math.cos(lean) };
    this.quads.sprite(name, at.x, at.y, { originX: ox, originY: oy, turn: turn + lean, scaleX: scale * scaleX, scaleY: scale * scaleY });
  }

  private rider(i: number, x: number, y: number, turn: number, alpha: number, scaleY = 1, scaleX = 1) {
    const { name, ox, oy, foot } = RIDERS[i];
    this.quads.sprite(name, x, y + foot * (1 - scaleY), { originX: ox, originY: oy, turn, alpha, scaleX, scaleY });
  }

  /** `loose` draws them over the open paper, on the screen; else they are part of the picture. */
  private drawRiders(breath: (i: number) => number, loose = false) {
    const now = this.flown;
    RIDERS.forEach((rider, i) => {
      if (now < HOPS[i].at) return;
      const last = i === LANDED;
      const slid = last ? this.flight(now) : null;
      const at = slid ?? rider;
      const born = clamp((now - HOPS[i].at) / 0.3);
      const nudge = this.nudges[i].value;
      const other = i > 0 ? RIDERS[i - 1] : { x: rider.x - 60, y: rider.y - 60 };
      const x = at.x + (other.x - rider.x) * 0.09 * nudge;
      const y = at.y + (other.y - rider.y) * 0.07 * nudge + (last ? 0 : breath(i));
      const pop = last ? 1 : 1 + 0.05 * (1 - glide(born));
      if (last && !loose) {
        this.shadowOfLast();
      }
      const squat = last ? mix(0.88, 1, this.bump.value) : pop;
      const turn = rider.turn - 0.085 * nudge * (i % 2 ? -1 : 1);
      if (loose) this.loose(i, x, y, turn, squat, last ? 2 - squat : pop);
      else this.rider(i, x, y, turn, 1, squat, last ? 2 - squat : pop);
    });
    if (!loose && now >= ENTRY.at && now < HOPS[LANDED].at)
      for (let k = SMEAR; k >= 1; k--) {
        const p = this.flight(now - ((k - 1) / SMEAR) * SHUTTER);
        const weight = 1 / (SMEAR - k + 1);
        if (p.blend < 1) this.rider(p.blend > 0 ? p.next - 1 : p.pose, p.x, p.y, p.turn, weight * (p.blend > 0 ? 1 - p.blend * p.blend : 1));
        if (p.blend > 0) this.rider(p.next, p.x, p.y, p.turn, weight * (p.blend < 1 ? p.blend : 1));
      }
  }

  /** What the last rider leaves on the snow: the board's track and shadow. */
  private shadowOfLast() {
    const at = this.flight(this.flown);
    const since = this.flown - HOPS[LANDED].at;
    this.track(at.x, at.y + RIDERS[LANDED].foot, clamp(since / SLIDE.s));
    this.quads.sprite('shadow', at.x, at.y + RIDERS[LANDED].foot + 1, { width: 169, height: 40, alpha: clamp(since / 0.3) });
  }

  private track(x: number, y: number, t: number) {
    const length = 40 + 105 * glide(t);
    this.quads.sprite('track', x - 58, y + 1, { width: length, height: 11, originX: length, originY: 5.5, turn: 0.025, alpha: 0.85 * t });
  }

  private drawLetters(breath: number) {
    const turning = this.nice.value * TURNS_MS;
    for (const letter of LETTERS) {
      const x = letter.x + letter.w / 2;
      let y = letter.y + letter.h / 2 + breath;
      const sinks = clamp((turning - letter.n * TURN.apart) / TURN.sinks);
      const rises = clamp((turning - letter.n * TURN.apart - TURN.sinks + TURN.overlap) / TURN.rises);
      const alpha = letter.old ? 1 - soft(sinks) : clamp(rises / 0.45);
      if (alpha <= 0) continue;
      y += TURN.deep * (letter.old ? speedUp(sinks) : 1 - glide(rises));
      if (letter.old && this.flown <= SETTLED) {
        const t = (this.flown - RISE[letter.word] - letter.order * 0.075) / (0.86 - letter.row * 0.14 + letter.order * 0.03);
        if (t <= 0) continue;
        y += (690 - letter.y) * (1 - glide(t));
      }
      this.quads.sprite(letter.sprite, x, y, { alpha });
    }
  }

  private rect({ program, at }: Program, x: number, y: number, w: number, h: number, map: readonly number[]) {
    const gl = this.gl!;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.corners);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.uniform4f(at.u_rect, x, y, w, h);
    gl.uniform4f(at.u_map, map[0], map[1], map[2], map[3]);
  }

  private use(program: Program, textures: [string, WebGLTexture][]) {
    const gl = this.gl!;
    gl.useProgram(program.program);
    textures.forEach(([name, image], unit) => {
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, image);
      gl.uniform1i(program.at[name], unit);
    });
  }

  draw(presents = true) {
    const { gl, stage, scale } = this;
    if (!gl) return;
    const width = Math.round(stage.width * this.density);
    const height = Math.round(stage.height * this.density);
    const wide = width;
    const tall = Math.round((width * HEIGHT * scale) / stage.width);
    if (this.sized !== `${wide} ${tall}`) {
      this.take = target(gl, wide, tall);
      this.sized = `${wide} ${tall}`;
    }
    const units = stage.width / scale;
    const map = [2 / units, -2 / HEIGHT, (-2 * this.left) / units - 1, 1];
    const s = this.clock.now / 1000;
    const alive = this.calm ? 0 : clamp((this.flown - SETTLED) * 2);
    const wave = (every: number, phase: number) => alive * 0.5 * (1 - Math.cos((s * 2 * Math.PI) / every + phase));

    gl.bindFramebuffer(gl.FRAMEBUFFER, this.take.frame);
    gl.viewport(0, 0, wide, tall);
    gl.disable(gl.BLEND);
    const flat = !this.pieces && this.done.value === 1 && this.opening < 0;
    if (flat) {
      const from = this.cropped + this.up.value / scale;
      const to = this.cropped + (stage.height - this.down.value) / scale;
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, Math.floor(((HEIGHT - to - 1) / HEIGHT) * tall), wide, Math.ceil(((to - from + 2) / HEIGHT) * tall));
    }
    const jolt = this.jolt.value * (this.calm ? 0 : 1);
    const far = [wave(11, 0) * 1.6, -wave(9, 1) * 0.8 + jolt * 2];
    const cliff = [wave(8, 2) * 2.2, jolt * 3];
    const near = [0, -wave(7, 0.5) * 2 - jolt * 5];
    const [sky, drop, masks, colours, shapes] = this.pictures;
    const layers = (program: Program, from: number) => {
      this.use(program, [['u_sky', sky], ['u_drop', drop], ['u_masks', masks]]);
      gl.uniform2f(program.at.u_far, far[0], far[1]);
      gl.uniform2f(program.at.u_cliff, cliff[0], cliff[1]);
      gl.uniform2f(program.at.u_near, near[0], near[1]);
      this.rect(program, this.left - 1, from, units + 2, HEIGHT - from, map);
    };
    const pictures = () => this.use(this.sprites, [['u_colours', colours], ['u_masks', shapes]]);
    layers(this.far, 0);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    pictures();
    this.drawLetters((wave(10, 1.5) - alive * 0.5) * 1.8);
    this.quads.flush(this.sprites, map);
    layers(this.near, 590);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    pictures();
    const breathes = (i: number) => (wave(6 + i * 0.9, i * 1.3) - alive * 0.5) * 2.6;
    const loose = !this.pieces && this.opening < 0 && this.done.value < 1 && (this.parting || this.opened() > 0.5);
    this.snows.draw(this.quads, true);
    if (loose) this.shadowOfLast();
    else this.drawRiders(breathes);
    this.snows.draw(this.quads);
    this.snows.drawFalling(this.quads, this.calm ? 0 : this.clock.now, this.left, units, HEIGHT, this.calm ? 0 : clamp(this.flown / 1.2));
    this.quads.flush(this.sprites, map);
    if (flat) gl.disable(gl.SCISSOR_TEST);

    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, width, height);
    gl.clearColor(BEHIND[0], BEHIND[1], BEHIND[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const screen = [2 / stage.width, -2 / stage.height, -1, 1];
    if (this.pieces) this.drawPieces(screen);
    else this.drawPaper(screen);
    pictures();
    if (loose) this.drawRiders(breathes, true);
    if (this.tools.value > 0) this.drawTools();
    this.crumbs.draw(this.quads);
    this.quads.flush(this.sprites, screen);
    if (presents) gl.endFrameEXP();
  }

  /** Where the picture is cut now and how far its parts are from there: under the scissors or at a question. */
  private gap() {
    if (this.done.value > 0 || this.parting) return { cut: this.cut, up: this.up.value, down: this.down.value };
    const open = this.opened() / 2;
    return { cut: this.y(CUTS[0]), up: open, down: open };
  }

  private drawPaper(screen: number[]) {
    const { stage, scale, paper } = this;
    const gl = this.gl!;
    const { cut, up, down } = this.gap();
    this.use(paper, [['u_take', this.take.image]]);
    const { at } = paper;
    gl.uniform2f(at.u_size, stage.width, stage.height);
    gl.uniform4f(at.u_source, 1 / stage.width, 1 / (scale * HEIGHT), 0, this.cropped / HEIGHT);
    gl.uniform1f(at.u_cut, cut);
    gl.uniform1f(at.u_tip, this.tip.value);
    gl.uniform1f(at.u_side, this.side);
    gl.uniform1f(at.u_up, up);
    gl.uniform1f(at.u_down, down);
    gl.uniform1f(at.u_done, this.done.value);
    gl.uniform1f(at.u_round, GAP_CORNER * clamp((up + down) / 120) * this.done.value);
    gl.uniform1f(at.u_unit, scale);
    gl.uniform1f(at.u_light, this.lit.value);
    gl.uniform1f(at.u_shade, this.shade.value);
    gl.uniform1f(at.u_shadeEnd, stage.top + 32);
    gl.uniform2f(at.u_flash, this.flash.value, this.flash.run ? 1 : 0);
    this.rect(paper, 0, 0, stage.width, stage.height, screen);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  private drawPieces(screen: number[]) {
    const { stage, scale, piece } = this;
    const gl = this.gl!;
    this.use(piece, [['u_take', this.take.image]]);
    const { at } = piece;
    const trim = TRIM * scale * this.trim.value;
    const grown = this.zoom.value;
    let pushed = 0;
    for (let i = 0; i < EDGES.length - 1; i++) {
      const last = i === EDGES.length - 2;
      if (i > 0) pushed += this.spread[i - 1].value * 40;
      const from = Math.max(0, this.y(EDGES[i])) + (i > 0 ? trim : 0);
      const to = Math.min(stage.height, this.y(EDGES[i + 1])) - (last ? 0 : trim);
      const round = CLIP_CORNER * scale * this.trim.value;
      const v = (y: number) => (y / scale + this.cropped) / HEIGHT;
      const grows = last ? grown : 0;
      const box = [0, mix(from + pushed, 0, grows), stage.width, mix(to - from, stage.height, grows)];
      const crop = (0.5 - (0.5 * (stage.width * (to - from))) / stage.height / stage.width) * grows;
      gl.useProgram(piece.program);
      gl.uniform4f(at.u_source, crop, v(from), 1 - crop, v(to));
      gl.uniform2f(at.u_corners, i > 0 ? round * (1 - grows) : 0, last ? 0 : round);
      gl.uniform1f(at.u_alpha, last ? 1 : 1 - soft(grown * 2));
      this.rect(piece, box[0], box[1], box[2], box[3], screen);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
  }

  /** The dashed line that is still to be cut, and the scissors before it. */
  private drawTools() {
    const { stage, scale, side } = this;
    const { width } = stage;
    const tools = this.tools.value;
    const y = this.y(CUTS[0]);
    const across = (x: number) => (side > 0 ? x : width - x);
    let snipped = this.tip.value / SNIP - REST / SNIP;
    let tip = this.tip.value;
    if (!this.calm && !this.held && !this.clock.busy && this.opening < 0 && this.step === 0) {
      const wait = (this.clock.now % 5200) / 5200;
      const t = clamp((wait - 0.72) / 0.2);
      tip += 13 * scale * Math.sin(Math.PI * t);
      snipped += t > 0 && t < 1 ? t * 2 : 0;
    }
    const closed = 0.5 - 0.5 * Math.cos(2 * Math.PI * snipped);
    const ahead = mix(101, 80, clamp((tip - REST) / 160)) * scale;
    const line = Math.max(tip + ahead, REST + 101 * scale);
    const dash = 9 * scale;
    const every = 17 * scale;
    const reached = width * mix(0, 1.1, soft(clamp(tools * 1.4 - 0.25)));
    for (let x = REST + 101 * scale; x < width; x += every) {
      const from = Math.max(x, line);
      const to = Math.min(x + dash, width, REST + reached);
      if (to <= from) continue;
      this.quads.bar(across((from + to) / 2), y + 0.5, to - from + 1, 3 * scale + 1.4, [0, 0, 0], 0.13);
      this.quads.bar(across((from + to) / 2), y, to - from, 3 * scale, LINE, 1);
    }
    const away = (1 - glide(tools)) * -150 * scale;
    const x = across(tip + away + (SCREW.x - BLADES) * scale);
    const at = y + (SCREW.y - 67) * scale;
    const turn = closed * CLOSED;
    const look = (s: (typeof SPRITES)[string]) => ({ originX: s.ox, originY: s.oy, scaleX: scale * side, scaleY: scale });
    this.quads.sprite('bladeLower', x, at, { ...look(SPRITES.bladeLower), turn: -turn * side });
    this.quads.sprite('bladeUpper', x, at, { ...look(SPRITES.bladeUpper), turn: turn * side });
  }
}
