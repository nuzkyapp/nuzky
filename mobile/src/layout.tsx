import { createContext, useContext, useMemo, useState, type ReactNode } from 'react';
import { PixelRatio, Platform, View, useWindowDimensions, type StyleProp, type ViewStyle } from 'react-native';
import { create } from 'zustand';
import { SafeAreaInsetsContext, SafeAreaProvider, useSafeAreaFrame, useSafeAreaInsets, type EdgeInsets } from 'react-native-safe-area-context';

import { listen, watchHinge } from '../modules/nuzky-engine';

/**
 * How a screen is laid out, chosen by the window and its safe areas, never by the device:
 * `page` is one page with the controls at its side, `sideways` the same one lying down, `pages` two of them beside each
 * other, `stacked` a tall window wide enough for the video over the controls, and `phone` every other window.
 */
export type Layout = 'phone' | 'page' | 'sideways' | 'pages' | 'stacked';
export type Side = 'left' | 'right';

const ANDROID = Platform.OS === 'android';
/** The width of the edge with the controls. Android's status bar stays at the top, so the edge holds only the controls. */
export const RAIL = ANDROID ? 72 : 84;
/** How much wider one side's safe area is where the system keeps its status bar and the controls. A phone held sideways
 * has the same at both sides. */
const SIDE_LEAST = 60;
const PAGES = { width: 840, height: 600 };
const STACKED_WIDTH = 600;
/** The open screens of folding Androids are nearly square, so they have two pages also when a little taller than wide.
 * `right` is the least width of the right page beside the edge with the controls. */
const ANDROID_PAGES = { width: 680, height: 560, tall: 1.25, right: 325 };

type Size = { width: number; height: number };
export type Frame = Size & { left: number; top: number };
/** A fold or a hinge that separates the window, `across` it or from its top to its bottom. */
export type Fold = Frame & { across: boolean };

export function layoutOf({ width, height }: Size, { top, bottom, left, right }: EdgeInsets, fold?: Fold | null): Layout {
  if (ANDROID) {
    if (width < STACKED_WIDTH) return 'phone';
    if (fold?.across) return 'stacked';
    const { width: least, height: room, tall } = ANDROID_PAGES;
    if (width >= least && height - top - bottom >= room && (fold || height < width * tall)) return 'pages';
    return height > width ? 'stacked' : 'phone';
  }
  if (width >= PAGES.width && height >= PAGES.height) return 'pages';
  if (width >= STACKED_WIDTH && height > width) return 'stacked';
  if (Math.abs(left - right) < SIDE_LEAST) return 'phone';
  return width > height ? 'sideways' : 'page';
}

export type Whole = Size & {
  insets: EdgeInsets;
  layout: Layout;
  /** Where the edge with the controls is. */
  side: Side;
  /** Android's fold while it separates the window. */
  fold?: Fold | null;
};

const WholeWindow = createContext<Whole | null>(null);
const Room = createContext<Frame | null>(null);

/** The whole window with its safe areas and its layout, also inside a `Region`. The size and the safe areas come from one
 * event, so no frame shows a new size with the old safe areas. */
export function useWhole(): Whole {
  const { width, height } = useSafeAreaFrame();
  const insets = useSafeAreaInsets();
  const fold = useHinge((s) => s.fold);
  const around = useContext(WholeWindow);
  return useMemo(
    () =>
      around ?? {
        width,
        height,
        insets,
        layout: layoutOf({ width, height }, insets, fold),
        side: !ANDROID && insets.left > insets.right ? 'left' : 'right',
        fold,
      },
    [around, width, height, insets, fold],
  );
}

/** Measures the window again for what iOS shows over the app's own view, which hears of no new size while a full-screen
 * modal hides it. */
export function OwnWindow({ children }: { children: ReactNode }) {
  const frame = useSafeAreaFrame();
  const insets = useSafeAreaInsets();
  const [initialMetrics] = useState({ frame, insets });
  return <SafeAreaProvider pointerEvents="box-none" initialMetrics={initialMetrics}>{children}</SafeAreaProvider>;
}

export const useLayout = () => useWhole().layout;

/** The room a screen has: its `Region`, or the window. */
export function useRoom() {
  const window = useWindowDimensions();
  const room = useContext(Room);
  return room ? { width: room.width, height: room.height, fontScale: window.fontScale } : window;
}

/** `value` as it was, while all it holds is the same, so those who read it from a context do not draw again. */
function useSame<T extends object | null>(value: T): T {
  const [kept, setKept] = useState(value);
  const keys = Object.keys(value ?? {}) as (keyof T)[];
  const same = !kept === !value && keys.every((key) => kept![key] === value![key]);
  if (!same) setKept(value);
  return same ? kept : value;
}

const NO_INSETS: EdgeInsets = { top: 0, right: 0, bottom: 0, left: 0 };

/** A part of the window whose content measures the part and not the window: its size is `useRoom`, its safe areas are
 * `insets`. Without `frame` it changes nothing. */
export function Region({
  frame,
  insets = NO_INSETS,
  style,
  children,
}: {
  frame: Frame | null;
  insets?: EdgeInsets;
  style?: StyleProp<ViewStyle>;
  children: ReactNode;
}) {
  const whole = useWhole();
  const own = useSafeAreaInsets();
  const room = useContext(Room);
  const around = useSame(frame ?? room);
  const inside = useSame(frame ? insets : own);
  return (
    <WholeWindow value={whole}>
      <Room value={around}>
        <SafeAreaInsetsContext.Provider value={inside}>
          <View style={[frame ? { position: 'absolute', overflow: 'hidden', ...frame } : { flex: 1 }, style]}>{children}</View>
        </SafeAreaInsetsContext.Provider>
      </Room>
    </WholeWindow>
  );
}

/** Where the content beside the edge with the controls starts, and how wide it is. */
export function contentOf({ width, side, insets }: Whole) {
  if (ANDROID) return { left: insets.left, width: width - insets.left - insets.right - RAIL };
  const rail = Math.max(RAIL, insets[side]);
  return { left: side === 'left' ? rail : 0, width: width - rail };
}

/** Where the left one of two pages ends and the right one starts. */
export function middleOf({ width, insets, fold }: Whole) {
  if (fold && !fold.across) return { from: fold.left, to: fold.left + fold.width };
  const half = Math.round(width / 2);
  const at = ANDROID ? Math.min(half, width - insets.right - RAIL - ANDROID_PAGES.right) : half;
  return { from: at, to: at };
}

/** The place of a screen that has no layout of its own: beside the edge with the controls, and on two pages the right one. */
export function pageOf(whole: Whole) {
  const { layout, width, height, insets } = whole;
  if (layout === 'phone') return null;
  if (layout === 'stacked') return { frame: { left: 0, top: 0, width, height }, insets };
  const content = contentOf(whole);
  const left = layout === 'pages' ? Math.max(content.left, middleOf(whole).to) : content.left;
  return {
    frame: { left, top: 0, width: content.left + content.width - left, height },
    insets: { top: insets.top, bottom: insets.bottom, left: 0, right: 0 },
  };
}

/** Whether the controls stand at the side of the window, on an edge of their own. */
export const hasRail = (layout: Layout) => layout === 'page' || layout === 'sideways' || layout === 'pages';

/** The left page of two, under the system's bar where that lies at the top, or null where there is one page. */
export function leftPageOf(whole: Whole) {
  if (whole.layout !== 'pages') return null;
  const { left } = contentOf(whole);
  const { top } = whole.insets;
  return { left, top, width: middleOf(whole).from - left, height: whole.height - top };
}

/** Where the content of the right page stands while a part of the screen has the left one. */
export function rightPage(whole: Whole) {
  const { left, width } = contentOf(whole);
  return { paddingTop: whole.insets.top + 14, paddingLeft: middleOf(whole).to + 17, paddingRight: whole.width - left - width + 8 };
}

/** How much of a page lying down the library has, and the room between it and what is picked. */
const LIBRARY = 0.458;
const PICKED_FROM = 16;

/** Where the library stands while what is picked from it has the rest of the screen, and the sides of that rest: on the left
 * page of two, or at the left of one lying down. Null where they stand under one another. */
export function libraryOf(whole: Whole) {
  const page = leftPageOf(whole);
  if (page) return { page, rest: rightPage(whole) };
  if (whole.layout !== 'sideways') return null;
  const width = Math.round(contentOf(whole).width * LIBRARY);
  return { page: { left: 0, top: 0, width, height: whole.height }, rest: { paddingLeft: width + PICKED_FROM, paddingRight: 14 } };
}

/** How far the window reaches past the `Region` around, for what covers the whole screen from inside it. */
export function useSpill() {
  const whole = useWhole();
  const room = useContext(Room);
  if (!room) return { left: 0, top: 0, right: 0, bottom: 0 };
  const { left, top, width, height } = room;
  return { left: -left, top: -top, right: left + width - whole.width, bottom: top + height - whole.height };
}

/** How far from the sides of what is around a card or a message stays to lie on one page: nothing in a `Region`, which is one. */
export function useSides() {
  const whole = useWhole();
  const room = useContext(Room);
  const page = room && room.width < whole.width ? null : pageOf(whole);
  if (!page) return { left: 0, right: 0 };
  const { left, width } = page.frame;
  return { left, right: whole.width - left - width };
}

const useHinge = create<{ half: boolean; fold: Fold | null }>(() => ({ half: false, fold: null }));

/** A fold as Android tells of it, in pixels; one of a flat screen without a gap is no matter of the layout. */
function separating(fold?: Fold & { separating: boolean }): Fold | null {
  if (!fold?.separating) return null;
  const dp = (pixels: number) => pixels / PixelRatio.get();
  return { left: dp(fold.left), top: dp(fold.top), width: dp(fold.width), height: dp(fold.height), across: fold.across };
}

/** Follows the hinge of a phone that folds. */
export function followHinge() {
  const heard = listen((kind, value) => kind === 'hinge' && useHinge.setState({ half: value.half, fold: separating(value.fold) }));
  watchHinge().catch(() => {});
  return () => heard.remove();
}

/** Whether the phone is half-folded, when nothing should lie across its fold. */
export const useHalfFolded = () => useHinge((s) => s.half);
