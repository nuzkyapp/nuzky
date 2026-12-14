import { Check } from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentRef, type ReactNode } from 'react';
import { Keyboard, Pressable, StyleSheet, Text, View, useWindowDimensions, type StyleProp, type ViewStyle } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Glass } from '../Glass';
import { color, font, liquidGlass } from '../theme';
import { Slider } from './panels/Slider';
import { coverBottom, openPanel, useEditorWidth } from './state';

/** A tool's panel: floating glass on iOS 26, a solid sheet elsewhere. It takes the dock's place, or with `above` sits
 * over the selected item's toolbar. */
export function PanelFrame({ children, gap = 12, above }: { children: ReactNode; gap?: number; above?: boolean }) {
  const insets = useSafeAreaInsets();
  const width = useEditorWidth();
  const content = <View style={[styles.content, { gap }, liquidGlass && { width: width - 24 }]}>{children}</View>;
  if (liquidGlass) {
    if (above)
      return (
        <Glass radius={28} fill style={styles.above}>
          {content}
        </Glass>
      );
    const bottom = Math.max(insets.bottom - 8, 12);
    return (
      <View style={[styles.floating, { bottom }]} onLayout={coverBottom(bottom)}>
        <Glass radius={28} fill style={styles.above}>
          {content}
        </Glass>
      </View>
    );
  }
  return (
    <View style={[styles.solid, !above && { paddingBottom: insets.bottom }]} onLayout={above ? undefined : coverBottom(0)}>
      {content}
    </View>
  );
}

/** The panel's title, its detail in muted, what the panel adds on the right, and the white round check that closes it. */
export function PanelHead({
  title,
  detail,
  right,
  done = true,
  onClose,
}: {
  title: string;
  detail?: string;
  right?: ReactNode;
  done?: boolean;
  onClose?: () => void;
}) {
  return (
    <View style={styles.head}>
      <Text style={styles.title}>{title}</Text>
      <Text numberOfLines={1} style={[styles.detail, !done && !right && styles.detailEnd]}>
        {detail}
      </Text>
      {right}
      {done && (
        <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={onClose ?? (() => openPanel(null))} style={styles.check}>
          <Check size={16} color="#000" strokeWidth={3} />
        </Pressable>
      )}
    </View>
  );
}

/** Segments that share the width: the `well` track 32 tall, the chosen one `raised`. */
export function PanelTabs<T extends string>({
  tabs,
  value,
  onChange,
  label,
  style,
}: {
  tabs: { id: T; label: string }[];
  value: T;
  onChange: (id: T) => void;
  label: string;
  style?: StyleProp<ViewStyle>;
}) {
  return (
    <View accessibilityRole="tablist" accessibilityLabel={label} style={[styles.tabs, style]}>
      {tabs.map((tab) => {
        const on = tab.id === value;
        return (
          <Pressable
            key={tab.id}
            accessibilityRole="tab"
            accessibilityState={{ selected: on }}
            onPress={() => onChange(tab.id)}
            style={[styles.tab, on && styles.tabOn]}>
            <Text style={[styles.tabLabel, on && styles.tabLabelOn]}>{tab.label}</Text>
          </Pressable>
        );
      })}
    </View>
  );
}

/** Why the panel's controls are off, in one line. */
export function LockNote({ reason }: { reason: string | null }) {
  return reason ? <Text style={styles.lock}>{reason}</Text> : null;
}

let drags = 0;

/**
 * A labelled slider that shows each value as it moves (`onMove`) and keeps the last one when let go (`onDone`), with
 * a key of its own per drag, so a drag is one edit.
 */
export function SliderRow({
  label,
  value,
  min,
  max,
  disabled,
  onMove,
  onDone,
  format = String,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  disabled?: boolean;
  format?: (value: number) => string;
  onMove?: (value: number) => void;
  onDone: (value: number, key: string) => void;
}) {
  const [drag, setDrag] = useState<number | null>(null);
  const key = useRef('');
  const shown = drag ?? value;
  const at = (share: number) => Math.round(min + share * (max - min));
  return (
    <View style={[styles.sliderRow, disabled && styles.off]}>
      <Text style={styles.sliderLabel}>{label}</Text>
      <View style={styles.slider}>
        <Slider
          label={label}
          knob={22}
          disabled={disabled}
          value={(shown - min) / (max - min)}
          onChange={(share) => {
            if (drag === null) key.current = `slider:${label}:${++drags}`;
            setDrag(at(share));
            onMove?.(at(share));
          }}
          onDone={(share) => {
            setDrag(null);
            onDone(at(share), key.current);
          }}
        />
      </View>
      <Text style={styles.sliderValue}>{format(shown)}</Text>
    </View>
  );
}

/**
 * Room under a panel for the keyboard: as tall as the part of the keyboard that would cover the panel, so the panel
 * sits right on it.
 */
export function KeyboardRoom() {
  const { height } = useWindowDimensions();
  const ref = useRef<ComponentRef<typeof View>>(null);
  const below = useRef(0);
  const [room, setRoom] = useState(0);
  useEffect(() => {
    const show = Keyboard.addListener('keyboardWillShow', (e) => {
      ref.current?.measureInWindow((_x, y) => {
        below.current = room === 0 ? height - y : below.current;
        setRoom(Math.max(0, e.endCoordinates.height - below.current));
      });
    });
    const hide = Keyboard.addListener('keyboardWillHide', () => setRoom(0));
    return () => {
      show.remove();
      hide.remove();
    };
  }, [height, room]);
  return <View ref={ref} style={{ height: room }} />;
}

const styles = StyleSheet.create({
  floating: { position: 'absolute', left: 12, right: 12 },
  above: { width: '100%' },
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  content: { paddingTop: 12, paddingHorizontal: 16, paddingBottom: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 30 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  detailEnd: { textAlign: 'right' },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  tabs: { height: 32, flexDirection: 'row', backgroundColor: color.well, borderRadius: 9, padding: 2, gap: 2 },
  tab: { flex: 1, borderRadius: 7, alignItems: 'center', justifyContent: 'center' },
  tabOn: { backgroundColor: color.raised },
  tabLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  tabLabelOn: { color: color.fg, fontFamily: font.semibold },
  lock: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  off: { opacity: 0.4 },
  sliderRow: { flexDirection: 'row', alignItems: 'center', gap: 12, height: 28 },
  sliderLabel: { width: 72, color: color.fg, fontFamily: font.regular, fontSize: 13 },
  slider: { flex: 1 },
  sliderValue: { width: 40, textAlign: 'right', color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
});
