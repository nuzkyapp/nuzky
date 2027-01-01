import { File } from 'expo-file-system';
import { Image } from 'expo-image';
import { ChevronLeft, type LucideIcon } from 'lucide-react-native';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { call, useEngine } from '../../engine';
import { Glass } from '../../Glass';
import { leftPageOf, rightPage, useRoom, useWhole } from '../../layout';
import { Screen } from '../../Screen';
import { useSettings } from '../../settings';
import { FIXED_TEXT, LARGE_TEXT, color, font, gallery, time } from '../../theme';
import type { Job, Project } from '../../types';
import { Button, GlassButton, Group, NavBar, Segmented } from '../../ui';
import { PanelHead } from '../parts';
import { projectDuration } from '../state';
import { closeExport, stopExport, useExporting, type What } from './exporting';
import { fit } from './size';

const WHAT: { value: What; label: string }[] = [
  { value: 'video', label: 'Video' },
  { value: 'audio', label: 'Audio' },
  { value: 'timeline', label: 'Timeline' },
  { value: 'recap', label: 'Recap' },
];

/** What the main button does, and why it cannot now. */
type Action = { label: string; Icon?: LucideIcon; why?: string | null; onPress: () => void };

type Props = {
  /** What is exported, over the settings. */
  stage: ReactNode;
  settings: ReactNode;
  /** The file's size and format. */
  line?: ReactNode;
  /** What the user should know before pressing the button. */
  note?: string | null;
  action: Action;
  second?: Action;
};

/** The export screen around the settings of one kind of file. */
export function Frame(props: Props) {
  return (
    <View accessibilityViewIsModal style={[StyleSheet.absoluteFill, styles.screen]}>
      <Screen uses="pages">
        <Parts {...props} />
      </Screen>
    </View>
  );
}

function Parts({ stage, settings, line, note, action, second }: Props) {
  const room = useRoom();
  const whole = useWhole();
  const insets = useSafeAreaInsets();
  const { layout } = whole;
  const page = leftPageOf(whole);
  const what = useExporting((s) => s.what);
  const busy = useExporting((s) => s.busy);
  const still = useExporting((s) => s.dragging);
  const tabs = (
    <View style={[styles.tabs, page && styles.edgeless]}>
      <Segmented
        label="What to export"
        fill
        options={WHAT}
        value={what}
        disabled={busy}
        onChange={(what) => useExporting.setState({ what })}
        segmentStyle={styles.tab}
      />
    </View>
  );
  const rows = (
    <View style={[styles.settings, page && styles.edgeless]}>
      {settings}
      {line && <View style={[styles.line, busy && styles.dimmed]}>{line}</View>}
    </View>
  );
  const footer = (
    <View style={[styles.footer, page && styles.edgeless, { paddingBottom: Math.max(insets.bottom, 16) }]}>
      {!busy && !!note && <Text style={styles.note}>{note}</Text>}
      {busy ? (
        <Progress />
      ) : (
        <View style={styles.buttons}>
          <Button label={action.label} Icon={action.Icon} reason={action.why} onPress={action.onPress} style={styles.main} />
          {second && <Button kind="raised" label={second.label} Icon={second.Icon} reason={second.why} onPress={second.onPress} />}
        </View>
      )}
    </View>
  );
  const padding = { paddingTop: insets.top, paddingLeft: insets.left, paddingRight: insets.right };
  const bar = (
    <NavBar
      left={<GlassButton Icon={ChevronLeft} label="Back to editor" disabled={busy} onPress={closeExport} />}
      title="Export"
      style={[styles.nav, page && styles.edgeless]}
    />
  );
  if (layout === 'phone' && room.width > room.height)
    return (
      <View style={[styles.flex, padding]}>
        {bar}
        <View style={styles.sideways}>
          <View style={styles.stage}>{stage}</View>
          <View style={styles.side}>
            <ScrollView
              scrollEnabled={!still}
              alwaysBounceVertical={false}
              style={styles.scroll}
              contentContainerStyle={styles.sideContent}>
              {tabs}
              {rows}
            </ScrollView>
            {footer}
          </View>
        </View>
      </View>
    );
  const side = layout === 'sideways' ? Math.min(SIDE, room.width * 0.6) : 0;
  const beside = page ?? (side > 0 ? { left: 0, top: 0, width: room.width - side, height: room.height } : null);
  return (
    <View style={[styles.flex, padding, page && rightPage(whole), side > 0 && { paddingLeft: room.width - side }]}>
      <View style={layout === 'stacked' ? { height: whole.height / 2 - 20 - insets.top } : styles.loose}>
        {bar}
        {tabs}
        <View style={[styles.stage, beside && [styles.stageBeside, beside, { paddingBottom: insets.bottom }]]}>{stage}</View>
      </View>
      <ScrollView
        scrollEnabled={!still}
        alwaysBounceVertical={false}
        style={[styles.scroll, beside && styles.scrollBeside, layout === 'stacked' && styles.scrollUnder]}>
        {rows}
      </ScrollView>
      {footer}
    </View>
  );
}

/** The width of the settings beside the picture. */
const SIDE = 390;

/** Phases the percentage says enough about. */
const PLAIN_PHASES = ['Rendering', 'Rendering recap'];

function Progress() {
  const id = useExporting((s) => s.job);
  const copying = useExporting((s) => s.copying);
  const intoPhotos = useExporting((s) => s.what === 'video' || s.what === 'recap');
  const saves = useSettings((s) => s.saveToAlbum) && intoPhotos;
  const job = useEngine((s): Job | null => (id ? (s.jobs[id] ?? null) : null));
  const part = copying ? copying.done / Math.max(1, copying.of) : job?.done ? 1 : (job?.progress ?? 0);
  const left = useTimeLeft(id, part);
  const phase = job?.phase && !PLAIN_PHASES.includes(job.phase) ? job.phase : 'Exporting';
  const says = copying
    ? `Copying ${Math.min(copying.done + 1, copying.of)} of ${copying.of}`
    : !job
      ? 'Starting'
      : job.done
        ? saves
          ? `Saving to ${gallery}`
          : 'Finishing'
        : phase;
  const stops = !!copying || (!!job && !job.done);
  const percent = Math.round(part * 100);
  return (
    <>
      <View style={styles.progressRow}>
        <View
          accessible
          accessibilityRole="progressbar"
          accessibilityLabel={left ? `${says}, ${left}` : says}
          accessibilityValue={{ min: 0, max: 100, now: percent }}
          style={styles.progress}>
          <View style={[styles.progressFill, { width: `${percent}%` }]} />
          <View style={styles.progressText}>
            <View style={styles.progressWords}>
              <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.progressLabel}>
                {says}
              </Text>
              {left && (
                <Text numberOfLines={1} maxFontSizeMultiplier={FIXED_TEXT} style={styles.progressLeft}>
                  {left}
                </Text>
              )}
            </View>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.progressLabel}>
              {percent}%
            </Text>
          </View>
        </View>
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: !stops }}
          disabled={!stops}
          onPress={stopExport}
          style={[styles.cancel, !stops && styles.dimmed]}>
          <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.cancelLabel}>
            Cancel
          </Text>
        </Pressable>
      </View>
      {job?.staysOpen && !job.done && <Text style={styles.note}>Keep Nuzky open until the export finishes.</Text>}
    </>
  );
}

/** How long the job `id` still takes at the pace it has kept so far, once that pace says something. */
function useTimeLeft(id: string | null, progress: number): string | null {
  const started = useRef<{ id: string | null; at: number }>({ id: null, at: 0 });
  if (started.current.id !== id) started.current = { id, at: Date.now() };
  const elapsed = (Date.now() - started.current.at) / 1000;
  if (!id || progress < 0.03 || progress >= 1 || elapsed < 3) return null;
  const seconds = (elapsed * (1 - progress)) / progress;
  return seconds < 60 ? `About ${Math.max(5, Math.round(seconds / 5) * 5)} s left` : `About ${Math.round(seconds / 60)} min left`;
}

/** Settings behind a row, in the place of the rows until its check closes them. */
export function Page({ title, detail, onClose, children }: { title: string; detail?: string; onClose: () => void; children: ReactNode }) {
  return (
    <View style={styles.page}>
      <PanelHead title={title} detail={detail} onClose={onClose} />
      <Group>{children}</Group>
    </View>
  );
}

/** What goes into the file, with the project's name and `facts` under it. */
export function Stage({ project, facts, children }: { project: Project; facts: string; children: (box: Box) => ReactNode }) {
  const [box, setBox] = useState<Box | null>(null);
  return (
    <>
      <View style={styles.box} onLayout={(e) => setBox(e.nativeEvent.layout)}>
        {box && box.height > 0 && children(box)}
      </View>
      <View style={styles.meta}>
        <Text numberOfLines={1} maxFontSizeMultiplier={LARGE_TEXT} style={styles.name}>
          {project.name}
        </Text>
        <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.facts}>
          {facts}
        </Text>
      </View>
    </>
  );
}

type Box = { width: number; height: number };

/** The narrowest picture with room for the length of an hour of video. */
const LENGTH_FITS = 90;

/** The video's frame at `tUs`, as large as `box` lets it be, with its length `durationUs` where it has the room. */
export function Picture({ project, box, tUs, durationUs }: { project: Project; box: Box; tUs: number; durationUs?: number }) {
  const uri = usePicture(project, tUs);
  const page = leftPageOf(useWhole());
  const size = fit(project.canvas.width / project.canvas.height, Math.min(box.width - 32, page ? box.width : 358), Math.min(box.height, page ? box.height : 356));
  return (
    <View style={[styles.card, size]}>
      <View style={styles.cardInside}>
        {uri && <Image source={{ uri }} contentFit="cover" cachePolicy="memory" style={StyleSheet.absoluteFill} />}
        {durationUs !== undefined && size.width >= LENGTH_FITS && (
          <Glass radius={10} tint="#00000066" shadow={false}>
            <Text maxFontSizeMultiplier={FIXED_TEXT} style={styles.duration}>
              {time(durationUs)}
            </Text>
          </Glass>
        )}
      </View>
      <View pointerEvents="none" style={styles.cardRim} />
    </View>
  );
}

/** Nothing plays at the video's very end, so it shows a moment before. */
const LAST_US = 100_000;

/** The frame at `tUs`, drawn one at a time: while a finger moves `tUs`, those it has left meanwhile are skipped. Only the
 * file that shows is kept. */
function usePicture(project: Project, tUs: number) {
  const [uri, setUri] = useState<string | null>(null);
  const wanted = useRef(tUs);
  const drawing = useRef(false);
  const alive = useRef(true);
  const before = useRef<string | null>(null);
  const { width, height } = project.canvas;
  const last = projectDuration(project) - LAST_US;
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    wanted.current = tUs;
    if (drawing.current) return;
    drawing.current = true;
    const k = 1080 / Math.max(width, height);
    const size = { width: Math.round(width * k) & ~1, height: Math.round(height * k) & ~1 };
    const draw = async () => {
      for (let at = -1; alive.current && at !== wanted.current;) {
        at = wanted.current;
        const path = await call<string>('frame', { tUs: Math.round(Math.max(0, Math.min(at, last))), ...size }).catch(() => null);
        if (!path || !alive.current) continue;
        setUri(`file://${path}`);
        if (before.current) new File(`file://${before.current}`).delete();
        before.current = path;
      }
      drawing.current = false;
    };
    draw();
  }, [tUs, width, height, last]);
  return uri;
}

export const styles = StyleSheet.create({
  screen: { backgroundColor: color.bg },
  flex: { flex: 1 },
  /** On two pages the page itself keeps its sides free. */
  edgeless: { paddingHorizontal: 0 },
  loose: { display: 'contents' },
  stageBeside: { position: 'absolute', flex: 0, paddingTop: 20 },
  scrollBeside: { flexGrow: 1, flexBasis: 0, marginTop: 12 },
  scrollUnder: { flexGrow: 1, flexBasis: 0, marginTop: 40 },
  nav: { height: 48, paddingTop: 4 },
  tabs: { paddingHorizontal: 16, paddingTop: 8 },
  tab: { minHeight: 38 },
  stage: { flex: 1, paddingTop: 12, paddingBottom: 12, gap: 10, overflow: 'hidden' },
  scroll: { flexGrow: 0 },
  box: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  card: { borderRadius: 20, backgroundColor: color.raised, boxShadow: '0px 16px 40px #00000099' },
  cardInside: { flex: 1, borderRadius: 20, overflow: 'hidden', padding: 10, justifyContent: 'flex-end', alignItems: 'flex-start' },
  cardRim: { ...StyleSheet.absoluteFill, borderRadius: 20, borderWidth: 1, borderColor: '#ffffff1a' },
  duration: {
    paddingVertical: 4,
    paddingHorizontal: 8,
    color: '#fff',
    fontFamily: font.semibold,
    fontSize: 12,
    letterSpacing: 0.2,
    fontVariant: ['tabular-nums'],
  },
  meta: { alignItems: 'center', gap: 2, paddingHorizontal: 16 },
  name: { color: color.fg, fontFamily: font.semibold, fontSize: 17 },
  facts: { color: color.muted, fontFamily: font.regular, fontSize: 13, textAlign: 'center', fontVariant: ['tabular-nums'] },
  settings: { paddingHorizontal: 16, paddingBottom: 12, gap: 12 },
  page: { gap: 8 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 6, paddingHorizontal: 4 },
  lineMain: { color: color.fg, fontFamily: font.semibold, fontSize: 15, fontVariant: ['tabular-nums'] },
  lineMore: { flex: 1, color: color.subtle, fontFamily: font.regular, fontSize: 13 },
  lineEnd: { color: color.muted, fontFamily: font.regular, fontSize: 13, fontVariant: ['tabular-nums'] },
  dimmed: { opacity: 0.5 },
  footer: { paddingTop: 4, paddingHorizontal: 16, gap: 10 },
  buttons: { flexDirection: 'row', gap: 10 },
  main: { flex: 1 },
  note: { color: color.muted, fontFamily: font.regular, fontSize: 13, textAlign: 'center' },
  progressRow: { flexDirection: 'row', gap: 10 },
  progress: { flex: 1, height: 52, borderRadius: 26, overflow: 'hidden', backgroundColor: color.raised },
  // React Native takes a percentage of a box from inside its padding, so the padding is the labels' own.
  progressFill: { position: 'absolute', left: 0, top: 0, bottom: 0, backgroundColor: color.accentStrong },
  progressText: { flex: 1, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', gap: 12, paddingHorizontal: 20 },
  progressWords: { flex: 1 },
  progressLabel: { color: '#fff', fontFamily: font.semibold, fontSize: 16, fontVariant: ['tabular-nums'] },
  progressLeft: { color: '#ffffffcc', fontFamily: font.medium, fontSize: 12, fontVariant: ['tabular-nums'] },
  cancel: { height: 52, borderRadius: 26, paddingHorizontal: 20, backgroundColor: color.raised, justifyContent: 'center' },
  cancelLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 16 },
  sideways: { flex: 1, flexDirection: 'row' },
  side: { width: SIDE },
  sideContent: { gap: 12 },
});
