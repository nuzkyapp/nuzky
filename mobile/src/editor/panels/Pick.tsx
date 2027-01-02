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
  Pipette,
  RotateCwSquare,
  ScanFace,
  Scissors,
  ScissorsLineDashed,
  SlidersHorizontal,
  Trash2,
  Type,
  Unlink,
  Vibrate,
  Volume2,
  Sparkles,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentType } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View, type ScrollViewInstance } from 'react-native';

import { canSplitClip, onVideoTrack } from '../../../../src/lib/project';
import { formatDuration } from '../../../../src/lib/time';
import { askAi } from '../../ai';
import { edit, message, useEngine } from '../../engine';
import { sayWhy } from '../../Messages';
import { color, font } from '../../theme';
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
import { showClips } from '../steps';
import { More, useMore } from '../../WholeRow';
import { fillToolbar } from '../tools';
import { framed } from './Format';
import { SeveralLayout, canSplit } from './Layouts';
import { BackgroundPanel, EyeContactPanel } from './Background';
import { SeveralLook, SeveralSound, SeveralStyle, SeveralTransform, sharedFacts } from './Several';
import { ChromaKeyPanel } from './ChromaKey';
import { SpeedOf } from './Speed';
import { StabilizePanel } from './Stabilize';

type Panel = ComponentType<{ project: Project; items: Item[] }>;

/** What opens above the toolbar for the picked clips. */
const PANELS: Record<string, Panel> = {
  pickSpeed: SpeedOf,
  pickSound: SeveralSound,
  pickLayout: SeveralLayout,
  pickTransform: SeveralTransform,
  pickLook: SeveralLook,
  pickBackground: BackgroundPanel,
  pickKey: ChromaKeyPanel,
  pickStabilize: StabilizePanel,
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

/** Whether `id` is a panel of the picked clips. */
export const hasPickPanel = (id: string | null) => !!id && id in PANELS;

/** The open panel of the picked clips. */
export function PickPanel({ project, id }: { project: Project; id: string | null }) {
  const items = usePicked(project);
  const Open = id ? PANELS[id] : undefined;
  return Open && items.length > 0 ? <Open project={project} items={items} /> : null;
}

/** The picked clips, how long they are together, and what can be done with all of them at once. */
export function usePickTools(project: Project, active: string | null) {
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
    { id: 'ask', label: 'Ask AI', Icon: Sparkles, always: true, run: askAi },
    facts.transform && { id: 'pickTransform', label: 'Transform', Icon: Move },
    facts.adjust && { id: 'pickLook', label: 'Adjust', Icon: SlidersHorizontal },
    facts.adjust && { id: 'pickBackground', label: 'Background', Icon: ScanFace },
    facts.adjust && { id: 'pickKey', label: 'Chroma key', Icon: Pipette },
    facts.video && { id: 'pickStabilize', label: 'Stabilize', Icon: Vibrate },
    facts.video && { id: 'pickEyes', label: 'Eye contact', Icon: Eye },
    detachable(project, ids).length > 0 && { id: 'detach', label: 'Detach', Icon: Unlink, run: () => detachSounds(ids) },
    ids.some((id) => canRotate(project, id)) && { id: 'rotate', label: 'Rotate', Icon: RotateCwSquare, run: () => rotateClips(ids) },
    { id: 'deleteLeft', label: 'Trim left', Icon: PanelLeftClose, why: outside, run: () => deleteSides(ids, 'left') },
    { id: 'deleteRight', label: 'Trim right', Icon: PanelRightClose, why: outside, run: () => deleteSides(ids, 'right') },
    { id: 'duplicate', label: 'Duplicate', Icon: Copy, run: () => duplicateClips(ids) },
    layers > 0 && { id: 'layer', label: 'Duplicate as layer', Icon: Layers2, run: () => duplicateAsLayer(ids) },
    { id: 'copy', label: 'Copy', Icon: ClipboardCopy, always: true, run: () => copyClips(ids) },
    { id: 'cut', label: 'Cut', Icon: ScissorsLineDashed, run: () => cutClips(ids) },
    lookBlocker(project, ids) === null && { id: 'pasteLook', label: 'Paste look', Icon: Paintbrush, run: () => pasteLook(ids) },
    { id: 'all', label: 'All on track', Icon: ListChecks, always: true, run: () => pickTracks(project, ids) },
  ];
  const shown = tools.filter((tool) => !!tool);
  /** Opens a panel with one of the pictures it changes in the preview. */
  const openPicked = (id: string) => {
    showClips(items.filter(({ kind }) => kind !== 'audio').map(({ clip }) => clip));
    openPanel(id);
  };
  const press = async (tool: Tool) => {
    if (!tool.run) return active === tool.id ? openPanel(null) : openPicked(tool.id);
    const why = (!tool.always && lock) || tool.why;
    if (why) return sayWhy(why);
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
  const toolbar = [...shown, remove].map((tool) => ({
    ...tool,
    danger: tool === remove,
    open: active === tool.id,
    why: tool.run ? (!tool.always && lock) || tool.why || null : null,
    press: () => press(tool),
  }));
  return { count, length, tools: toolbar.slice(0, -1), remove: toolbar[toolbar.length - 1] };
}

/**
 * The clips picked with Select clips: how many and how long, and what can be done with all of them at once, in the clip
 * toolbar's order with Delete at its end. A setting shows when every picked clip has it, an action when any of them does.
 */
export function PickToolbar({ project, active }: { project: Project; active: string | null }) {
  const scroll = useRef<ScrollViewInstance>(null);
  const view = useRef({ x: 0, tools: new Map<string, { x: number; width: number }>() });
  const [room, setRoom] = useState(0);
  const [labels, setLabels] = useState<Record<string, number>>({});
  const more = useMore();
  const { count, length, tools: shown, remove } = usePickTools(project, active);
  const natural = (id: string) => (labels[id] === undefined ? undefined : Math.max(TOOL, labels[id] + 2 * TOOL_PAD));
  const fill = fillToolbar(
    shown.map((tool) => natural(tool.id)),
    room,
  );
  const reveal = () => {
    const { x, tools } = view.current;
    const at = active ? tools.get(active) : undefined;
    if (!at || !room) return;
    if (at.x < x - 1 || at.x + at.width > x + room + 1)
      scroll.current?.scrollTo({ x: Math.floor((at.x + 1) / room) * room, animated: true });
  };
  useEffect(reveal, [active, room]);
  const button = (tool: (typeof shown)[number], size = natural(tool.id)) => {
    const { id, label, Icon, why, open, danger } = tool;
    const tint = danger ? color.danger : open ? color.accent : color.fg;
    return (
      <Pressable
        key={id}
        accessibilityRole="button"
        accessibilityState={{ selected: open, disabled: !!why }}
        accessibilityHint={why ?? undefined}
        onPress={tool.press}
        onLayout={(e) => {
          view.current.tools.set(id, e.nativeEvent.layout);
          if (open) reveal();
        }}
        style={[styles.tool, size !== undefined && { minWidth: size }, open && styles.toolOpen, !!why && styles.off]}>
        <View
          onLayout={(e) => {
            const wide = Math.ceil(e.nativeEvent.layout.width);
            setLabels((all) => (all[id] === wide ? all : { ...all, [id]: wide }));
          }}
          style={styles.toolContent}>
          <Icon size={21} color={tint} />
          <Text numberOfLines={1} style={[styles.label, open && styles.labelOpen, { color: open ? color.fg : tint }]}>
            {label}
          </Text>
        </View>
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
        {count > 0 && <Text style={styles.length}>{formatDuration(length)}</Text>}
      </View>
      {count > 0 && (
        <>
          <View style={styles.divider} />
          <ScrollView
            ref={scroll}
            horizontal
            showsHorizontalScrollIndicator={false}
            scrollEventThrottle={64}
            snapToOffsets={fill?.starts}
            decelerationRate={fill ? 'fast' : 'normal'}
            contentContainerStyle={{ paddingRight: fill?.end }}
            onLayout={(e) => setRoom(e.nativeEvent.layout.width)}
            onScroll={(e) => {
              view.current.x = e.nativeEvent.contentOffset.x;
              more.onScroll(e);
            }}
            style={styles.scroll}>
            {shown.map((tool, i) => button(tool, fill?.sizes[i]))}
          </ScrollView>
          <More shown={!!fill} on={more.on} />
          <View style={styles.divider} />
          {button(remove)}
        </>
      )}
    </View>
  );
}

const TOOL = 56;
/** The room at each side of a label; half of it is the button's own padding, so the open tool's bolder label still fits. */
const TOOL_PAD = 8;

const styles = StyleSheet.create({
  toolbar: { height: 62, paddingHorizontal: 6, flexDirection: 'row', alignItems: 'center' },
  back: { width: 36, height: 50, alignItems: 'center', justifyContent: 'center' },
  info: { minWidth: 56, paddingRight: 8, gap: 1 },
  hint: { flex: 1 },
  count: { color: color.fg, fontFamily: font.semibold, fontSize: 13 },
  length: { color: color.muted, fontFamily: font.mono, fontSize: 11 },
  divider: { width: 1, height: 28, backgroundColor: '#ffffff1f' },
  scroll: { flex: 1 },
  tool: {
    minWidth: TOOL,
    height: 50,
    borderRadius: 22,
    paddingHorizontal: TOOL_PAD / 2,
    alignItems: 'center',
    justifyContent: 'center',
  },
  toolContent: { alignItems: 'center', gap: 4 },
  toolOpen: { backgroundColor: color.accentTint },
  off: { opacity: 0.35 },
  label: { fontFamily: font.medium, fontSize: 11 },
  labelOpen: { fontFamily: font.semibold },
});
