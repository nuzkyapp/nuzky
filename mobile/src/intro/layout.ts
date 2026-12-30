import { liquidGlass } from '../theme';
import type { Step } from '../intro';
import type { Rect } from './motion';

/** What the captions step shows: the words waiting, or why they are not there yet. */
export type Coming = 'words' | 'coming';

export const DOCK = 62;
export const SPLIT = 52;
/** Between the timeline and Split, which the playhead runs through. */
export const STEM = 20;
export const PILL = 64;
export const COMPOSER = 94;
export const STOP = 56;
export const STOP_WORDS = 38;
export const TILES = 76;
export const BUTTON = 52;
export const STEPS = 96;
const PLAY = 48;
const GAP = 10;
const GROUND_PAD = 6;
const BAR = 46;
const TITLE = 27;
const WHY = 20;
/** The small preview beside the words. */
const SIDE = { width: 108, height: 192, wide: 150 };
const RULER = 26;
/** How tall the main track stands through the whole intro, so nothing on it changes size from step to step. */
const MAIN = { tall: 104, wide: 150, short: 24 };
/** The lane of the captions that wait, over the main track. */
export const CAPTION_ROOM = 40;

export type Stage = {
  /** Where the video stands on the screen. */
  video: Rect;
  /** How much of the screen is over the timeline. */
  head: number;
  /** The main track's height. */
  main: number;
  /** The list of pauses takes the timeline's place. */
  listed: boolean;
  /** The video is small and the words stand beside it. */
  side: boolean;
  /** What the bottom keeps free under its last button. */
  foot: number;
  /** Where the row with Play stands, over the words. */
  play: number;
};

/** The room the timeline has, the same at every step. */
export const lanesOf = (main: number) => RULER + main + CAPTION_ROOM + GROUND_PAD;

/** Where everything of a step stands. What is under the timeline keeps the design's heights, and the preview takes the rest. */
export function stageOf(
  step: Step,
  coming: Coming,
  byAi: boolean,
  screen: { width: number; height: number; top: number; bottom: number },
  aspect: number,
): Stage {
  const { width, height, top, bottom } = screen;
  const dockFoot = liquidGlass ? Math.max(bottom - 8, 12) : bottom;
  const buttonFoot = liquidGlass ? dockFoot : bottom + 12;
  const wide = aspect > 1;
  const main = (wide ? MAIN.wide : MAIN.tall) - (height - top - bottom < 700 ? MAIN.short : 0);
  const listed = step === 'rest' && !byAi;
  if (listed || (step === 'captions' && coming === 'coming')) {
    const across = Math.min(SIDE.wide, SIDE.height * aspect);
    const video = { left: 16, top: top + BAR + 12, width: across, height: across / aspect };
    const head = top + BAR + 12 + SIDE.height + 8 + (listed ? 0 : 76);
    return { video, head, side: true, main, listed, foot: dockFoot, play: 0 };
  }
  const [room, under, foot, words] = {
    listening: [0, GAP - 2 + PILL, buttonFoot, TITLE + WHY],
    split: [0, STEM + SPLIT, buttonFoot, TITLE + WHY],
    none: [0, STEM + SPLIT, buttonFoot, TITLE + WHY],
    delete: [0, STEM + DOCK, dockFoot, TITLE + WHY],
    rest: [0, GAP + COMPOSER + 8 + DOCK, dockFoot, TITLE + WHY],
    working: [0, 8 + STOP + 8 + STOP_WORDS + 6 + DOCK, dockFoot, STEPS - 12],
    captions: [CAPTION_ROOM, GAP + TILES + GAP + DOCK, dockFoot, TITLE],
    whole: [0, GAP + DOCK, dockFoot, WHY],
  }[step];
  const chin = GAP + PLAY + 12 + words + 11;
  const ground = GROUND_PAD + RULER + main + room + under + foot;
  const tallest = height - ground - chin - top - BAR - GAP;
  const fits = Math.min(tallest, (width - 32) / aspect);
  const videoWidth = fits * aspect;
  return {
    video: { left: (width - videoWidth) / 2, top: top + BAR + GAP + (tallest - fits) / 2, width: videoWidth, height: fits },
    head: height - ground,
    side: false,
    main,
    listed,
    foot,
    play: height - ground - chin + GAP,
  };
}
