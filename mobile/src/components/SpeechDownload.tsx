import { CloudOff, HardDrive } from 'lucide-react-native';
import { useEffect } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { message, useEngine } from '../engine';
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

  const error = failed ? job.error! : null;
  return { running, error, done: (job?.progress ?? 0) * total, total, label: describe(speechModel, exactTiming) };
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

/** That a download of `what` stopped and why, with a way to go on where it stopped. */
export function Stopped({
  what,
  error,
  done,
  total,
  onAgain,
  onClose,
  bottom,
}: {
  what: string;
  error: string;
  done: number;
  total: number;
  onAgain: () => void;
  onClose: () => void;
  bottom?: number;
}) {
  const full = error.startsWith('NO_SPACE') || /os error 28\b/.test(error);
  const at = `The ${what} stopped at ${Math.round(done / 1024 ** 2)} of ${megabytes(total)}.`;
  return (
    <Notice
      Icon={full ? HardDrive : CloudOff}
      title={full ? 'Not enough space' : 'Download stopped'}
      text={full ? message(error) : `${at} ${message(error)}`}
      action="Try again"
      onAction={onAgain}
      onClose={onClose}
      bottom={bottom}
    />
  );
}

/** Shows that the captions model stopped downloading, and continues it where it stopped. */
export function DownloadStopped() {
  const { error, done, total } = useSpeechDownload();
  const { cellular } = useOnline();
  const dismissed = useModels((s) => s.download === null);
  if (!error || dismissed) return null;
  return (
    <Stopped
      what="captions model"
      error={error}
      done={done}
      total={total}
      onAgain={() => downloadSpeech(cellular)}
      onClose={() => useModels.setState({ download: null })}
    />
  );
}

const styles = StyleSheet.create({
  progress: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  bytes: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  link: { color: color.accent, fontFamily: font.medium, fontSize: 13 },
});
