import type { ReactNode } from 'react';
import { Pressable, StyleSheet, Text } from 'react-native';

import { showActionSheet } from '../ActionSheet';
import { call, edit, message, stopWork, useEngine } from '../engine';
import { say } from '../Messages';
import { FIXED_TEXT, color, font } from '../theme';
import type { Job, Project } from '../types';
import { projectWork } from '../work';

/** What is prepared for the project's clips in the background, those the user can stop first. */
const ORDER = ['proxy', 'matte', 'eyes', 'stabilize', 'object', 'audio'];

const running = (s: { jobs: Record<string, Job> }) => {
  let shown: Job | null = null;
  for (const job of Object.values(s.jobs))
    if (!job.done && job.phase && ORDER.includes(job.kind)) if (!shown || ORDER.indexOf(job.kind) < ORDER.indexOf(shown.kind)) shown = job;
  return shown;
};

/** Turns off what looks for the person or the eyes, or measures the camera's motion, in the clips that show the files at `paths`. */
export const turnOff = (project: Project, paths: (string | undefined)[], off: { background: { type: 'none' } } | { eyeContact: false } | { stabilize: { type: 'none' } } | { cutout: { type: 'none' } }) => {
  const assets = new Set(project.assets.filter((a) => paths.includes(a.path)).map((a) => a.id));
  const clips = project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === 'media' && assets.has(c.content.assetId));
  return edit(clips.map((c) => ({ type: 'updateClip', clipId: c.id, ...off })));
};

/** What the user started that goes on with its panel closed, such as captions or measuring a video to cut like. The AI says
 * so itself. */
const started = (s: { jobs: Record<string, Job> }) => {
  const job = projectWork(s) ?? Object.values(s.jobs).findLast((job) => job.kind === 'template' && job.lasting && !job.done);
  return !job || job.kind === 'ai' ? null : job;
};

/** What the user started or Nuzky prepares, of which file and how far, and its Stop on a tap; `children` when nothing
 * runs. */
export function Preparing({ project, children }: { project: Project; children: ReactNode }) {
  const work = useEngine(started);
  const preparing = useEngine(running);
  const job = work ?? preparing;
  if (!job) return children;
  const what = work ? work.label : job.phase;
  const percent = job.progress ? `${Math.round(job.progress * 100)}%` : '';
  const stop = work
    ? { label: 'Stop', run: () => stopWork(work) }
    : {
        proxy: { label: 'Stop, and play the original file', run: () => call('cancel', { id: job.id }) },
        matte: { label: 'Turn Background off', run: () => turnOff(project, [job.subject], { background: { type: 'none' } }) },
        eyes: { label: 'Turn Eye contact off', run: () => turnOff(project, [job.subject], { eyeContact: false }) },
        stabilize: { label: 'Turn Stabilization off', run: () => turnOff(project, [job.subject], { stabilize: { type: 'none' } }) },
        object: { label: 'Clear Cut out object', run: () => turnOff(project, [job.subject], { cutout: { type: 'none' } }) },
      }[job.kind];
  const ask = () => {
    if (!stop) return say([what, percent].filter(Boolean).join(' · '));
    showActionSheet({ title: what, options: [stop.label, 'Cancel'], cancelButtonIndex: 1, userInterfaceStyle: 'dark' }, (i) => {
      if (i === 0) Promise.resolve(stop.run()).catch((e) => useEngine.setState({ error: message(e) }));
    });
  };
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={what}
      accessibilityValue={{ text: percent }}
      hitSlop={{ top: 14, bottom: 14, left: 8, right: 8 }}
      onPress={ask}
      style={styles.line}>
      <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.text}>
        {what}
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
