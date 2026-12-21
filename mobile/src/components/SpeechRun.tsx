import { Pressable, StyleSheet, Text, View } from 'react-native';

import { call } from '../engine';
import { color, font } from '../theme';
import type { Job } from '../types';
import { Progress, megabytes } from '../ui';
import { DownloadProgress, useSpeechDownload } from './SpeechDownload';

/** A running recognition: how far it is, what it does and Cancel. */
export function SpeechProgress({ job }: { job: Job }) {
  return (
    <View style={styles.running}>
      <Progress value={job.progress ?? 0} />
      <Text style={styles.phase}>{job.phase || 'Starting'}</Text>
      <Pressable accessibilityRole="button" onPress={() => call('cancel', { id: job.id }).catch(() => {})} hitSlop={12}>
        <Text style={styles.link}>Cancel</Text>
      </Pressable>
    </View>
  );
}

/** The model download that recognition waits for: `what` happens once it ends. */
export function WaitingForModel({ what, onChange }: { what: string; onChange: () => void }) {
  const download = useSpeechDownload();
  return (
    <>
      <Text style={styles.waiting}>{what} as soon as the model is here. It downloads once and then works offline.</Text>
      <View style={styles.card}>
        <View style={styles.cardRow}>
          <Text style={styles.cardTitle}>
            {download.label} · {megabytes(download.total)}
          </Text>
          <Pressable accessibilityRole="button" onPress={onChange} hitSlop={12}>
            <Text style={styles.link}>Change</Text>
          </Pressable>
        </View>
        <DownloadProgress />
      </View>
    </>
  );
}

const styles = StyleSheet.create({
  running: { flexDirection: 'row', alignItems: 'center', gap: 10, height: 44 },
  phase: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  link: { color: color.accent, fontFamily: font.medium, fontSize: 13 },
  waiting: { color: color.muted, fontFamily: font.regular, fontSize: 15, lineHeight: 20 },
  card: { backgroundColor: color.well, borderRadius: 12, padding: 14, gap: 12 },
  cardRow: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 8 },
  cardTitle: { flex: 1, color: color.fg, fontFamily: font.medium, fontSize: 13 },
});
