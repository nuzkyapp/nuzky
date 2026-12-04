import { CircleCheck, House, Camera, MessageCircle, Music2, Pencil, Share as ShareIcon, X, SquarePlay } from 'lucide-react-native';
import { Image, Pressable, Share, StyleSheet, Text, View } from 'react-native';

import { color, font, time } from './theme';

export type Exported = {
  path: string;
  bytes: number;
  label: string;
  fps: number;
  durationUs: number;
  aspect: number;
  thumb?: string;
};

type Props = { result: Exported; top: number; bottom: number; onKeepEditing: () => void; onDone: () => void };

export function ExportDone({ result, top, bottom, onKeepEditing, onDone }: Props) {
  const share = () => Share.share({ url: `file://${result.path}` });
  const target = (icon: React.ReactNode, fill: string, label: string) => (
    <Pressable key={label} onPress={share} style={styles.target}>
      <View style={[styles.tile, { backgroundColor: fill }]}>{icon}</View>
      <Text style={styles.targetLabel}>{label}</Text>
    </Pressable>
  );
  return (
    <View style={[StyleSheet.absoluteFill, styles.screen, { paddingTop: top }]}>
      <View style={styles.topBar}>
        <Pressable accessibilityLabel="Close" onPress={onKeepEditing} style={styles.close}>
          <X size={18} color={color.fg} />
        </Pressable>
        <View style={styles.kinds}>
          {['Video', 'Cover', 'Recap'].map((kind) => (
            <View key={kind} style={[styles.kind, kind === 'Video' && { backgroundColor: color.raised }]}>
              <Text style={[styles.kindLabel, kind === 'Video' && styles.kindOn]}>{kind}</Text>
            </View>
          ))}
        </View>
        <View style={{ width: 36 }} />
      </View>
      <View style={styles.stage}>
        {result.thumb ? (
          <Image resizeMode="contain" source={{ uri: result.thumb }} style={[styles.video, result.aspect >= 1 ? { width: '100%' } : { height: '100%' }, { aspectRatio: result.aspect }]} />
        ) : (
          <View style={[styles.video, result.aspect >= 1 ? { width: '100%' } : { height: '100%' }, { aspectRatio: result.aspect }]} />
        )}
      </View>
      <View style={styles.saved}>
        <View style={styles.savedLine}>
          <CircleCheck size={18} color={color.ok} />
          <Text style={styles.savedTitle}>Saved to Photos</Text>
        </View>
        <Text style={styles.savedMeta}>
          {result.label} · {result.fps} fps · {time(result.durationUs)} · {Math.round(result.bytes / 1_048_576)} MB
        </Text>
      </View>
      <View style={[styles.panel, { paddingBottom: bottom + 14 }]}>
        <Text style={styles.panelTitle}>Post it</Text>
        <View style={styles.targets}>
          {target(<Music2 size={24} color="#fff" />, '#000', 'TikTok')}
          {target(<Camera size={24} color="#fff" />, '#c13584', 'Instagram')}
          {target(<SquarePlay size={24} color="#fff" />, '#ff0033', 'Shorts')}
          {target(<MessageCircle size={24} color="#fff" />, color.ok, 'Messages')}
          {target(<ShareIcon size={24} color="#fff" />, color.raised, 'More')}
        </View>
        <View style={styles.buttons}>
          <Pressable onPress={onKeepEditing} style={[styles.button, { backgroundColor: color.raised }]}>
            <Pencil size={16} color={color.fg} />
            <Text style={styles.buttonLabel}>Keep editing</Text>
          </Pressable>
          <Pressable onPress={onDone} style={[styles.button, { backgroundColor: color.accentStrong }]}>
            <House size={16} color="#fff" />
            <Text style={styles.buttonLabel}>Done</Text>
          </Pressable>
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { backgroundColor: color.bg },
  topBar: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingHorizontal: 16, paddingBottom: 8 },
  close: { width: 36, height: 36, borderRadius: 18, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  kinds: { flex: 1, height: 32, flexDirection: 'row', gap: 2, padding: 2, borderRadius: 9, backgroundColor: color.well },
  kind: { flex: 1, borderRadius: 7, alignItems: 'center', justifyContent: 'center' },
  kindLabel: { color: color.muted, fontFamily: font.medium, fontSize: 12 },
  kindOn: { color: color.fg, fontFamily: font.semibold },
  stage: { flex: 1, padding: 8, alignItems: 'center', justifyContent: 'center' },
  video: { maxWidth: '100%', maxHeight: '100%', borderRadius: 12, backgroundColor: color.raised },
  saved: { alignItems: 'center', gap: 4, paddingTop: 4, paddingBottom: 16 },
  savedLine: { flexDirection: 'row', alignItems: 'center', gap: 6 },
  savedTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  savedMeta: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  panel: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 20,
    borderTopRightRadius: 20,
    gap: 16,
    paddingTop: 16,
    paddingHorizontal: 16,
  },
  panelTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  targets: { flexDirection: 'row', justifyContent: 'space-between' },
  target: { alignItems: 'center', gap: 6 },
  tile: {
    width: 54,
    height: 54,
    borderRadius: 16,
    borderWidth: 1,
    borderColor: '#ffffff1a',
    alignItems: 'center',
    justifyContent: 'center',
  },
  targetLabel: { color: color.muted, fontFamily: font.regular, fontSize: 11 },
  buttons: { flexDirection: 'row', gap: 8 },
  button: { flex: 1, height: 48, borderRadius: 14, flexDirection: 'row', gap: 6, alignItems: 'center', justifyContent: 'center' },
  buttonLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 15 },
});
