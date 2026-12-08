import { Check } from 'lucide-react-native';
import type { ReactNode } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Glass } from '../Glass';
import { color, font, liquidGlass } from '../theme';
import { openPanel, useLock } from './state';

/** The panel frame every tool shares: its title, an optional detail, the round check that closes it, and why editing
 * is off while the AI edits. A `dock` panel takes the dock's place; the others sit above the item toolbar. */
export function ToolPanel({
  title,
  detail,
  right,
  done = true,
  dock,
  children,
  onClose,
}: {
  title: string;
  detail?: string;
  right?: ReactNode;
  done?: boolean;
  dock?: boolean;
  children: ReactNode;
  onClose?: () => void;
}) {
  const insets = useSafeAreaInsets();
  const lock = useLock();
  const content = (
    <View style={[styles.panel, liquidGlass && styles.glassPanel]}>
      <View style={styles.head}>
        <Text style={styles.title}>{title}</Text>
        {!!detail && (
          <Text numberOfLines={1} style={[styles.detail, !done && !right && styles.detailEnd]}>
            {detail}
          </Text>
        )}
        {(done || right) && <View style={styles.spacer} />}
        {right}
        {done && (
          <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={onClose ?? (() => openPanel(null))} style={styles.check}>
            <Check size={16} color="#000" strokeWidth={3} />
          </Pressable>
        )}
      </View>
      {lock && <Text style={styles.lock}>{lock}</Text>}
      {children}
    </View>
  );
  const bottom = liquidGlass ? Math.max(insets.bottom - 8, 12) : insets.bottom;
  if (liquidGlass) {
    return (
      <Glass radius={28} fill style={dock ? [styles.floating, { bottom }] : { width: '100%' }}>
        {content}
      </Glass>
    );
  }
  return <View style={[styles.solid, dock && { paddingBottom: bottom }]}>{content}</View>;
}

const styles = StyleSheet.create({
  floating: { position: 'absolute', left: 12, right: 12 },
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  panel: { paddingTop: 14, paddingHorizontal: 16, paddingBottom: 12, gap: 14 },
  glassPanel: { paddingTop: 16, paddingHorizontal: 18, paddingBottom: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 30 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  detailEnd: { flex: 1, textAlign: 'right' },
  lock: { color: color.warn, fontFamily: font.regular, fontSize: 12 },
  spacer: { flex: 1 },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
});
