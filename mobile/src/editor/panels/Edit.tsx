import {
  AudioWaveform,
  ClipboardPaste,
  History,
  Layers2,
  LayoutTemplate,
  Link2,
  Magnet,
  PanelLeftClose,
  PanelRightClose,
  Proportions,
  Scissors,
  Snowflake,
  SquareDashedMousePointer,
  ScrollText,
  ZoomIn,
  type LucideIcon,
} from 'lucide-react-native';
import { router } from 'expo-router';
import { useState, type ReactNode } from 'react';
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { noPauses, removablePauses } from '../../../../src/lib/transcript';
import { edit, message, seek, useEngine } from '../../engine';
import { Glass } from '../../Glass';
import { useRoom } from '../../layout';
import { sayDone, sayWhy } from '../../Messages';
import { useSettings } from '../../settings';
import { LARGE_TEXT, color, font, liquidGlass } from '../../theme';
import { readTranscript, removePauses } from '../../transcript';
import type { Clip, Project } from '../../types';
import { NOTHING_COPIED, deleteSides, pasteClips } from '../clipActions';
import { PanelBody, PanelTabs } from '../parts';
import { mainClips, openPanel, openTranscript, useEditor, useLock, usePanelState, useWideSlot } from '../state';
import { ToolPanel } from '../ToolPanel';

/** The preview with Play, the panel's head and what is under the panel. */
const REST = 338;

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
  await deleteSides([target.id], side);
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

/** Links the other tracks to edits of main-track clips, or unlinks them, and says what that does. */
async function toggleLink(project: Project) {
  const linked = !!project.unlinked;
  const done = await edit([{ type: 'linkTracks', linked }]);
  sayDone(
    linked
      ? 'Tracks linked: captions, overlays and sound move with the main track again.'
      : 'Tracks unlinked: captions, overlays and sound stay where they are when you cut the main track.',
    done,
  );
}

async function pauses() {
  const view = await readTranscript();
  if (view.untranscribed.length > 0 || view.words.length === 0) throw new Error('Transcribe the video in Transcript first.');
  if (removablePauses(view).count === 0) return noPauses(view);
  return removePauses(view);
}

export function EditTool({ project }: { project: Project }) {
  const lock = useLock();
  const wide = useWideSlot();
  const speed = useSettings((s) => s.pauseSpeed);
  const [busy, setBusy] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [tab, setTab] = usePanelState<'cut' | 'timeline'>('edit.tab', 'cut');
  const snapping = useEditor((s) => s.snapping);
  const copied = useEditor((s) => s.clipboard?.length ?? 0);
  const splitWhy = useEngine((s) => why(splitTarget(project, Math.round(s.transport.tUs))));
  const sideWhy = useEngine((s) => why(sideTarget(project, Math.round(s.transport.tUs))));
  const path = useEngine((s) => s.snapshot?.path ?? '');
  const templateWhy = mainClips(project).length > 0 ? null : 'Add a video or photo first.';
  const freezeWhy = useEngine((s) => why(freezeTarget(project, Math.round(s.transport.tUs))));
  const run =
    (id: string, work: () => Promise<string | void>, blocked: string | null = null) =>
    async () => {
      const off = lock || blocked;
      if (off) return sayWhy(off);
      setBusy(id);
      try {
        setSaid((await work()) || null);
      } catch (e) {
        useEngine.setState({ error: message(e) });
      } finally {
        setBusy(null);
      }
    };
  const actions: {
    id: string;
    label: string;
    Icon: LucideIcon;
    why?: string | null;
    /** Whether what it switches is on. */
    on?: boolean;
    /** It changes nothing in the project, so it works while the AI edits. */
    always?: boolean;
    onPress: () => void;
  }[] =
    tab === 'timeline'
      ? [
          {
            id: 'snapping',
            label: 'Snapping',
            Icon: Magnet,
            on: snapping,
            always: true,
            onPress: () => useEditor.setState({ snapping: !snapping }),
          },
          { id: 'link', label: 'Link tracks', Icon: Link2, on: !project.unlinked, onPress: run('link', () => toggleLink(project)) },
          {
            id: 'versions',
            label: 'Versions',
            Icon: History,
            onPress: () => (lock ? sayWhy(lock) : router.push('/versions')),
          },
          { id: 'timelines', label: 'Timelines', Icon: Layers2, always: true, onPress: () => router.push('/timelines') },
          {
            id: 'template',
            label: 'Save as template',
            Icon: LayoutTemplate,
            why: templateWhy,
            always: true,
            onPress: () => (templateWhy ? sayWhy(templateWhy) : router.push({ pathname: '/save-template', params: { path, name: project.name } })),
          },
        ]
      : [
          { id: 'split', label: 'Split here', Icon: Scissors, why: splitWhy, onPress: run('split', () => splitHere(project), splitWhy) },
          {
            id: 'left',
            label: 'Trim left',
            Icon: PanelLeftClose,
            why: sideWhy,
            onPress: run('left', () => deleteSide(project, 'left'), sideWhy),
          },
          {
            id: 'right',
            label: 'Trim right',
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
          { id: 'pauses', label: speed ? `Pauses ${speed}x` : 'Remove pauses', Icon: AudioWaveform, onPress: run('pauses', pauses) },
          { id: 'zoom', label: 'Zoom', Icon: ZoomIn, onPress: () => openPanel('zoom') },
          {
            id: 'select',
            label: 'Select clips',
            Icon: SquareDashedMousePointer,
            always: true,
            onPress: () => useEditor.setState({ picked: [], panel: null, selection: null }),
          },
          {
            id: 'paste',
            label: copied > 1 ? `Paste ${copied} clips` : 'Paste',
            Icon: ClipboardPaste,
            why: copied > 0 ? null : NOTHING_COPIED,
            onPress: run('paste', pasteClips, copied > 0 ? null : NOTHING_COPIED),
          },
        ];

  const { width, height } = useRoom();
  const entries = [
    { title: 'Transcript', detail: 'Cut by deleting words', Icon: ScrollText, onPress: () => openTranscript('words') },
    { title: 'Format', detail: formatName(project), Icon: Proportions, onPress: () => openPanel('format') },
  ];
  return (
    <ToolPanel title="Edit" detail={said ?? 'Whole video'} dock>
      <PanelBody rest={height > width ? REST : 0}>
        <View style={styles.entries}>
          {entries.map(({ title, detail, Icon, onPress }) => (
            <Pressable key={title} accessibilityRole="button" onPress={onPress} style={styles.entry}>
              <View style={styles.entryIcon}>
                <Icon size={18} color={color.accent} />
              </View>
              <View style={styles.entryText}>
                <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.entryTitle}>
                  {title}
                </Text>
                <Text maxFontSizeMultiplier={LARGE_TEXT} style={styles.entryDetail}>
                  {detail}
                </Text>
              </View>
            </Pressable>
          ))}
        </View>
        <PanelTabs
          label="Edit"
          value={tab}
          onChange={setTab}
          tabs={[
            { id: 'cut', label: 'Cut' },
            { id: 'timeline', label: 'Timeline' },
          ]}
        />
        <View style={[styles.actions, wide && styles.actionsWide]}>
          {actions.map(({ id, label, Icon, why: blocked, on, always, onPress }) => (
            <Pressable
              key={id}
              accessibilityRole={on === undefined ? 'button' : 'switch'}
              accessibilityState={{ disabled: (!!lock && !always) || !!blocked || !!busy, busy: busy === id, checked: on }}
              accessibilityHint={blocked ?? undefined}
              disabled={!!busy}
              onPress={onPress}
              style={[styles.action, wide && styles.actionWide, ((lock && !always) || blocked) && styles.off]}>
              <View style={[styles.actionIcon, on && styles.actionOn]}>
                {busy === id ? <ActivityIndicator color={color.fg} /> : <Icon size={20} color={on ? color.accent : color.fg} />}
              </View>
              <Text numberOfLines={2} maxFontSizeMultiplier={LARGE_TEXT} style={styles.actionLabel}>
                {label}
              </Text>
            </Pressable>
          ))}
        </View>
      </PanelBody>
    </ToolPanel>
  );
}

/** What is selected and how long it is, with a red action such as Cut. */
export function SelectionBar({
  title,
  detail,
  before,
  action,
  why,
  Icon,
  onAction,
}: {
  title: string;
  detail?: string;
  /** What else can be done with the selection, before the red action. */
  before?: ReactNode;
  action?: string;
  /** Why the action cannot act now. */
  why?: string | null;
  Icon: LucideIcon;
  onAction: () => void;
}) {
  const insets = useSafeAreaInsets();
  const lock = useLock();
  const off = lock ?? why ?? null;
  const content = (
    <View style={[styles.pick, liquidGlass && styles.pickGlass]}>
      <View style={styles.pickInfo}>
        <Text style={styles.pickCount}>{title}</Text>
        {!!detail && <Text style={styles.pickLength}>{detail}</Text>}
      </View>
      {before}
      {action && (
        <Pressable
          accessibilityRole="button"
          accessibilityHint={off ?? undefined}
          accessibilityState={{ disabled: !!off }}
          hitSlop={{ top: 2, bottom: 2 }}
          onPress={() => (off ? sayWhy(off) : onAction())}
          style={[styles.delete, off && styles.off]}>
          <Icon size={16} color={color.danger} />
          <Text style={styles.deleteLabel}>{action}</Text>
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

/** How tall a row of actions is, so the panel keeps its height between tabs. */
const ROW = 48 + 6 + 14;

const styles = StyleSheet.create({
  entries: { flexDirection: 'row', gap: 10 },
  entry: { flex: 1, backgroundColor: color.raised, borderRadius: 14, padding: 14, gap: 10 },
  entryIcon: { width: 34, height: 34, borderRadius: 10, backgroundColor: color.accentTint, alignItems: 'center', justifyContent: 'center' },
  entryText: { gap: 2 },
  entryTitle: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  entryDetail: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  actions: { minHeight: ROW * 2 + 14 + 4, flexDirection: 'row', flexWrap: 'wrap', rowGap: 14, paddingBottom: 4 },
  actionsWide: { minHeight: ROW },
  action: { width: '25%', alignItems: 'center', gap: 6 },
  actionWide: { width: '12.5%' },
  actionIcon: { width: 48, height: 48, borderRadius: 24, backgroundColor: color.raised, alignItems: 'center', justifyContent: 'center' },
  actionOn: { backgroundColor: color.accentTint },
  actionLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11, textAlign: 'center' },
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
