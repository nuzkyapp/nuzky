import { Square } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { stopWork, useEngine } from '../engine';
import { Glass } from '../Glass';
import { FIXED_TEXT, color, font } from '../theme';
import { Progress } from '../ui';
import { projectWork, workText } from '../work';

/** Whether the open project has work that goes on while the projects show. */
export const useWorking = () => useEngine((s) => projectWork(s) !== null);

/** What the open project's work does, under the last project's name in place of its length. */
export function WorkLine() {
  const job = useEngine(projectWork);
  if (!job) return null;
  return (
    <View style={styles.line}>
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.text}>
        {workText(job)}
      </Text>
      <View style={styles.bar}>{job.progress !== undefined && <Progress value={job.progress} />}</View>
    </View>
  );
}

/** Stops the open project's work, over the corner of the last project, which is one button of its own. */
export function StopWork() {
  const job = useEngine(projectWork);
  if (!job) return null;
  return (
    <Glass radius={22} tint="#26262a80" shadow={false} style={styles.corner}>
      <Pressable accessibilityRole="button" accessibilityLabel={`Stop: ${workText(job)}`} onPress={() => stopWork(job)} style={styles.stop}>
        <Square size={14} color="#fff" fill="#fff" />
      </Pressable>
    </Glass>
  );
}

const styles = StyleSheet.create({
  line: { gap: 6, minWidth: 170, marginTop: 3 },
  bar: { flexDirection: 'row', minHeight: 4 },
  corner: { position: 'absolute', bottom: 0, right: 20 },
  text: { color: '#fff', fontFamily: font.medium, fontSize: 15, fontVariant: ['tabular-nums'] },
  stop: { width: 44, height: 44, alignItems: 'center', justifyContent: 'center' },
});
