import { AudioLines, Brush, ScanEye, ScanFace, Sparkles, Speech, type LucideIcon } from 'lucide-react-native';
import { Platform, StyleSheet, Text, View } from 'react-native';
import { FullWindowOverlay } from 'react-native-screens';

import type { ModelKind } from '../../../../src/lib/types';
import { answerQuestion, questionBytes, useAi } from '../../ai';
import { Notice } from '../../components/Notice';
import { call, message, useEngine } from '../../engine';
import { useModels } from '../../models';
import { useSettings } from '../../settings';
import { color, font } from '../../theme';
import { Progress, megabytes } from '../../ui';
import { Card, CardButton } from './Cards';

const KINDS: ModelKind[] = ['speech', 'vision', 'scene', 'separation', 'enhance', 'object', 'voice'];

const ASK: Record<ModelKind, { Icon: LucideIcon; title: string; text: string; downloading: string }> = {
  speech: {
    Icon: AudioLines,
    title: 'Download the captions model?',
    text: 'The AI needs to know what is said in your video. Speech is recognised on this phone. The AI goes on by itself after either answer.',
    downloading: 'Downloading the captions model',
  },
  vision: {
    Icon: ScanFace,
    title: 'Download the face models?',
    text: 'The AI needs them to find faces and the person in your video. They run on this phone. The AI goes on by itself after either answer.',
    downloading: 'Downloading the face models',
  },
  scene: {
    Icon: ScanEye,
    title: 'Download the scene model?',
    text: 'The AI needs it to see what is in your clips and to follow what you name. It runs on this phone. The AI goes on by itself after either answer.',
    downloading: 'Downloading the scene model',
  },
  separation: {
    Icon: AudioLines,
    title: 'Download the voice separation model?',
    text: 'The AI needs it to split the voice from the music or noise behind it. The AI goes on by itself after either answer.',
    downloading: 'Downloading the voice separation model',
  },
  enhance: {
    Icon: Sparkles,
    title: 'Download the enhancing model?',
    text: 'The AI needs it to make small or old footage sharper and larger. The AI goes on by itself after either answer.',
    downloading: 'Downloading the enhancing model',
  },
  object: {
    Icon: Brush,
    title: 'Download the object model?',
    text: 'The AI needs it to cut an object out of your clip. It runs on this phone. The AI goes on by itself after either answer.',
    downloading: 'Downloading the object model',
  },
  voice: {
    Icon: Speech,
    title: 'Download a voice?',
    text: 'The AI needs it to read a commentary aloud. It speaks on this phone. The AI goes on by itself after either answer.',
    downloading: 'Downloading the voice',
  },
};

/** The question of `kind` with the label of its Download, which names what it adds up to once that is known. */
function useQuestion(kind: ModelKind) {
  const question = useAi((s) => s.questions[kind]);
  const speech = useModels((s) => s.speech);
  useSettings((s) => `${s.speechModel}${s.exactTiming}`);
  if (!question) return null;
  const bytes = questionBytes(question, speech);
  return { ...ASK[kind], action: bytes ? `Download ${megabytes(bytes)}` : 'Download' };
}

/** Whether the AI's tools wait for the user's answer. */
export const useAsking = () => useAi((s) => KINDS.some((kind) => s.questions[kind]));

/** What the AI's tools wait for, at the end of its steps: a question that turns into the download's progress. */
export const ModelCards = () => KINDS.map((kind) => <ModelCard key={kind} kind={kind} />);

function ModelCard({ kind }: { kind: ModelKind }) {
  const question = useQuestion(kind);
  const id = useAi((s) => s.downloads[kind]);
  const job = useEngine((s) => (id ? s.jobs[id] : undefined));
  const { Icon, title, text, downloading } = ASK[kind];
  if (question)
    return (
      <Card icon={<Icon size={16} color={color.accent} />} title={title}>
        <Text style={styles.text}>{text}</Text>
        <View style={styles.buttons}>
          <CardButton prominent label={question.action} onPress={() => answerQuestion(kind, true)} />
          <CardButton label="Not now" onPress={() => answerQuestion(kind, false)} />
        </View>
      </Card>
    );
  if (!job || job.done) return null;
  const stop = () => call('cancel', { id: job.id }).catch((e) => useEngine.setState({ error: message(e) }));
  return (
    <Card icon={<Icon size={16} color={color.accent} />} title={downloading} right={<CardButton label="Stop" onPress={stop} />}>
      <View accessible accessibilityRole="progressbar" accessibilityLabel={downloading} style={styles.bar}>
        <Progress value={job.progress ?? 0} />
        <Text style={styles.percent}>{Math.round((job.progress ?? 0) * 100)} %</Text>
      </View>
    </Card>
  );
}

/** The same questions over any screen while no AI sheet shows the conversation. */
export function ModelQuestionHost() {
  const kind = useAi((s) => (s.shown > 0 && !s.covered ? undefined : KINDS.find((kind) => s.questions[kind])));
  if (!kind) return null;
  return <Asked key={kind} kind={kind} />;
}

function Asked({ kind }: { kind: ModelKind }) {
  const question = useQuestion(kind);
  if (!question) return null;
  const notice = (
    <Notice
      asks
      Icon={question.Icon}
      title={question.title}
      text={question.text}
      action={question.action}
      onAction={() => answerQuestion(kind, true)}
      onClose={() => answerQuestion(kind, false)}
    />
  );
  if (Platform.OS !== 'ios') return notice;
  return (
    <FullWindowOverlay>
      <View style={StyleSheet.absoluteFill}>{notice}</View>
    </FullWindowOverlay>
  );
}

const styles = StyleSheet.create({
  text: { color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  buttons: { flexDirection: 'row', flexWrap: 'wrap', gap: 8 },
  bar: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  percent: { color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
});
