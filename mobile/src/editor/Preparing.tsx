import type { ReactNode } from 'react';
import { Pressable, StyleSheet, Text } from 'react-native';

import { showActionSheet } from '../ActionSheet';
import { call, edit, message, useEngine } from '../engine';
import { say } from '../Messages';
import { FIXED_TEXT, color, font } from '../theme';
import type { Job, Project } from '../types';

/** What is prepared for the project's clips in the background, those the user can stop first. */
const ORDER = ['proxy', 'matte', 'eyes', 'audio'];

const running = (s: { jobs: Record<string, Job> }) => {
  let shown: Job | null = null;
  for (const job of Object.values(s.jobs))
    if (!job.done && job.phase && ORDER.includes(job.kind)) if (!shown || ORDER.indexOf(job.kind) < ORDER.indexOf(shown.kind)) shown = job;
  return shown;
};

/** Turns off what looks for the person, or for the eyes, in the clips that show the file at `path`. */
const turnOff = (project: Project, path: string | undefined, off: { background: { type: 'none' } } | { eyeContact: false }) => {
  const assets = new Set(project.assets.filter((a) => a.path === path).map((a) => a.id));
  const clips = project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === 'media' && assets.has(c.content.assetId));
  return edit(clips.map((c) => ({ type: 'updateClip', clipId: c.id, ...off })));
};

/** What is prepared, of which file and how far, and its Stop on a tap; `children` when nothing is. */
export function Preparing({ project, children }: { project: Project; children: ReactNode }) {
  const job = useEngine(running);
  if (!job) return children;
  const percent = `${Math.round((job.progress ?? 0) * 100)} %`;
  const stop = {
    proxy: { label: 'Stop, and play the original file', run: () => call('cancel', { id: job.id }) },
    matte: { label: 'Turn Background off', run: () => turnOff(project, job.subject, { background: { type: 'none' } }) },
    eyes: { label: 'Turn Eye contact off', run: () => turnOff(project, job.subject, { eyeContact: false }) },
  }[job.kind];
  const ask = () => {
    if (!stop) return say(`${job.phase} · ${percent}`);
    showActionSheet({ title: job.phase, options: [stop.label, 'Cancel'], cancelButtonIndex: 1, userInterfaceStyle: 'dark' }, (i) => {
      if (i === 0) Promise.resolve(stop.run()).catch((e) => useEngine.setState({ error: message(e) }));
    });
  };
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={job.phase}
      accessibilityValue={{ text: percent }}
      hitSlop={{ top: 14, bottom: 14, left: 8, right: 8 }}
      onPress={ask}
      style={styles.line}>
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.text}>
        {job.phase}
      </Text>
      <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.percent}>
        {percent}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  line: { flexDirection: 'row', alignItems: 'center', gap: 5 },
  text: { flexShrink: 1, color: color.muted, fontFamily: font.medium, fontSize: 12 },
  percent: { color: color.accent, fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
});
