import { Platform } from 'react-native';

import { contentOf, middleOf, type Whole } from '../layout';

export type Rect = { left: number; top: number; width: number; height: number };

/** Where the preview's own buttons are: beside the video, in a row with some at each end, or in a column. */
type ButtonPlaces = { kind: 'beside' } | ({ kind: 'row' } & Rect) | { kind: 'column'; left: number; bottom: number };

export type Places = {
  /** The project's name, in the middle of its room or at its start. */
  title: (Rect & { middle: boolean }) | null;
  /** The room of the video, which lies in its middle. */
  video: Rect;
  buttons: ButtonPlaces | null;
  transport: Rect | null;
  /** All the lanes, or only a strip of the main track. */
  timeline: (Rect & { strip: boolean }) | null;
  panel: Rect | null;
  /** The panel is a page of its own, without glass around it. */
  page: boolean;
  /** The whole video as a strip, under it while the Transcript has the other page. */
  film: Rect | null;
  /** The tools along the bottom. */
  dock: Rect | null;
  /** The script beside the video while a voiceover is recorded. */
  script: Rect | null;
};

/** What stands beside the video: nothing, a panel, or the Transcript, which may have a page for itself. */
export type Open = 'nothing' | 'panel' | 'words';

const TRANSPORT = 44;
const STRIP = 38;
/** The buttons of the preview are 44 pt to press and 34 pt to see. */
const TARGET = 44;
const SEEN = (TARGET - 34) / 2;
/** What the buttons beside the video take at each side of it. */
const BESIDE = 64;
/** What the words of a text and its tabs need over the keyboard. */
const TYPING = 108;
/** The least a panel needs between the fold and the keyboard: the words of a text and its tabs. */
const LEAST_TYPED = 90;
/** The panel of a voiceover that is being recorded, without its script, and the script in it where none stands beside the
 * video. */
const RECORDING = 164;
const SCRIPT = 110;
/** The least the video keeps over a panel with the keyboard under it. */
const LEAST_VIDEO = 120;

const ANDROID = Platform.OS === 'android';
/** The least height of a panel that is more than the words of a text over the keyboard. */
const LEAST_PANEL = 200;

export const isWide = (aspect: number) => aspect > 1.1;

type Given = {
  whole: Whole;
  /** The width of the video over its height. */
  aspect: number;
  open: Open;
  /** How much of the window's bottom the keyboard covers. */
  keyboard: number;
  /** Only the words of a text are typed, so the panel needs no more than them. */
  words: boolean;
  /** A voiceover is being recorded. */
  reading?: boolean;
};

/** Where every part of the editor lies beside or under the edge with the controls. */
export function placesOf(given: Given): Places {
  const { layout } = given.whole;
  const content = contentOf(given.whole);
  if (layout === 'stacked') return stacked(given);
  if (ANDROID) return betweenBars(given, content);
  const places = (layout === 'pages' ? pages : layout === 'sideways' ? sideways : page)(given, content.width);
  return content.left ? moved(places, content.left) : places;
}

/** Android's status bar lies over the window and its navigation under it, so two pages stand between them. */
function betweenBars(given: Given, { left, width }: { left: number; width: number }): Places {
  const { whole, keyboard } = given;
  const { top, bottom } = whole.insets;
  const between = { ...given, whole: { ...whole, height: whole.height - top - bottom }, keyboard: Math.max(0, keyboard - bottom) };
  const places = moved(pages(between, width), left, top);
  const { buttons } = places;
  return buttons?.kind === 'column' ? { ...places, buttons: { ...buttons, bottom: buttons.bottom + bottom } } : places;
}

function moved(places: Places, by: number, down = 0): Places {
  const at = <T extends { left: number; top?: number }>(rect: T): T => ({
    ...rect,
    left: rect.left + by,
    ...(rect.top !== undefined && { top: rect.top + down }),
  });
  const { title, video, buttons, transport, timeline, panel, film } = places;
  return {
    ...places,
    title: title && at(title),
    video: at(video),
    buttons: buttons && (buttons.kind === 'beside' ? buttons : at(buttons)),
    transport: transport && at(transport),
    timeline: timeline && at(timeline),
    panel: panel && at(panel),
    film: film && at(film),
  };
}

const NONE: Omit<Places, 'video'> = {
  title: null,
  buttons: null,
  transport: null,
  timeline: null,
  panel: null,
  page: false,
  film: null,
  dock: null,
  script: null,
};

/** The video over the panel over the keyboard, with nothing else. */
function typed(width: number, height: number, top: number, panel: number): Places {
  const from = Math.max(top + LEAST_VIDEO + 8, height - 8 - panel);
  return {
    ...NONE,
    video: { left: 8, top, width: width - 16, height: from - 8 - top },
    panel: { left: 8, top: from, width: width - 16, height: height - 8 - from },
  };
}

function page({ whole: { height }, aspect, open, keyboard, words }: Given, width: number): Places {
  const wide = isWide(aspect);
  if (keyboard && open !== 'nothing') return typed(width, height - keyboard, 16, words ? TYPING : 268);
  const title = { left: 8, top: 8, width: width - 16, height: 30, middle: true };
  const top = wide ? 46 : 40;
  const across = width - 16;
  const tall = wide ? across / aspect : open === 'nothing' ? height - 294 : 250;
  const video = { left: 8, top, width: across, height: tall };
  const under = top + tall + 8;
  const row = { left: 14, width: width - 28, height: TRANSPORT };
  if (open !== 'nothing') {
    const strip = under + TRANSPORT + 8;
    const from = strip + STRIP + 8;
    return {
      ...NONE,
      title,
      video,
      buttons: { kind: 'beside' },
      transport: { ...row, top: under },
      timeline: { left: 0, top: strip, width, height: STRIP, strip: true },
      panel: { left: 8, top: from, width: across, height: height - 14 - from },
    };
  }
  const play = under + (wide ? 48 : 0);
  const lanes = play + (wide ? 56 : 52);
  return {
    ...NONE,
    title,
    video,
    buttons: wide ? { kind: 'row', left: 14 - SEEN, top: top + tall + 10 - SEEN, width: width - 28 + 2 * SEEN, height: TARGET } : { kind: 'beside' },
    transport: { ...row, top: play },
    timeline: { left: 0, top: lanes, width, height: height - lanes, strip: false },
  };
}

function sideways({ whole: { height }, aspect, open, keyboard, words }: Given, width: number): Places {
  if (isWide(aspect)) {
    if (open === 'nothing') {
      const across = Math.min(width - 180, 221 * aspect);
      const tall = across / aspect;
      const left = (width - across) / 2;
      const room = Math.max(across, 340);
      return {
        ...NONE,
        title: { left: 90, top: 4, width: width - 180, height: 18, middle: true },
        video: { left: left - BESIDE, top: 26 + (221 - tall) / 2, width: across + 2 * BESIDE, height: tall },
        buttons: { kind: 'beside' },
        transport: { left: (width - room) / 2, top: 256, width: room, height: TRANSPORT },
        timeline: { left: 0, top: 308, width, height: height - 308, strip: false },
      };
    }
    const across = 284;
    const panel = { left: 316, top: 14, width: width - 322, height: 214 };
    const video = { left: 20, top: 14, width: across, height: 160 };
    if (keyboard) return { ...NONE, video: { ...video, height: Math.min(160, height - keyboard - 28) }, panel: { ...panel, height: height - keyboard - 22 } };
    if (open === 'words')
      return {
        ...NONE,
        video,
        transport: { left: 20, top: 184, width: across, height: TRANSPORT },
        timeline: { left: 0, top: 240, width: 308, height: height - 240, strip: false },
        panel: { ...panel, height: height - 28 },
      };
    return {
      ...NONE,
      video,
      transport: { left: 20, top: 184, width: across, height: TRANSPORT },
      timeline: { left: 0, top: 240, width, height: height - 240, strip: false },
      panel,
    };
  }
  const whole = aspect < 0.7;
  const tall = whole ? height - 28 : Math.min(338, 300 / aspect);
  const across = tall * aspect;
  const video = { left: 16, top: 14, width: across, height: tall };
  const from = 16 + across + (whole ? 14 : 10);
  if (open !== 'nothing') {
    const panel = { left: from, top: 14, width: width - from - 6 };
    if (keyboard) {
      const room = height - keyboard - 22;
      return { ...NONE, video: { ...video, height: Math.min(tall, room) }, panel: { ...panel, height: words ? Math.min(room, TYPING) : room } };
    }
    const strip = height - 34 - STRIP;
    const play = strip - 8 - TRANSPORT;
    return {
      ...NONE,
      video,
      transport: whole ? { left: from + 8, top: play, width: width - from - 18, height: TRANSPORT } : { left: 16, top: 14 + tall + 14, width: across, height: TRANSPORT },
      timeline: { left: from, top: strip, width: width - from, height: STRIP, strip: true },
      panel: { ...panel, height: (whole ? play : strip) - 8 - 14 },
    };
  }
  const left = from + 8;
  const beside = { left, width: width - 10 - left };
  const play = whole ? { ...beside, top: 100 } : { left: 16, top: 14 + tall + 14, width: across };
  const lanes = whole ? 160 : 100;
  return {
    ...NONE,
    title: { ...beside, top: 12, height: 28, middle: false },
    video,
    buttons: { kind: 'row', left: left - SEEN, top: 50 - SEEN, width: beside.width + 2 * SEEN, height: TARGET },
    transport: { ...play, height: TRANSPORT },
    timeline: { left: from, top: lanes, width: width - from, height: height - lanes, strip: false },
  };
}

function pages({ whole, aspect, open, keyboard }: Given, width: number): Places {
  const { height } = whole;
  /** The fold, from where the content starts: with the edge at the left the left page is the narrow one. */
  const fold = middleOf(whole);
  const middle = fold.from - contentOf(whole).left;
  const right = fold.to - contentOf(whole).left;
  const own = { left: right + 17, width: width - right - 25 };
  const row = { left: own.left + 6, width: own.width - 12 };
  const top = 54;
  const end = keyboard ? height - keyboard - 8 : Infinity;
  const transport = { ...row, top: height - 231, height: TRANSPORT };
  const title = { ...row, top: 16, height: 30, middle: false };
  const shown = keyboard ? height - keyboard - 28 : height - 40;

  if (open === 'words') {
    /** On a nearly square window the video needs the room at its other side too. */
    const room = { left: 64, top: 20, width: middle - (ANDROID ? 81 : 128), height: Math.min(shown, height - 169) };
    return {
      ...NONE,
      title,
      video: room,
      buttons: { kind: 'column', left: 16 - SEEN, bottom: 130 },
      film: { left: 30, top: height - 131, width: middle - 61, height: 30 },
      transport: { left: 30, top: height - 87, width: middle - 61, height: TRANSPORT },
      panel: { left: right, top: 0, width: width - right, height },
      page: true,
    };
  }
  if (isWide(aspect)) {
    const lanes = { left: 0, width, strip: false };
    if (open === 'nothing') {
      const tall = ANDROID ? Math.min(height - 277, (width - 144) / aspect) : height - 277;
      const under = 18 + tall;
      return {
        ...NONE,
        title: { left: 85, top: under + 28, width: middle - 95, height: TRANSPORT, middle: false },
        video: { left: 72, top: 18, width: width - 144, height: tall },
        buttons: { kind: 'column', left: 28 - SEEN, bottom: height - 18 - tall - SEEN },
        transport: { ...transport, top: under + 28 },
        timeline: { ...lanes, top: under + 80, height: height - under - 80 },
      };
    }
    const across = middle - 37;
    const tall = Math.min(across / aspect, shown - 34);
    const play = top + tall + 5;
    /** Under a panel as tall as beside a vertical video, as long as the lanes keep what they have there. */
    const from = Math.max(play + 60, Math.min(20 + height - 297 + 16, height - 179));
    return {
      ...NONE,
      title: { left: 16, top: 16, width: across, height: 30, middle: true },
      video: { left: 16, top, width: across, height: tall },
      buttons: { kind: 'row', left: 16 - SEEN, top: play, width: across + 2 * SEEN, height: TARGET },
      transport: { left: 62, top: play, width: across - 92, height: TRANSPORT },
      timeline: { ...lanes, top: from, height: height - from },
      panel: { ...own, top: 20, height: Math.min(from - 36, end - 20) },
    };
  }
  const column = (height - 40) * aspect <= middle - 120;
  const video = column
    ? { left: 64, top: 20, width: middle - 121, height: shown }
    : { left: 16, top: 20, width: middle - 39, height: Math.min(shown, height - 124) };
  return {
    ...NONE,
    title,
    video,
    buttons: column
      ? { kind: 'column', left: 16 - SEEN, bottom: 35 - SEEN }
      : { kind: 'row', left: 16 - SEEN, top: height - 89 - SEEN, width: middle - 39 + 2 * SEEN, height: TARGET },
    transport,
    timeline: { left: right, top: height - 179, width: width - right, height: 179, strip: false },
    panel: { ...own, top, height: Math.min(height - 297, end - top) },
  };
}

function stacked({ whole: { width, height, insets, fold: across }, aspect, open, keyboard, words, reading }: Given): Places {
  const head = ANDROID ? insets.top + 8 : 22;
  const foot = ANDROID ? insets.bottom + 70 : 87;
  const above = across?.across ? across.top : height / 2;
  const fold = across?.across ? across.top + across.height : height / 2;
  const title = { left: 84, top: head, width: 320, height: 48, middle: false };
  const video = { left: 18, top: head + 62, width: width - 36, height: above - 35 - head - 62 };
  const from = fold + 28;
  /** With the keyboard over the lower half of Android's short window, the panel stands beside the video over the fold. */
  if (ANDROID && keyboard && open !== 'nothing' && height - keyboard - fold - 28 < (words ? TYPING : LEAST_PANEL)) {
    const half = (width - 48) / 2;
    return { ...NONE, title, video: { ...video, width: half }, panel: { left: 30 + half, top: video.top, width: half, height: video.height + 19 } };
  }
  if (keyboard && open !== 'nothing') {
    const end = height - keyboard - 8;
    const room = end - fold - 20;
    const panel = { left: 12, width: width - 24 };
    if (room >= LEAST_TYPED) return { ...NONE, title, video, panel: { ...panel, top: fold + 20, height: room } };
    // Half-folded, the keyboard takes the whole lower half.
    const from = Math.max(video.top + LEAST_VIDEO + 8, end - (words ? TYPING : 200));
    return { ...NONE, title, video: { ...video, height: from - 8 - video.top }, panel: { ...panel, top: from, height: end - from } };
  }
  if (reading) {
    /** Android's short lower half has no room for the script over Stop. */
    const beside = !isWide(aspect) || (ANDROID && height - insets.bottom - from < RECORDING + SCRIPT + 120);
    const across = Math.min(300, video.height * aspect);
    const tall = RECORDING + (beside ? 0 : SCRIPT);
    const lanes = from + tall + 12;
    return {
      ...NONE,
      title,
      video: beside ? { ...video, left: 36, width: across } : video,
      script: beside ? { left: 36 + across + 36, top: video.top, width: width - across - 109, height: video.height } : null,
      panel: { left: 12, top: from, width: width - 24, height: tall },
      timeline: { left: 0, top: lanes, width, height: height - lanes, strip: false },
    };
  }
  const dock = { left: 20, top: height - foot, width: width - 40, height: 62 };
  const shared = {
    title,
    video,
    buttons: { kind: 'row', left: 20 - SEEN, top: from, width: width - 40 + 2 * SEEN, height: TARGET } as const,
    transport: { left: 158, top: from, width: width - 316, height: TRANSPORT },
    dock,
  };
  if (open === 'nothing') return { ...NONE, ...shared, timeline: { left: 0, top: from + 60, width, height: height - from - 60, strip: false } };
  const panel = from + TRANSPORT + 8;
  return {
    ...NONE,
    ...shared,
    panel: { left: 12, top: panel, width: width - 24, height: dock.top - 8 - panel },
  };
}
