import type { LucideIcon } from 'lucide-react-native';
import { StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { Glass } from '../Glass';
import { color, font } from '../theme';
import { Button } from '../ui';

type Props = {
  Icon: LucideIcon;
  title: string;
  text: string;
  action: string;
  onAction: () => void;
  onClose?: () => void;
};

/** The short error overlay at the bottom of a screen: what happened and the one thing to do next. */
export function Notice({ Icon, title, text, action, onAction, onClose }: Props) {
  const insets = useSafeAreaInsets();
  return (
    <>
      <View pointerEvents="none" style={styles.dim} />
      <View style={[styles.wrap, { paddingBottom: insets.bottom + 12 }]} pointerEvents="box-none">
        <Glass radius={24} fill style={styles.card}>
          <View style={styles.inner} accessibilityRole="alert">
            <View style={styles.head}>
              <View style={styles.icon}>
                <Icon size={18} color={color.danger} />
              </View>
              <Text style={styles.title}>{title}</Text>
            </View>
            <Text style={styles.text}>{text}</Text>
            <Button label={action} onPress={onAction} />
            {onClose && <Button label="Not now" kind="raised" onPress={onClose} />}
          </View>
        </Glass>
      </View>
    </>
  );
}

const styles = StyleSheet.create({
  dim: { ...StyleSheet.absoluteFill, backgroundColor: '#00000080' },
  wrap: { position: 'absolute', left: 12, right: 12, bottom: 0, alignItems: 'center' },
  card: { width: '100%', maxWidth: 440 },
  inner: { padding: 20, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  icon: { width: 36, height: 36, borderRadius: 10, backgroundColor: '#ff453a26', alignItems: 'center', justifyContent: 'center' },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  text: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 21 },
});
