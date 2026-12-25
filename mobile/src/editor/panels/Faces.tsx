import { ScanFace, X } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { COVERED_KIND } from '../../../../src/lib/covered';
import { call, latestJob, message, useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { Glass } from '../../Glass';
import { FIXED_TEXT, color, font, liquidGlass, time } from '../../theme';
import { Button } from '../../ui';
import { checkFaces, closeFaces, moveFaces, moveWhy, showFace, useFaces } from '../faces';
import { useEditorWidth, useLock } from '../state';

/** Looks for what covers a face; while it does, how far it is with Stop. */
export function FaceCheckRow({ why }: { why: string | null }) {
  const job = useEngine(latestJob('faces'));
  const reframe = useEngine(latestJob('reframe'));
  const off = why ?? (reframe && !reframe.done ? 'Wait until Nuzky has followed the face.' : null);
  if (!job || job.done)
    return <Button kind="raised" height={44} Icon={ScanFace} label="Find text over faces" reason={off} onPress={checkFaces} />;
  return (
    <View style={styles.checking}>
      <Text numberOfLines={1} style={styles.phase}>
        {job.phase ?? 'Looking for faces'} · {Math.round((job.progress ?? 0) * 100)} %
      </Text>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Stop looking for faces"
        hitSlop={12}
        onPress={() => call('cancel', { id: job.id }).catch((e) => useEngine.setState({ error: message(e) }))}>
        <Text style={styles.stop}>Stop</Text>
      </Pressable>
    </View>
  );
}

/** In the playback row's place while the face check has findings: the one shown, the next one, and moving them all away. */
export function FacesBar() {
  const found = useFaces((s) => s.found);
  const snapshot = useEngine((s) => s.snapshot);
  const lock = useLock();
  const width = useEditorWidth();
  if (!found) return null;
  const { covered, at } = found;
  const item = covered[at];
  const count = covered.length;
  const why = lock ?? moveWhy(found, snapshot);
  return (
    <View style={styles.row}>
      <Glass radius={22} fill style={styles.fill}>
        <View style={[styles.bar, liquidGlass && { width: width - 24 }]}>
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={`${COVERED_KIND[item.kind]} over a face, ${item.label}, ${at + 1} of ${count}`}
            accessibilityHint="Goes there"
            onPress={() => showFace(at)}
            style={styles.what}>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.title}>
              {COVERED_KIND[item.kind]} over a face
            </Text>
            <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.detail}>
              {[time(item.time_us), count > 1 && `${at + 1} of ${count}`, item.label].filter(Boolean).join(' · ')}
            </Text>
          </Pressable>
          {count > 1 && <BarButton label="Next" onPress={() => showFace((at + 1) % count)} />}
          <BarButton label={count > 1 ? 'Move all' : 'Move'} why={why} onPress={moveFaces} />
          <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={closeFaces} style={styles.close}>
            <X size={18} color={color.muted} />
          </Pressable>
        </View>
      </Glass>
    </View>
  );
}

function BarButton({ label, why, onPress }: { label: string; why?: string | null; onPress: () => void }) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityHint={why ?? undefined}
      accessibilityState={{ disabled: !!why }}
      hitSlop={{ top: 6, bottom: 6 }}
      onPress={() => (why ? sayWhy(why) : onPress())}
      style={[styles.button, !!why && styles.off]}>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.buttonLabel}>
        {label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  checking: { height: 44, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, paddingHorizontal: 2 },
  phase: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13 },
  stop: { color: color.accent, fontFamily: font.semibold, fontSize: 13 },
  row: { height: 48, marginBottom: 9, paddingHorizontal: 12, justifyContent: 'center' },
  fill: { width: '100%' },
  bar: { height: 44, paddingLeft: 16, flexDirection: 'row', alignItems: 'center', gap: 8 },
  what: { flex: 1, height: 44, justifyContent: 'center', gap: 1 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 11, fontVariant: ['tabular-nums'] },
  button: { height: 32, borderRadius: 16, paddingHorizontal: 12, backgroundColor: '#ffffff1f', justifyContent: 'center' },
  buttonLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  close: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
  off: { opacity: 0.4 },
});
