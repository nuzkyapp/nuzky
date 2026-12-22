import { CircleMinus, Folder, ListVideo, Share as ShareIcon, TriangleAlert } from 'lucide-react-native';
import { ScrollView, StyleSheet, Text, View } from 'react-native';

import { NO_CLIPS, TIMELINE_FORMATS, leftOutLine } from '../../../../src/lib/timelineFormats';
import { showActionSheet } from '../../ActionSheet';
import { useEngine } from '../../engine';
import { fileName } from '../../files';
import { setSettings, useSettings } from '../../settings';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Group, Row } from '../../ui';
import { useAnswer } from '../exportQuality';
import { Frame } from './Frame';
import { IconCard, SizeLine } from './Video';
import { saveTimeline, shareTimeline, useExporting } from './exporting';
import { fileSize } from './size';

/** What the timeline file would hold: its captions, the media that goes with it, and what stays in Nuzky. */
type Plan = { captions: string[]; leftOut: string[]; files: number; bytes: number };

/** The cut for another editor on a computer: the timeline with its captions and a folder with copies of its media. */
export function TimelineExport({ project }: { project: Project }) {
  const busy = useExporting((s) => s.busy);
  const chosen = useSettings((s) => s.exportTimeline);
  const epoch = useEngine((s) => s.snapshot?.sessionEpoch);
  const format = TIMELINE_FORMATS.find((f) => f.id === chosen) ?? TIMELINE_FORMATS[0];
  const { answer, error, asking } = useAnswer<Plan>('timelinePlan', { name: fileName(project.name), format: format.id, epoch });
  const plan = asking ? null : answer;
  const chooseFormat = () =>
    showActionSheet(
      {
        title: 'Editor',
        options: [...TIMELINE_FORMATS.map((f) => f.label), 'Cancel'],
        cancelButtonIndex: TIMELINE_FORMATS.length,
        userInterfaceStyle: 'dark',
      },
      (i) => TIMELINE_FORMATS[i] && setSettings({ exportTimeline: TIMELINE_FORMATS[i].id }),
    );
  const empty = !!error && project.tracks.every((t) => t.kind === 'text' || t.clips.every((c) => c.content.type !== 'media'));
  const why = empty ? NO_CLIPS : (error ?? (plan ? null : 'Nuzky is still reading the timeline.'));
  const captions = plan?.captions ?? [];
  return (
    <Frame
      stage={
        <View style={styles.stage}>
          {why && error ? (
            <Text style={styles.why}>{why}</Text>
          ) : (
            plan && <LeftOut lines={plan.leftOut} captions={captions.length > 0} editor={format.label} />
          )}
        </View>
      }
      settings={
        <Group>
          <Row label="Editor" value={format.label} detail={`.${format.id}`} disabled={busy} onPress={chooseFormat} />
          <Row label="Captions" value={captions.length > 0 ? captions.join(' · ') : 'None'} />
          <Row label="Media" value={plan ? `${plan.files} ${plan.files === 1 ? 'file' : 'files'}` : ' '} />
        </Group>
      }
      line={<SizeLine size={plan && fileSize(plan.bytes)} facts="with the media" />}
      action={{ label: 'Save to Files', Icon: Folder, why, onPress: () => plan && saveTimeline(format.id, plan.bytes) }}
      second={{ label: 'Share', Icon: ShareIcon, why, onPress: () => shareTimeline(format.id) }}
    />
  );
}

/** What to do again in the other editor: missing media first, with a warning. */
function LeftOut({ lines, captions, editor }: { lines: string[]; captions: boolean; editor: string }) {
  if (lines.length === 0)
    return (
      <View accessible style={styles.all}>
        <IconCard size={160} Icon={ListVideo} />
        <Text style={styles.allText}>{`Everything moves to ${editor}.${captions ? ' Captions lose their style.' : ''}`}</Text>
      </View>
    );
  return (
    <>
      <Text style={styles.head}>These stay in Nuzky:</Text>
      <ScrollView style={styles.list} contentContainerStyle={styles.lines}>
        {lines.map((line) => {
          const { what, count, missing } = leftOutLine(line);
          const Icon = missing ? TriangleAlert : CircleMinus;
          return (
            <View key={line} accessible style={styles.line}>
              <Icon size={16} color={missing ? color.warn : color.muted} />
              <Text style={styles.what}>{what}</Text>
              {count && <Text style={styles.count}>{count}</Text>}
            </View>
          );
        })}
      </ScrollView>
    </>
  );
}

const styles = StyleSheet.create({
  stage: { flex: 1, paddingHorizontal: 16, justifyContent: 'center', gap: 8 },
  why: { color: color.muted, fontFamily: font.regular, fontSize: 14, textAlign: 'center' },
  all: { alignItems: 'center', gap: 20 },
  allText: { color: color.fg, fontFamily: font.medium, fontSize: 15, textAlign: 'center' },
  head: { color: color.muted, fontFamily: font.regular, fontSize: 13, paddingHorizontal: 4 },
  list: { flexGrow: 0, borderRadius: 20, backgroundColor: color.panel },
  lines: { paddingHorizontal: 16, paddingVertical: 4 },
  line: { minHeight: 40, paddingVertical: 8, flexDirection: 'row', alignItems: 'center', gap: 10 },
  what: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  count: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
});
