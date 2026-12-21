import {
  Captions,
  ChevronLeft,
  ClipboardCopy,
  Copy,
  Eye,
  Gauge,
  Layers2,
  LayoutTemplate,
  ListChecks,
  Move,
  Paintbrush,
  PanelLeftClose,
  PanelRightClose,
  RotateCwSquare,
  ScanFace,
  Scissors,
  ScissorsLineDashed,
  SlidersHorizontal,
  Trash2,
  Type,
  Unlink,
  Volume2,
  WandSparkles,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, type ComponentType } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { canSplitClip, onVideoTrack } from '../../../../src/lib/project';
import { askAi } from '../../ai';
import { edit, message, seek, useEngine } from '../../engine';
import { color, font, time } from '../../theme';
import type { Clip, Project } from '../../types';
import {
  canRotate,
  copyClips,
  cutClips,
  deleteSides,
  detachSounds,
  detachable,
  duplicateAsLayer,
  duplicateClips,
  lookBlocker,
  pasteLook,
  pickTracks,
  rotateClips,
  splitClips,
} from '../clipActions';
import { captionClips, hasSpeech } from '../captions';
import { itemsOf, openPanel, select, useEditor, useLock, type Item } from '../state';
import { framed } from './Format';
import { SeveralLayout, canSplit } from './Layouts';
import { BackgroundPanel, EyeContactPanel } from './Background';
import { SeveralLook, SeveralSound, SeveralStyle, SeveralTransform, sharedFacts } from './Several';
import { SpeedOf } from './Speed';

type Panel = ComponentType<{ project: Project; items: Item[] }>;

/** What opens above the toolbar for the picked clips. */
const PANELS: Record<string, Panel> = {
  pickSpeed: SpeedOf,
  pickSound: SeveralSound,
  pickLayout: SeveralLayout,
  pickTransform: SeveralTransform,
  pickLook: SeveralLook,
  pickBackground: BackgroundPanel,
  pickEyes: EyeContactPanel,
  pickStyle: SeveralStyle,
};

type Tool = {
  id: string;
  label: string;
  Icon: LucideIcon;
  /** Why it cannot act now, or null. */
  why?: string | null;
  /** It changes nothing, so it works while the AI edits. */
  always?: boolean;
  run?: () => unknown;
};

const usePicked = (project: Project) => itemsOf(project, useEditor((s) => s.picked) ?? []);

/** The open panel of the picked clips. */
export function PickPanel({ project, id }: { project: Project; id: string | null }) {
  const items = usePicked(project);
  const Open = id ? PANELS[id] : undefined;
  return Open && items.length > 0 ? <Open project={project} items={items} /> : null;
}

/**
 * The clips picked with Select clips: how many and how long, and what can be done with all of them at once, in the clip
 * toolbar's order with Delete at its end. A setting shows when every picked clip has it, an action when any of them does.
 */
export function PickToolbar({ project, active }: { project: Project; active: string | null }) {
  const lock = useLock();
  const picked = useEditor((s) => s.picked);
  useEditor((s) => s.clipboard);
  const items = usePicked(project);
  const ids = items.map((i) => i.clip.id);
  const count = items.length;
  const { fps } = project.canvas;
  const splittable = useEngine((s) => items.filter(({ clip }) => canSplitClip(clip, s.transport.tUs, fps)).length);
  useEffect(() => {
    if (picked && picked.length !== count) useEditor.setState({ picked: ids });
  });
  const facts = sharedFacts(project, items);
  const spoken = items.filter(({ clip }) => hasSpeech(project, clip)).map(({ clip }) => clip.id);
  const layers = ids.filter((id) => onVideoTrack(project, id)).length;
  const outside = splittable === 0 ? 'Move the playhead inside one of the clips, a frame or more from its edges.' : null;
  const length = items.reduce((sum, { clip }) => sum + clip.durationUs, 0);
  const tools: (Tool | false)[] = [
    facts.speed && { id: 'pickSpeed', label: 'Speed', Icon: Gauge },
    facts.sound && { id: 'pickSound', label: 'Sound', Icon: Volume2 },
    facts.text && { id: 'pickStyle', label: 'Style', Icon: Type },
    (canSplit(project, items) || framed(project, items).length > 0) && { id: 'pickLayout', label: 'Layout', Icon: LayoutTemplate },
    { id: 'split', label: 'Split', Icon: Scissors, why: outside, run: () => splitClips(ids) },
    spoken.length > 0 && { id: 'captionClips', label: 'Captions', Icon: Captions, run: () => captionClips(spoken) },
    { id: 'ask', label: 'Ask AI', Icon: WandSparkles, always: true, run: askAi },
    facts.transform && { id: 'pickTransform', label: 'Transform', Icon: Move },
    facts.adjust && { id: 'pickLook', label: 'Adjust', Icon: SlidersHorizontal },
    facts.adjust && { id: 'pickBackground', label: 'Background', Icon: ScanFace },
    facts.video && { id: 'pickEyes', label: 'Eye contact', Icon: Eye },
    detachable(project, ids).length > 0 && { id: 'detach', label: 'Detach', Icon: Unlink, run: () => detachSounds(ids) },
    ids.some((id) => canRotate(project, id)) && { id: 'rotate', label: 'Rotate', Icon: RotateCwSquare, run: () => rotateClips(ids) },
    { id: 'deleteLeft', label: 'Delete left', Icon: PanelLeftClose, why: outside, run: () => deleteSides(ids, 'left') },
    { id: 'deleteRight', label: 'Delete right', Icon: PanelRightClose, why: outside, run: () => deleteSides(ids, 'right') },
    { id: 'duplicate', label: 'Duplicate', Icon: Copy, run: () => duplicateClips(ids) },
    layers > 0 && { id: 'layer', label: 'Duplicate as layer', Icon: Layers2, run: () => duplicateAsLayer(ids) },
    { id: 'copy', label: 'Copy', Icon: ClipboardCopy, always: true, run: () => copyClips(ids) },
    { id: 'cut', label: 'Cut', Icon: ScissorsLineDashed, run: () => cutClips(ids) },
    lookBlocker(project, ids) === null && { id: 'pasteLook', label: 'Paste look', Icon: Paintbrush, run: () => pasteLook(ids) },
    { id: 'all', label: 'All on track', Icon: ListChecks, always: true, run: () => pickTracks(project, ids) },
  ];
  /** Opens a panel with one of the pictures it changes in the preview. */
  const openPicked = (id: string) => {
    const { tUs } = useEngine.getState().transport;
    const seen = items.filter(({ kind }) => kind !== 'audio').map(({ clip }) => clip);
    const under = (c: Clip) => c.startUs <= tUs && tUs < c.startUs + c.durationUs;
    if (seen.length > 0 && !seen.some(under)) seek(Math.min(...seen.map((c) => c.startUs)));
    openPanel(id);
  };
  const press = async (tool: Tool) => {
    if (!tool.run) return active === tool.id ? openPanel(null) : openPicked(tool.id);
    const why = (!tool.always && lock) || tool.why;
    if (why) return useEngine.setState({ error: why });
    try {
      await tool.run();
    } catch (e) {
      useEngine.setState({ error: message(e) });
    }
  };
  const remove: Tool = {
    id: 'delete',
    label: 'Delete',
    Icon: Trash2,
    run: () => edit([{ type: 'deleteClips', clipIds: ids }]).then(() => useEditor.setState({ picked: [], panel: null })),
  };
  const button = (tool: Tool) => {
    const { id, label, Icon, run, always } = tool;
    const why = run ? (!always && lock) || tool.why || null : null;
    const open = active === id;
    const tint = tool === remove ? color.danger : open ? color.accent : color.fg;
    return (
      <Pressable
        key={id}
        accessibilityRole="button"
        accessibilityState={{ selected: open, disabled: !!why }}
        accessibilityHint={why ?? undefined}
        onPress={() => press(tool)}
        style={[styles.tool, open && styles.toolOpen, !!why && styles.off]}>
        <Icon size={21} color={tint} />
        <Text numberOfLines={1} style={[styles.label, open && styles.labelOpen, { color: tint }]}>
          {label}
        </Text>
      </Pressable>
    );
  };
  return (
    <View style={styles.toolbar}>
      <Pressable accessibilityRole="button" accessibilityLabel="Stop selecting clips" onPress={() => select(null)} style={styles.back}>
        <ChevronLeft size={22} color={color.muted} />
      </Pressable>
      <View accessible accessibilityLiveRegion="polite" style={[styles.info, count === 0 && styles.hint]}>
        <Text numberOfLines={1} style={styles.count}>
          {count === 0 ? 'Tap clips to select them' : `${count} ${count === 1 ? 'clip' : 'clips'}`}
        </Text>
        {count > 0 && <Text style={styles.length}>{time(length, true)}</Text>}
      </View>
      {count > 0 && (
        <>
          <View style={styles.divider} />
          <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.scroll}>
            {tools.filter((tool) => !!tool).map(button)}
          </ScrollView>
          <View style={styles.divider} />
          {button(remove)}
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  toolbar: { height: 62, paddingHorizontal: 6, flexDirection: 'row', alignItems: 'center' },
  back: { width: 36, height: 50, alignItems: 'center', justifyContent: 'center' },
  info: { minWidth: 56, paddingRight: 8, gap: 1 },
  hint: { flex: 1 },
  count: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  length: { color: color.muted, fontFamily: font.mono, fontSize: 11 },
  divider: { width: 1, height: 28, backgroundColor: '#ffffff1f' },
  scroll: { flex: 1 },
  tool: { minWidth: 56, height: 50, borderRadius: 22, paddingHorizontal: 8, gap: 4, alignItems: 'center', justifyContent: 'center' },
  toolOpen: { backgroundColor: '#2997ff24' },
  off: { opacity: 0.35 },
  label: { fontFamily: font.medium, fontSize: 11 },
  labelOpen: { fontFamily: font.semibold },
});
