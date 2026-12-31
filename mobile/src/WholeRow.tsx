import { ChevronLeft, ChevronRight } from 'lucide-react-native';
import { Children, Fragment, isValidElement, useEffect, useEffectEvent, useRef, useState, type ReactElement, type ReactNode } from 'react';
import {
  ScrollView,
  StyleSheet,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
  type ScrollViewInstance,
  type StyleProp,
  type ViewStyle,
} from 'react-native';

import { color } from './theme';

/** The room the mark of more items takes. */
export const MORE = 14;
/** How much wider than its gap the room between two items gets to fill a page. */
const STRETCH = 12;
const PIXEL_ROUNDING = 1;

/** How wide items are side by side, `gap` apart; one without a width is not there. */
const used = (page: number[], gap: number) => {
  const there = page.filter((w) => w > 0);
  return there.reduce((all, w) => all + w, 0) + gap * Math.max(0, there.length - 1);
};

/** Splits a row of items into pages of whole ones, each as full as `room` allows. Null while all fit, one is
 * wider than the room or their widths are not known. */
export function pagesOf(widths: (number | undefined)[], room: number, gap = 0): number[][] | null {
  if (room <= 0 || widths.some((w) => w === undefined || w > room + 1)) return null;
  const pages: number[][] = [[]];
  for (const w of widths as number[]) {
    const page = pages.at(-1)!;
    if (page.length > 0 && used([...page, w], gap) > room + 1) pages.push([w]);
    else page.push(w);
  }
  return pages.length > 1 ? pages : null;
}

/** Whether a row has more items past its right end, and before its left one. */
export function useMore(atFirst = true) {
  const [on, setOn] = useState(atFirst);
  const [before, setBefore] = useState(false);
  const onScroll = ({ nativeEvent: { contentOffset, contentSize, layoutMeasurement } }: NativeSyntheticEvent<NativeScrollEvent>) => {
    setOn(contentOffset.x + layoutMeasurement.width < contentSize.width - 4);
    setBefore(contentOffset.x > 4);
  };
  return { on, before, onScroll };
}

/** The mark at the right end of a row whose items do not all fit, there while more of them follow. */
export const More = ({ shown, on, style }: { shown: boolean; on: boolean; style?: StyleProp<ViewStyle> }) =>
  shown && (
    <View pointerEvents="none" style={[styles.more, style]}>
      {on && <ChevronRight size={14} color={color.muted} />}
    </View>
  );

type RowItem = { key: string; node: ReactNode };

const itemsIn = (children: ReactNode, under = ''): RowItem[] =>
  Children.toArray(children).flatMap((node, i): RowItem[] => {
    const key = `${under}${isValidElement(node) ? node.key : i}`;
    if (isValidElement(node) && node.type === Fragment)
      return itemsIn((node as ReactElement<{ children?: ReactNode }>).props.children, `${key}/`);
    return [{ key, node }];
  });

/**
 * A sideways row that always rests on whole items: what does not fit whole waits for the next swipe, and a chevron in the
 * room at an end says that there are more. `inset` is the room at the row's sides, which the items cross only while
 * they move. It opens where the item `chosen` tells is.
 */
export function WholeRow({
  gap = 8,
  inset = 0,
  insetLeft = inset,
  align = 'flex-start',
  chosen,
  onView,
  label,
  role,
  style,
  children,
}: {
  gap?: number;
  inset?: number;
  insetLeft?: number;
  /** Where the items stand when they all fit. */
  align?: 'flex-start' | 'center' | 'flex-end';
  chosen?: (item: ReactNode) => boolean;
  /** Hears which items are on screen, the first and the last one. */
  onView?: (first: number, last: number) => void;
  label?: string;
  role?: 'radiogroup' | 'tablist';
  style?: StyleProp<ViewStyle>;
  children: ReactNode;
}) {
  const items = itemsIn(children);
  const scroll = useRef<ScrollViewInstance>(null);
  const measured = useRef<Record<string, number>>({});
  const opened = useRef(false);
  const openAt = useRef(0);
  const [sizes, setSizes] = useState<Record<string, number>>({});
  const [width, setWidth] = useState(0);
  const more = useMore();
  const room = width - insetLeft - inset;
  const widths = items.map((item) => sizes[item.key]);
  const pages = pagesOf(widths, room, gap);
  const step = room + Math.max(gap, inset, insetLeft);
  const place = pages && spread(pages, room, step, gap);
  const known = width > 0 && widths.every((w) => w !== undefined);

  const at = chosen ? items.findIndex((item) => chosen(item.node)) : -1;
  const page = pages ? pageWith(pages, at) : 0;
  const awaited = !!chosen && at < 0;
  /** The system stops short of a place past the end of a row it has not laid out yet, so it is asked again then. */
  const open = () => {
    requestAnimationFrame(() => openAt.current > 0 && scroll.current?.scrollTo({ x: openAt.current * step, animated: false }));
  };
  const openFirst = useEffectEvent(() => {
    opened.current = true;
    openAt.current = page;
    open();
  });
  useEffect(() => {
    if (known && !awaited && !opened.current) openFirst();
  }, [known, awaited]);

  const view = (x: number) => {
    if (!onView || !known) return;
    if (!pages) return onView(0, items.length - 1);
    const on = Math.min(pages.length - 1, Math.max(0, x / step));
    const before = (n: number) => pages.slice(0, n).reduce((all, p) => all + p.length, 0);
    onView(before(Math.floor(on)), before(Math.ceil(on) + 1) - 1);
  };
  const layout = `${known} ${pages?.map((p) => p.length)}`;
  const tell = useEffectEvent(() => view(page * step));
  useEffect(() => tell(), [layout]);

  const measure = (key: string, w: number) => {
    const was = measured.current[key];
    if (was !== undefined && Math.abs(was - w) < PIXEL_ROUNDING) return;
    measured.current[key] = w;
    if (items.every((item) => measured.current[item.key] !== undefined)) setSizes({ ...measured.current });
  };
  return (
    <View style={[styles.row, style]}>
      <ScrollView
        ref={scroll}
        horizontal
        accessibilityRole={role}
        accessibilityLabel={label}
        keyboardShouldPersistTaps="handled"
        showsHorizontalScrollIndicator={false}
        scrollEventThrottle={64}
        snapToOffsets={place?.starts}
        decelerationRate={pages ? 'fast' : 'normal'}
        onLayout={(e) => setWidth(e.nativeEvent.layout.width)}
        onContentSizeChange={open}
        onScrollBeginDrag={() => (openAt.current = 0)}
        onScroll={(e) => {
          more.onScroll(e);
          view(e.nativeEvent.contentOffset.x);
        }}
        style={styles.scroll}
        contentContainerStyle={[styles.items, { justifyContent: align, paddingLeft: insetLeft, paddingRight: inset }]}>
        {items.map(({ key, node }, i) => (
          <View
            key={key}
            onLayout={(e) => measure(key, e.nativeEvent.layout.width)}
            style={{ marginRight: place ? place.after[i] : i < items.length - 1 && sizes[key] !== 0 ? gap : 0 }}>
            {node}
          </View>
        ))}
      </ScrollView>
      <More shown={!!pages} on={more.on} style={inset >= MORE && styles.moreOver} />
      {pages && more.before && (
        <View pointerEvents="none" style={[styles.more, styles.before, { left: insetLeft >= MORE ? 0 : -MORE }]}>
          <ChevronLeft size={14} color={color.muted} />
        </View>
      )}
    </View>
  );
}

/** The page the item `at` is on, the first one without it. */
export function pageWith(pages: number[][], at: number) {
  let first = 0;
  for (let i = 0; i < pages.length; i++) {
    first += pages[i].length;
    if (at < first) return at < 0 ? 0 : i;
  }
  return 0;
}

/** The room after each item that fills the pages and starts each of them `step` after the one before it. */
function spread(pages: number[][], room: number, step: number, gap: number) {
  let extra = STRETCH;
  const after = pages.flatMap((page, n) => {
    const there = page.filter((w) => w > 0).length;
    const spare = Math.max(0, room - used(page, gap));
    extra = Math.min(there > 1 ? spare / (there - 1) : 0, n === pages.length - 1 ? extra : STRETCH);
    const end = (n === pages.length - 1 ? room : step) - used(page, gap + extra);
    const last = page.findLastIndex((w) => w > 0);
    return page.map((w, i) => (i === last ? end : w > 0 ? gap + extra : 0));
  });
  return { after, starts: pages.map((_, i) => i * step) };
}

const styles = StyleSheet.create({
  row: { flexDirection: 'row', alignItems: 'center' },
  scroll: { flex: 1 },
  items: { flexGrow: 1, alignItems: 'center' },
  more: { width: MORE, alignItems: 'center' },
  before: { position: 'absolute', top: 0, bottom: 0, justifyContent: 'center' },
  moreOver: { position: 'absolute', right: 0, top: 0, bottom: 0, justifyContent: 'center' },
});
