import { createContext, useContext, useId, useLayoutEffect, useMemo, useState, type ReactNode } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';
import { createStore, useStore, type StoreApi } from 'zustand';

import { Region, contentOf, hasRail, leftPageOf, pageOf, useLayout, useWhole } from './layout';
import { Rail } from './Rail';
import { LARGE_TEXT, color, font } from './theme';

type Title = { title: string; subtitle?: string };
type Handed = { buttons: Record<string, { order: number; node: ReactNode }>; title: Title | null };
type Edge = { handed: StoreApi<Handed>; buttons: boolean; title: boolean };

const AroundScreen = createContext<Edge | null>(null);
const InRail = createContext(false);

/** Whether a button is drawn at the edge with the controls. */
export const useInRail = () => useContext(InRail);

/** What a screen hands over: its round buttons for the edge with the controls, and its title for an empty left page. */
export const createHanded = () => createStore<Handed>(() => ({ buttons: {}, title: null }));

/** A screen's round buttons: at the edge with the controls where the window has one, elsewhere where they are written. */
export function EdgeButtons({ order = 0, children }: { order?: number; children: ReactNode }) {
  const edge = useContext(AroundScreen);
  const id = useId();
  const handed = edge?.buttons ? edge.handed : null;
  useLayoutEffect(() => {
    handed?.setState(({ buttons }) => ({ buttons: { ...buttons, [id]: { order, node: children } } }));
  }, [handed, id, order, children]);
  useLayoutEffect(() => {
    if (!handed) return;
    return () => handed.setState(({ buttons: { [id]: _, ...buttons } }) => ({ buttons }));
  }, [handed, id]);
  return handed ? null : children;
}

/** Puts a screen's title on the left page where that is empty, and answers whether it did. */
export function useTitleAside(title: string | undefined, subtitle?: string) {
  const edge = useContext(AroundScreen);
  const handed = edge?.title && title ? edge.handed : null;
  useLayoutEffect(() => {
    if (!handed || !title) return;
    handed.setState({ title: { title, subtitle } });
    return () => handed.setState({ title: null });
  }, [handed, title, subtitle]);
  return !!handed;
}

/** The buttons a screen handed over, in their order. */
export function HandedButtons({ handed, from = -Infinity, to = Infinity }: { handed: StoreApi<Handed>; from?: number; to?: number }) {
  const buttons = useStore(handed, (s) => s.buttons);
  const shown = Object.entries(buttons).filter(([, { order }]) => order >= from && order < to);
  return (
    <InRail value={true}>
      {shown
        .sort(([, a], [, b]) => a.order - b.order)
        .map(([id, { node }]) => (
          <View key={id} style={styles.buttons}>
            {node}
          </View>
        ))}
    </InRail>
  );
}

/** The room a tab's content leaves at its end: `over` the system's own while the tab bar lies there. */
export function useTabEnd(over: number) {
  const { bottom } = useSafeAreaInsets();
  return bottom + (hasRail(useLayout()) ? 24 : over);
}

const TAB_BAR = 62;

/** How far from the bottom of a tab the tab bar ends, or the system's own room where the tabs stand at the side. */
export function useTabTop() {
  const { bottom } = useSafeAreaInsets();
  return Math.max(bottom, 16) + (hasRail(useLayout()) ? 0 : TAB_BAR);
}

function TitleAside({ handed }: { handed: StoreApi<Handed> }) {
  const shown = useStore(handed, (s) => s.title);
  const page = leftPageOf(useWhole());
  if (!shown || !page) return null;
  return (
    <View pointerEvents="none" style={[styles.aside, { top: page.top + 24, left: page.left + 28, width: page.width - 56 }]}>
      <Text accessibilityRole="header" maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
        {shown.title}
      </Text>
      {shown.subtitle && (
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.subtitle}>
          {shown.subtitle}
        </Text>
      )}
    </View>
  );
}

/**
 * The frame of a screen: on a window with the controls at its side its content lies beside them, on two pages on the right
 * one, and its bar hands over its buttons and title. `uses` says what a screen takes by itself: both `pages`, or the whole
 * `window` under the controls. In every other window it changes nothing, and the content stays mounted between them all.
 */
export function Screen({
  uses = 'page',
  handed: given,
  low,
  children,
}: {
  uses?: 'page' | 'pages' | 'window';
  /** Where another part of the screen, such as the tab bar, draws the edge itself. */
  handed?: StoreApi<Handed>;
  /** What stands at the lower end of the edge. */
  low?: ReactNode;
  children: ReactNode;
}) {
  const whole = useWhole();
  const [own] = useState(createHanded);
  const handed = given ?? own;
  const { layout, width, height } = whole;
  const rail = hasRail(layout);
  const edge = useMemo(() => ({ handed, buttons: rail, title: layout === 'pages' && uses === 'page' }), [handed, rail, layout, uses]);
  const page = uses === 'window' ? null : pageOf(whole);
  const both = uses === 'pages' && layout === 'pages';
  const content = contentOf(whole);
  const insets = { ...whole.insets, left: content.left, right: width - content.left - content.width };
  const edgeOfScreen = rail && !given && (
    <Rail low={low}>
      <HandedButtons handed={handed} />
    </Rail>
  );
  return (
    <AroundScreen value={edge}>
      <View style={styles.screen}>
        {uses === 'page' && edgeOfScreen}
        {edge.title && <TitleAside handed={handed} />}
        <Region
          key="content"
          frame={both ? { left: 0, top: 0, width, height } : (page?.frame ?? null)}
          insets={both ? insets : page?.insets}
          style={styles.content}>
          {children}
        </Region>
        {uses !== 'page' && edgeOfScreen}
      </View>
    </AroundScreen>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1 },
  content: { overflow: 'visible' },
  buttons: { gap: 8 },
  aside: { position: 'absolute', gap: 4 },
  title: { color: color.fg, fontFamily: font.bold, fontSize: 34, letterSpacing: -0.8 },
  subtitle: { color: color.muted, fontFamily: font.medium, fontSize: 15, fontVariant: ['tabular-nums'] },
});
