import { CloudOff } from 'lucide-react-native';
import { useEffect } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { useEngine } from '../engine';
import { cancelDownload, choiceBytes, choiceLabel, downloadSpeech, refreshModels, useModels } from '../models';
import { useOnline, useSettings } from '../settings';
import { color, font } from '../theme';
import { Progress, megabytes } from '../ui';
import { Notice } from './Notice';

/** The running download of the captions model, how far it got and what it stopped at. */
export function useSpeechDownload() {
  const id = useModels((s) => s.download);
  const job = useEngine((s) => (id ? s.jobs[id] : undefined));
  const { speechModel, exactTiming } = useSettings();
  const speech = useModels((s) => s.speech);
  const total = choiceBytes(speech, speechModel, exactTiming);
  const running = !!job && !job.done;
  const failed = !!job?.done && !!job.error && !job.cancelled;

  useEffect(() => {
    if (job?.done) refreshModels().catch(() => {});
  }, [job?.done]);

  return { running, failed, done: (job?.progress ?? 0) * total, total, label: describe(speechModel, exactTiming) };
}

export const describe = (model: string, exactTiming: boolean) =>
  `${choiceLabel(model)}${exactTiming && useModels.getState().speech?.wordTiming ? ', with exact word timing' : ''}`;

/** The progress line under a model: bytes so far and Cancel. */
export function ProgressLine({ done, total, onCancel }: { done: number; total: number; onCancel: () => void }) {
  return (
    <View style={styles.progress}>
      <Progress value={total ? done / total : 0} />
      <Text style={styles.bytes}>
        {Math.round(done / 1024 ** 2)} of {megabytes(total)}
      </Text>
      <Pressable accessibilityRole="button" onPress={onCancel} hitSlop={8}>
        <Text style={styles.link}>Cancel</Text>
      </Pressable>
    </View>
  );
}

export function DownloadProgress() {
  const { done, total } = useSpeechDownload();
  return <ProgressLine done={done} total={total} onCancel={cancelDownload} />;
}

/** Shows that a download stopped, and continues it where it stopped. */
export function DownloadStopped() {
  const { failed, done, total } = useSpeechDownload();
  const { cellular } = useOnline();
  const dismissed = useModels((s) => s.download === null);
  if (!failed || dismissed) return null;
  return (
    <Notice
      Icon={CloudOff}
      title="Download stopped"
      text={`The captions model stopped at ${Math.round(done / 1024 ** 2)} of ${megabytes(total)}. Check your connection, then continue where it stopped.`}
      action="Try again"
      onAction={() => downloadSpeech(cellular)}
      onClose={() => useModels.setState({ download: null })}
    />
  );
}

const styles = StyleSheet.create({
  progress: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  bytes: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  link: { color: color.accent, fontFamily: font.medium, fontSize: 13 },
});
