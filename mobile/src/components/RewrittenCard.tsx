import { useRouter } from 'expo-router';
import { X } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { REWRITTEN, rewrittenNews } from '../../../src/lib/styleText';
import type { StyleView } from '../../../src/lib/types';
import { setSettings, useSettings } from '../settings';
import { changeStyle, useStyle } from '../style';
import { color, font } from '../theme';
import { Button } from '../ui';

/** Tells that Nuzky rewrote the style by itself after an update, until it is closed or the style is put back. */
export function RewrittenCard({ view }: { view: StyleView }) {
  const router = useRouter();
  const closed = useSettings((s) => s.styleRewrittenClosed);
  const busy = useStyle((s) => s.busy);
  const news = rewrittenNews(view, closed);
  if (!news) return null;
  const { before, version } = news;
  const at = view.versions.find((v) => v.index === before)?.atMs ?? 0;
  return (
    <View style={styles.card}>
      <View style={styles.head}>
        <View style={styles.words}>
          <Text style={styles.title}>{REWRITTEN.title}</Text>
          <Text style={styles.detail}>{REWRITTEN.detail}</Text>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel="Close"
          hitSlop={13}
          onPress={() => setSettings({ styleRewrittenClosed: version })}>
          <X size={18} color={color.muted} />
        </Pressable>
      </View>
      <View style={styles.buttons}>
        <Button
          kind="raised"
          height={44}
          label="See what changed"
          onPress={() => router.push({ pathname: '/sync-version', params: { kind: 'style', revision: 0, at, now: '', version: before } })}
          style={styles.button}
        />
        <Button
          kind="raised"
          height={44}
          label="Put it back"
          disabled={busy}
          onPress={() => changeStyle({ type: 'restore', index: before }, 'Your style is as it was before')}
          style={styles.button}
        />
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  card: { backgroundColor: color.panel, borderRadius: 20, padding: 16, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'flex-start', gap: 12 },
  words: { flex: 1, gap: 4 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15, lineHeight: 20 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  buttons: { flexDirection: 'row', gap: 10 },
  button: { flex: 1 },
});
