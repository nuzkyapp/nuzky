import type { LucideIcon } from 'lucide-react-native';
import { ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Glass } from '../Glass';
import { useRoom, useSides, useSpill } from '../layout';
import { useAnnounced } from '../phone';
import { LARGE_TEXT, color, font } from '../theme';
import { Button } from '../ui';
import { useBack } from '../useBack';

type Props = {
  Icon: LucideIcon;
  title: string;
  text: string;
  action: string;
  onAction: () => void;
  /** A second thing to do, such as reporting what failed. */
  more?: { label: string; onPress: () => void };
  onClose?: () => void;
  /** It asks, and nothing failed. */
  asks?: boolean;
  /** How far above the screen's end it stands, on a tab above the tab bar. */
  bottom?: number;
};

/** The short error overlay at the bottom of a screen: what happened and the one thing to do next; or with `asks`, a
 * question that comes by itself. The dimmed screen takes no taps until it is answered, and Android's Back is its Not now;
 * without one the screen's own way out has to work. */
export function Notice({ Icon, title, text, action, onAction, more, onClose, asks, bottom }: Props) {
  const insets = useSafeAreaInsets();
  const room = useRoom();
  const sides = useSides();
  const spill = useSpill();
  const above = bottom ?? Math.max(28, insets.bottom - 6);
  useAnnounced(`${title}. ${text}`);
  useBack(() => {
    onClose?.();
    return !!onClose;
  });
  return (
    <>
      <View pointerEvents={onClose ? 'auto' : 'none'} style={[styles.dim, spill]} />
      <View accessibilityViewIsModal style={[styles.wrap, { bottom: above, left: EDGE + sides.left, right: EDGE + sides.right }]} pointerEvents="box-none">
        <Glass radius={20} fill style={styles.card}>
          <View style={[styles.inner, { maxHeight: room.height - above - insets.top - EDGE }]}>
            <ScrollView alwaysBounceVertical={false} style={styles.scroll} contentContainerStyle={styles.words}>
              <View style={styles.head}>
                <View style={[styles.icon, asks && styles.asks]}>
                  <Icon size={18} color={asks ? color.accent : color.danger} />
                </View>
                <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.title}>
                  {title}
                </Text>
              </View>
              <Text style={styles.text}>{text}</Text>
            </ScrollView>
            <View style={styles.buttons}>
              <Button label={action} onPress={onAction} />
              {more && <Button label={more.label} kind="raised" onPress={more.onPress} />}
              {onClose && <Button label="Not now" kind="raised" onPress={onClose} />}
            </View>
          </View>
        </Glass>
      </View>
    </>
  );
}

/** The room between the card and the sides of the screen. */
const EDGE = 12;

const styles = StyleSheet.create({
  dim: { ...StyleSheet.absoluteFill, backgroundColor: '#00000080' },
  wrap: { position: 'absolute', alignItems: 'center' },
  card: { width: '100%', maxWidth: 440 },
  inner: { padding: 20, gap: 14, borderRadius: 20, backgroundColor: '#18181bf0' },
  scroll: { flexGrow: 0 },
  words: { gap: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  icon: { width: 36, height: 36, borderRadius: 18, backgroundColor: '#ff453a26', alignItems: 'center', justifyContent: 'center' },
  asks: { backgroundColor: color.accentTint },
  title: { flexShrink: 1, color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
  buttons: { gap: 10, marginTop: 4 },
});
