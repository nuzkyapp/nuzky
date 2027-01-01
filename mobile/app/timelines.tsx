import { useRouter } from 'expo-router';
import { Check, Ellipsis, Pencil, Plus } from 'lucide-react-native';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { FORMATS, formatLabel, sameRatio } from '../../src/lib/presets';
import type { TimelineInfo } from '../../src/lib/types';
import { showActionSheet } from '../src/ActionSheet';
import { useLock } from '../src/editor/state';
import { useEngine } from '../src/engine';
import { renameOpen } from '../src/library';
import { sayWhy } from '../src/Messages';
import { SheetRows } from '../src/team/parts';
import { color, font, time } from '../src/theme';
import { addTimeline, deleteTimeline, duplicateTimeline, goToTimeline, moveTimeline, renameTimeline } from '../src/timelines';
import { FitSheet, Row, SheetScroll } from '../src/ui';

type Choice = { label: string; run: () => unknown; danger?: boolean };

function choose(title: string, choices: Choice[]) {
  const red = choices.findIndex((c) => c.danger);
  showActionSheet(
    {
      title,
      options: [...choices.map((c) => c.label), 'Cancel'],
      cancelButtonIndex: choices.length,
      destructiveButtonIndex: red < 0 ? undefined : red,
      userInterfaceStyle: 'dark',
    },
    (i) => choices[i]?.run(),
  );
}

const SHAPE = 16;

/** The outline of a timeline's format. */
function Shape({ width, height, on }: { width: number; height: number; on: boolean }) {
  const k = SHAPE / Math.max(width, height);
  return (
    <View style={styles.shapeBox}>
      <View style={[styles.shape, { width: width * k, height: height * k, borderColor: on ? color.accent : color.muted }]} />
    </View>
  );
}

/** The timelines of the open project: open one, make another, or change one. */
export default function Timelines() {
  const router = useRouter();
  const lock = useLock();
  const snapshot = useEngine((s) => s.snapshot);
  if (!snapshot) return null;
  const { timelines, project } = snapshot;
  const open = timelines.find((t) => t.open) ?? timelines[0];

  const then = (work: Promise<unknown>) => {
    router.back();
    void work;
  };
  const press = (t: TimelineInfo) => (t.open ? router.back() : lock ? sayWhy(lock) : then(goToTimeline(t.id)));
  const copies = (t: TimelineInfo): Choice[] =>
    FORMATS.filter((f) => !sameRatio(f, t)).map((f) => ({ label: `Copy in ${f.label} · ${f.hint}`, run: () => then(duplicateTimeline(t, f)) }));
  const add = () =>
    choose('New timeline', [
      { label: 'Empty timeline', run: () => then(addTimeline()) },
      ...(open.clips > 0 ? [{ label: `Copy of “${open.name}”`, run: () => then(duplicateTimeline(open)) }, ...copies(open)] : []),
    ]);
  const more = (t: TimelineInfo, i: number) =>
    choose(t.name, [
      { label: 'Rename', run: () => renameTimeline(t) },
      ...(t.clips > 0
        ? [
            { label: 'Duplicate', run: () => then(duplicateTimeline(t)) },
            { label: 'Duplicate in another format', run: () => choose(t.name, copies(t)) },
          ]
        : []),
      ...(i > 0 ? [{ label: 'Move up', run: () => moveTimeline(t, i - 1) }] : []),
      ...(i < timelines.length - 1 ? [{ label: 'Move down', run: () => moveTimeline(t, i + 1) }] : []),
      ...(timelines.length > 1 ? [{ label: 'Delete', run: () => deleteTimeline(t), danger: true }] : []),
    ]);

  return (
    <FitSheet title="Timelines">
      <SheetScroll upTo={0.7} style={styles.content}>
        <View style={styles.rows}>
          {timelines.map((t, i) => {
            const detail = `${time(t.durationUs)} · ${formatLabel(t.width, t.height)}`;
            return (
              <View key={t.id} style={[styles.row, i > 0 && styles.divided]}>
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={`${t.name}, ${detail}`}
                  accessibilityState={{ selected: t.open, disabled: !t.open && !!lock }}
                  accessibilityHint={t.open ? undefined : (lock ?? 'Opens this timeline')}
                  onPress={() => press(t)}
                  style={[styles.name, !t.open && !!lock && styles.dimmed]}>
                  <Shape width={t.width} height={t.height} on={t.open} />
                  <View style={styles.words}>
                    <Text numberOfLines={1} style={styles.label}>
                      {t.name}
                    </Text>
                    <Text style={styles.detail}>{detail}</Text>
                  </View>
                  {t.open && <Check size={18} color={color.accent} strokeWidth={2.5} />}
                </Pressable>
                <Pressable
                  accessibilityRole="button"
                  accessibilityLabel={`More for ${t.name}`}
                  accessibilityHint={lock ?? undefined}
                  accessibilityState={{ disabled: !!lock }}
                  onPress={() => (lock ? sayWhy(lock) : more(t, i))}
                  style={[styles.more, !!lock && styles.dimmed]}>
                  <Ellipsis size={20} color={color.muted} />
                </Pressable>
              </View>
            );
          })}
        </View>
        <SheetRows>
          <Row Icon={Plus} label="New timeline" acts reason={lock} onPress={add} />
          <Row Icon={Pencil} label="Rename project" value={project.name} acts reason={lock} onPress={() => renameOpen(project.name)} />
        </SheetRows>
      </SheetScroll>
    </FitSheet>
  );
}

const styles = StyleSheet.create({
  content: { paddingHorizontal: 16, gap: 14 },
  rows: { borderRadius: 20, backgroundColor: '#ffffff0a', overflow: 'hidden' },
  row: { flexDirection: 'row', alignItems: 'center' },
  divided: { borderTopWidth: 1, borderTopColor: color.hairline },
  name: { flex: 1, minHeight: 60, flexDirection: 'row', alignItems: 'center', gap: 12, paddingLeft: 16, paddingVertical: 8 },
  more: { width: 52, minHeight: 60, alignItems: 'center', justifyContent: 'center' },
  dimmed: { opacity: 0.4 },
  shapeBox: { width: 20, alignItems: 'center' },
  shape: { borderWidth: 1.5, borderRadius: 2 },
  words: { flex: 1, gap: 2 },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 16 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
});
