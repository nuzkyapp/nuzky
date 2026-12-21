import {
  AudioWaveform,
  PanelLeftClose,
  PanelRightClose,
  Proportions,
  Scissors,
  Snowflake,
  SquareDashedMousePointer,
  TextCursorInput,
  Trash2,
  ZoomIn,
  type LucideIcon,
} from 'lucide-react-native';
import { useState } from 'react';
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { acceptSnapshot, call, edit, message, useEngine } from '../../engine';
import { Glass } from '../../Glass';
import { color, font, liquidGlass, time } from '../../theme';
import type { Clip, CutLevel, Project, Snapshot, TranscriptView } from '../../types';
import { MAIN_TRACK, mainClips, openPanel, select, useEditor, useEditorWidth, useLock } from '../state';
import { ToolPanel } from '../ToolPanel';

export type { TranscriptView };

/** The steps of the slider for how tight transcript cuts are, 1 to 5, as the desktop names them. */
export const CUT_LEVEL_NAMES = ['Natural', 'Relaxed', 'Balanced', 'Tight', 'Aggressive'];
const DEFAULT_CUT_LEVEL = 3;

/** The step the creator chose for every project, on the phone or the computer, or the one their style suggests. */
export const cutLevel = () =>
  call<CutLevel>('cutLevel')
    .then((c) => c.level)
    .catch(() => DEFAULT_CUT_LEVEL);

export const setCutLevel = (level: number) => call<CutLevel>('setCutLevel', { level });

type Cut = { snapshot: Snapshot; startUs: number; removedUs: number };

export const seconds = (us: number) => `${(us / 1e6).toFixed(1)} s`;

const seek = (tUs: number) => {
  useEngine.setState((s) => ({ transport: { ...s.transport, tUs } }));
  call('seek', { tUs }).catch(() => {});
};

/** Cuts words or pauses as one undo step and puts the playhead where what followed them now starts. */
export async function cutSpeech(
  method: 'cutWords' | 'removePauses',
  args: { key: string; level: number; delete?: [number, number][]; only?: number[] },
) {
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  const done = await call<Cut>(method, { ...args, epoch });
  acceptSnapshot(done.snapshot);
  seek(done.startUs);
  return done;
}

export async function removePauses(view: TranscriptView) {
  const done = await cutSpeech('removePauses', { key: view.key, level: view.level });
  return `Removed ${view.pauses.length} ${view.pauses.length === 1 ? 'pause' : 'pauses'} · ${seconds(done.removedUs)}`;
}

const playhead = () => Math.round(useEngine.getState().transport.tUs);

const inside = (project: Project, at: number) => (c: Clip) => {
  const frame = 1e6 / project.canvas.fps;
  return at > c.startUs + frame && at < c.startUs + c.durationUs - frame;
};

const why = (target: Clip | string) => (typeof target === 'string' ? target : null);

function splitTarget(project: Project, at: number): Clip | string {
  return mainClips(project).find(inside(project, at)) ?? 'Move the playhead inside a clip to split it.';
}

async function splitHere(project: Project) {
  const at = playhead();
  const clip = splitTarget(project, at);
  if (typeof clip === 'string') throw new Error(clip);
  await edit([{ type: 'splitClip', clipId: clip.id, atUs: at }]);
}

function sideTarget(project: Project, at: number, clip?: Clip): Clip | string {
  const target = clip ?? mainClips(project).find(inside(project, at));
  if (target && inside(project, at)(target)) return target;
  const touched = [...(clip ? [clip] : []), ...mainClips(project)].some((c) => at >= c.startUs && at <= c.startUs + c.durationUs);
  const move = touched ? "Move the playhead at least a frame away from the clip's edge" : 'Move the playhead over a clip';
  return `${move} to delete one side of it.`;
}

/**
 * Deletes the part of `clip`, else of the main-track clip under the playhead, left or right of the playhead, as the
 * desktop's Q and W: on the main track the time goes from every linked track, another clip is trimmed.
 */
export async function deleteSide(project: Project, side: 'left' | 'right', clip?: Clip) {
  const at = playhead();
  const target = sideTarget(project, at, clip);
  if (typeof target === 'string') throw new Error(target);
  const end = target.startUs + target.durationUs;
  if (mainClips(project).some((c) => c.id === target.id)) {
    const keepTrackIds = project.unlinked ? project.tracks.filter((t) => t.id !== MAIN_TRACK).map((t) => t.id) : null;
    const range = side === 'left' ? { startUs: target.startUs, endUs: at } : { startUs: at, endUs: end };
    await edit([{ type: 'rippleDeleteRanges', ranges: [range], keepTrackIds }]);
    if (side === 'left') seek(target.startUs);
    return;
  }
  const c = target.content;
  const sourceInUs = c.type === 'media' ? c.sourceInUs + Math.round((at - target.startUs) * c.speed) : null;
  await edit([
    side === 'right'
      ? { type: 'trimClip', clipId: target.id, startUs: target.startUs, durationUs: at - target.startUs, sourceInUs: null }
      : { type: 'trimClip', clipId: target.id, startUs: at, durationUs: end - at, sourceInUs },
  ]);
}

/** Whether Freeze frame can hold a frame of the clip: a video playing, not an image or a freeze frame already. */
export function freezable(project: Project, clip: Clip) {
  const c = clip.content;
  return c.type === 'media' && c.speed !== 0 && project.assets.find((a) => a.id === c.assetId)?.kind === 'video';
}

function freezeTarget(project: Project, at: number, clip?: Clip): Clip | string {
  const under = (c: Clip) => at >= c.startUs && at < c.startUs + c.durationUs;
  const target = clip ?? mainClips(project).find(under);
  if (!target || target.content.type !== 'media') return 'Move the playhead over a video clip to freeze its frame.';
  if (target.content.speed === 0) return 'This clip is already a freeze frame.';
  if (!freezable(project, target)) return 'An image is already still. Move the playhead over a video clip.';
  if (!under(target)) return 'Move the playhead over this clip to freeze its frame.';
  return target;
}

/** Holds the frame under the playhead of `clip`, else of the main-track clip there, for 3 s between its halves. */
export async function freezeFrame(project: Project, clip?: Clip) {
  const at = playhead();
  const target = freezeTarget(project, at, clip);
  if (typeof target === 'string') throw new Error(target);
  await edit([{ type: 'freezeFrame', clipId: target.id, atUs: at, durationUs: null }]);
}

/** Copies the clip right after itself, or as a layer on a new track right above its own, and selects the copy. */
export async function duplicate(clip: Clip, asLayer = false) {
  const done = await edit([asLayer ? { type: 'duplicateAsLayer', clipIds: [clip.id] } : { type: 'duplicateClip', clipId: clip.id }]);
  const copy = done.select[0];
  const track = done.project.tracks.find((t) => t.clips.some((c) => c.id === copy));
  if (track) select({ trackId: track.id, clipId: copy });
}

async function pauses() {
  const view = await call<TranscriptView>('transcript', { level: await cutLevel() });
  if (view.untranscribed.length > 0 || view.words.length === 0) throw new Error('Make captions first, so Nuzky knows the words.');
  if (view.pauses.length === 0) return `No pauses longer than ${seconds(view.tightness.pauseUs)}`;
  return removePauses(view);
}

export function EditTool({ project }: { project: Project }) {
  const half = (useEditorWidth() - 24 - 32 - 10) / 2;
  const quarter = (useEditorWidth() - 24 - 32) / 4;
  const lock = useLock();
  const [busy, setBusy] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const splitWhy = useEngine((s) => why(splitTarget(project, Math.round(s.transport.tUs))));
  const sideWhy = useEngine((s) => why(sideTarget(project, Math.round(s.transport.tUs))));
  const freezeWhy = useEngine((s) => why(freezeTarget(project, Math.round(s.transport.tUs))));
  const run =
    (id: string, work: () => Promise<string | void>, blocked: string | null = null) =>
    async () => {
      if (lock || blocked) return useEngine.setState({ error: lock || blocked });
      setBusy(id);
      try {
        setSaid((await work()) || null);
      } catch (e) {
        useEngine.setState({ error: message(e) });
      } finally {
        setBusy(null);
      }
    };
  const actions: { id: string; label: string; Icon: LucideIcon; why?: string | null; onPress: () => void }[] = [
    { id: 'split', label: 'Split here', Icon: Scissors, why: splitWhy, onPress: run('split', () => splitHere(project), splitWhy) },
    {
      id: 'left',
      label: 'Delete left',
      Icon: PanelLeftClose,
      why: sideWhy,
      onPress: run('left', () => deleteSide(project, 'left'), sideWhy),
    },
    {
      id: 'right',
      label: 'Delete right',
      Icon: PanelRightClose,
      why: sideWhy,
      onPress: run('right', () => deleteSide(project, 'right'), sideWhy),
    },
    {
      id: 'freeze',
      label: 'Freeze frame',
      Icon: Snowflake,
      why: freezeWhy,
      onPress: run('freeze', () => freezeFrame(project), freezeWhy),
    },
    { id: 'pauses', label: 'Remove pauses', Icon: AudioWaveform, onPress: run('pauses', pauses) },
    { id: 'zoom', label: 'Zoom', Icon: ZoomIn, onPress: () => openPanel('zoom') },
    {
      id: 'select',
      label: 'Select clips',
      Icon: SquareDashedMousePointer,
      onPress: () => (lock ? useEngine.setState({ error: lock }) : useEditor.setState({ picked: [], panel: null, selection: null })),
    },
  ];

  return (
    <ToolPanel title="Edit" detail={said ?? 'Whole video'} dock>
      <View style={styles.entries}>
        <Pressable accessibilityRole="button" onPress={() => openPanel('transcript')} style={[styles.entry, { width: half }]}>
          <View style={styles.entryIcon}>
            <TextCursorInput size={18} color={color.accent} />
          </View>
          <View style={styles.entryText}>
            <Text style={styles.entryTitle}>Transcript</Text>
            <Text style={styles.entryDetail}>Cut by deleting words</Text>
          </View>
        </Pressable>
        <Pressable accessibilityRole="button" onPress={() => openPanel('format')} style={[styles.entry, { width: half }]}>
          <View style={styles.entryIcon}>
            <Proportions size={18} color={color.accent} />
          </View>
          <View style={styles.entryText}>
            <Text style={styles.entryTitle}>Format</Text>
            <Text style={styles.entryDetail}>{formatName(project)}</Text>
          </View>
        </Pressable>
      </View>
      <View style={styles.actions}>
        {actions.map(({ id, label, Icon, why: blocked, onPress }) => (
          <Pressable
            key={id}
            accessibilityRole="button"
            accessibilityState={{ disabled: !!lock || !!blocked || !!busy, busy: busy === id }}
            accessibilityHint={blocked ?? undefined}
            disabled={!!busy}
            onPress={onPress}
            style={[styles.action, { width: quarter }, (lock || blocked) && styles.off]}>
            <View style={styles.actionIcon}>
              {busy === id ? <ActivityIndicator color={color.fg} /> : <Icon size={20} color={color.fg} />}
            </View>
            <Text numberOfLines={1} style={styles.actionLabel}>
              {label}
            </Text>
          </Pressable>
        ))}
      </View>
    </ToolPanel>
  );
}

/** What is selected and how long it is, with a red action: Delete for clips, Cut for words. */
export function SelectionBar({
  title,
  detail,
  action,
  Icon,
  onAction,
  onDone,
}: {
  title: string;
  detail?: string;
  action?: string;
  Icon: LucideIcon;
  onAction: () => void;
  onDone?: () => void;
}) {
  const insets = useSafeAreaInsets();
  const lock = useLock();
  const content = (
    <View style={[styles.pick, liquidGlass && styles.pickGlass]}>
      <View style={styles.pickInfo}>
        <Text style={styles.pickCount}>{title}</Text>
        {!!detail && <Text style={styles.pickLength}>{detail}</Text>}
      </View>
      {action && (
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ disabled: !!lock }}
          onPress={() => (lock ? useEngine.setState({ error: lock }) : onAction())}
          style={[styles.delete, lock && styles.off]}>
          <Icon size={16} color={color.danger} />
          <Text style={styles.deleteLabel}>{action}</Text>
        </Pressable>
      )}
      {onDone && (
        <Pressable accessibilityRole="button" onPress={onDone} style={styles.check}>
          <Text style={styles.checkLabel}>Done</Text>
        </Pressable>
      )}
    </View>
  );
  if (liquidGlass) {
    return (
      <Glass radius={30} tint={`${color.panel}f2`} fill style={[styles.floating, { bottom: Math.max(insets.bottom - 8, 12) }]}>
        {content}
      </Glass>
    );
  }
  return <View style={[styles.solid, { paddingBottom: Math.max(insets.bottom, 10) }]}>{content}</View>;
}

/** Clips picked with Select clips, how long they are together, and Delete; Done stops picking. */
export function PickBar({ project }: { project: Project }) {
  const picked = useEditor((s) => s.picked) ?? [];
  const clips = project.tracks.flatMap((t) => t.clips).filter((c) => picked.includes(c.id));
  const remove = () =>
    edit([{ type: 'deleteClips', clipIds: clips.map((c) => c.id) }])
      .then(() => useEditor.setState({ picked: [] }))
      .catch((e) => useEngine.setState({ error: message(e) }));
  return (
    <SelectionBar
      title={clips.length === 0 ? 'Tap clips to select them' : `${clips.length} ${clips.length === 1 ? 'clip' : 'clips'} selected`}
      detail={
        clips.length > 0
          ? time(
              clips.reduce((sum, c) => sum + c.durationUs, 0),
              true,
            )
          : undefined
      }
      action={clips.length > 0 ? 'Delete' : undefined}
      Icon={Trash2}
      onAction={remove}
      onDone={() => select(null)}
    />
  );
}

const styles = StyleSheet.create({
  entries: { flexDirection: 'row', gap: 10 },
  entry: { backgroundColor: color.raised, borderRadius: 14, padding: 14, gap: 10 },
  entryIcon: { width: 34, height: 34, borderRadius: 10, backgroundColor: '#2997ff26', alignItems: 'center', justifyContent: 'center' },
  entryText: { gap: 2 },
  entryTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  entryDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  actions: { flexDirection: 'row', flexWrap: 'wrap', rowGap: 14, paddingBottom: 4 },
  action: { alignItems: 'center', gap: 6 },
  actionIcon: { width: 48, height: 48, borderRadius: 24, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  actionLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  off: { opacity: 0.35 },
  floating: { position: 'absolute', left: 12, right: 12 },
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  pick: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 10, paddingHorizontal: 16 },
  pickGlass: { paddingHorizontal: 18 },
  pickInfo: { flex: 1, gap: 1 },
  pickCount: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  pickLength: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  delete: {
    height: 40,
    borderRadius: 20,
    paddingHorizontal: 14,
    flexDirection: 'row',
    alignItems: 'center',
    gap: 6,
    backgroundColor: '#ff453a26',
  },
  deleteLabel: { color: color.danger, fontFamily: font.semibold, fontSize: 13 },
  check: { height: 40, borderRadius: 20, paddingHorizontal: 14, justifyContent: 'center', backgroundColor: color.raised },
  checkLabel: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
});

const formatName = ({ canvas }: Project) => {
  const r = canvas.width / canvas.height;
  const known = [
    ['9:16', 9 / 16],
    ['16:9', 16 / 9],
    ['1:1', 1],
    ['4:5', 4 / 5],
  ] as const;
  return known.find(([, v]) => Math.abs(r - v) < 0.02)?.[0] ?? `${canvas.width}×${canvas.height}`;
};
