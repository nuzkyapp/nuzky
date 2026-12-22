import { router } from 'expo-router';
import {
  Blend,
  Captions,
  ChevronLeft,
  ChevronRight,
  ClipboardCopy,
  Copy,
  Gauge,
  Layers,
  Layers2,
  LayoutTemplate,
  ListChecks,
  Mic,
  Music2,
  Paintbrush,
  PanelLeftClose,
  PanelRightClose,
  Replace,
  Rows3,
  Scissors,
  SlidersHorizontal,
  Snowflake,
  Sparkles,
  Trash2,
  Type,
  Volume2,
  WandSparkles,
  ZoomIn,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useRef, useState, type ComponentType } from 'react';
import {
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
  type ScrollViewInstance,
} from 'react-native';

import { askAi } from '../ai';
import { edit, message, useEngine } from '../engine';
import { sayWhy } from '../Messages';
import { FIXED_TEXT, color, font, liquidGlass } from '../theme';
import type { Clip, Project } from '../types';
import { AiTool } from './panels/Ai';
import { CAPTION_TOOLS, CaptionsTool } from './panels/Captions';
import { OVERLAY_ACTIONS, PICTURE_TOOLS } from './panels/Overlay';
import { FADE_TOOL, SOUND_ACTIONS, SOUND_TOOLS, hasSound } from './panels/Sound';
import { EditTool, deleteSide, freezable, freezeFrame } from './panels/Edit';
import { EFFECTS_TOOL, EffectsPanel, EffectsTool } from './panels/Effects';
import { GRAPHIC_TOOLS } from './panels/Graphic';
import { SpeedPanel } from './panels/Speed';
import { StatusTool } from './panels/Status';
import { TrackPanel } from './panels/Track';
import { TranscriptTool } from './panels/Transcript';
import { TransitionTool } from './panels/Transition';
import { VoiceoverTool } from './panels/Voiceover';
import { VolumePanel } from './panels/Volume';
import { FormatTool, FramePanel, framed } from './panels/Format';
import { LOOK_TOOL, LookPanel, LookTool, gradable } from './panels/Look';
import { TextTool } from './panels/Text';
import { TextEditPanel } from './panels/TextEdit';
import { TRANSFORM_TOOLS } from './panels/Transform';
import { ZoomTool } from './panels/Zoom';
import { copyClips, duplicateAsLayer, duplicateClips, lookBlocker, pasteLook } from './clipActions';
import { GRAPHIC_EDIT, TEXT_EDIT, openPanel, select, useEditor, useEditorWidth, useLock, type ClipKind, type Item } from './state';
import { VOICEOVER } from './voiceover';

export type { Item } from './state';
export { ToolPanel } from './ToolPanel';

/** A tool in the dock: its panel opens in the dock's place, or it `open`s a sheet. A `hidden` one opens from another
 * panel or the timeline; a `full` one takes the timeline's place too. */
export type DockTool = {
  id: string;
  label: string;
  Icon: LucideIcon;
  Panel?: ComponentType<{ project: Project }>;
  open?: () => void;
  hidden?: boolean;
  full?: boolean;
  /** Whether it opens while the AI edits, as what changes nothing does. */
  always?: boolean;
};

/** A tool in a selected item's toolbar: it acts at once, or opens its panel above the toolbar. */
export type ItemTool = {
  id: string;
  label: string;
  Icon: LucideIcon;
  kinds: ClipKind[];
  danger?: boolean;
  /** Whether the tool fits this item, beyond its kind. */
  when?: (item: Item, project: Project) => boolean;
  /** Whether a tool that switches something is on for this item; called as a hook. */
  useOn?: (item: Item, project: Project) => boolean;
  /** Why the tool cannot act on this item now, or null; called as a hook. */
  useWhy?: (item: Item, project: Project) => string | null;
  run?: (item: Item, project: Project) => Promise<unknown>;
  Panel?: ComponentType<{ project: Project; item: Item }>;
  /** Whether it acts while the AI edits, as what changes nothing does. */
  always?: boolean;
};

export const DOCK_TOOLS: DockTool[] = [
  { id: 'ai', label: 'AI', Icon: WandSparkles, Panel: AiTool, always: true },
  { id: 'edit', label: 'Edit', Icon: Scissors, Panel: EditTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
  { id: 'text', label: 'Text', Icon: Type, Panel: TextTool },
  { id: 'audio', label: 'Audio', Icon: Music2, open: () => router.push('/sounds') },
  { id: 'project', label: 'Project', Icon: ListChecks, Panel: StatusTool, always: true },
  { id: VOICEOVER, label: 'Voiceover', Icon: Mic, Panel: VoiceoverTool },
  { id: 'effects', label: 'Effects', Icon: Sparkles, Panel: EffectsTool },
  { id: 'overlay', label: 'Overlay', Icon: Layers, open: () => router.push({ pathname: '/add-media', params: { as: 'overlay' } }) },
  { id: 'adjust', label: 'Adjust', Icon: SlidersHorizontal, Panel: LookTool },
  { id: 'transcript', label: 'Transcript', Icon: Scissors, Panel: TranscriptTool, hidden: true, full: true },
  { id: 'transition', label: 'Transition', Icon: Blend, Panel: TransitionTool, hidden: true },
  { id: 'format', label: 'Format', Icon: SlidersHorizontal, Panel: FormatTool, hidden: true },
  { id: 'zoom', label: 'Zoom', Icon: ZoomIn, Panel: ZoomTool, hidden: true },
];

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const isVideo = ({ clip }: Item, project: Project) => {
  const content = media(clip);
  return !!content && content.speed > 0 && project.assets.find((a) => a.id === content.assetId)?.kind === 'video';
};

const playhead = () => useEngine.getState().transport.tUs;

/** Whether the playhead is inside the clip, at least `marginUs` from its edges. */
const usePlayheadIn = (clip: Clip, marginUs: number) =>
  useEngine((s) => s.transport.tUs > clip.startUs + marginUs && s.transport.tUs < clip.startUs + clip.durationUs - marginUs);

const useSideWhy = ({ clip }: Item, project: Project) =>
  usePlayheadIn(clip, 1e6 / project.canvas.fps) ? null : 'Move the playhead inside the clip to delete one side of it.';

export const ITEM_TOOLS: ItemTool[] = [
  { id: TEXT_EDIT, label: 'Edit', Icon: Type, kinds: ['text'], Panel: TextEditPanel },
  { id: 'soundVolume', label: 'Volume', Icon: Volume2, kinds: ['audio'], Panel: VolumePanel },
  ...SOUND_TOOLS,
  ...CAPTION_TOOLS,
  ...PICTURE_TOOLS,
  ...GRAPHIC_TOOLS,
  {
    id: LOOK_TOOL,
    label: 'Adjust',
    Icon: SlidersHorizontal,
    kinds: ['video', 'overlay'],
    when: (item, project) => gradable(project, item),
    Panel: LookPanel,
  },
  {
    id: EFFECTS_TOOL,
    label: 'Effects',
    Icon: Sparkles,
    kinds: ['video', 'overlay'],
    when: (item, project) => gradable(project, item),
    useOn: ({ clip }) => !!clip.effects?.length,
    Panel: EffectsPanel,
  },
  ...TRANSFORM_TOOLS,
  {
    id: 'split',
    label: 'Split',
    Icon: Scissors,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    useWhy: ({ clip }) => (usePlayheadIn(clip, 0) ? null : 'Move the playhead inside the clip to split it.'),
    run: async ({ clip }) => {
      await edit([{ type: 'splitClip', clipId: clip.id, atUs: playhead() }]);
    },
  },
  {
    id: 'ask',
    label: 'Ask AI',
    Icon: WandSparkles,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    always: true,
    run: async () => askAi(),
  },
  {
    id: 'deleteLeft',
    label: 'Delete left',
    Icon: PanelLeftClose,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    useWhy: useSideWhy,
    run: ({ clip }, project) => deleteSide(project, 'left', clip),
  },
  {
    id: 'deleteRight',
    label: 'Delete right',
    Icon: PanelRightClose,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    useWhy: useSideWhy,
    run: ({ clip }, project) => deleteSide(project, 'right', clip),
  },
  ...SOUND_ACTIONS,
  { id: 'speed', label: 'Speed', Icon: Gauge, kinds: ['video', 'overlay'], when: isVideo, Panel: SpeedPanel },
  { id: 'volume', label: 'Volume', Icon: Volume2, kinds: ['video', 'overlay'], when: hasSound, Panel: VolumePanel },
  FADE_TOOL,
  {
    id: 'frame',
    label: 'Layout',
    Icon: LayoutTemplate,
    kinds: ['video'],
    when: (item, project) => framed(project, [item]).length > 0,
    Panel: FramePanel,
  },
  {
    id: 'replace',
    label: 'Replace',
    Icon: Replace,
    kinds: ['video', 'overlay'],
    when: ({ clip }) => !!media(clip),
    run: async () => router.push({ pathname: '/add-media', params: { as: 'replace' } }),
  },
  {
    id: 'freeze',
    label: 'Freeze',
    Icon: Snowflake,
    kinds: ['video', 'overlay'],
    when: ({ clip }, project) => freezable(project, clip),
    run: ({ clip }, project) => freezeFrame(project, clip),
  },
  {
    id: 'duplicate',
    label: 'Duplicate',
    Icon: Copy,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    run: ({ clip }) => duplicateClips([clip.id]),
  },
  { id: 'layer', label: 'Duplicate as layer', Icon: Layers2, kinds: ['video', 'overlay'], run: ({ clip }) => duplicateAsLayer([clip.id]) },
  {
    id: 'copy',
    label: 'Copy',
    Icon: ClipboardCopy,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    always: true,
    run: async ({ clip }) => copyClips([clip.id]),
  },
  {
    id: 'pasteLook',
    label: 'Paste look',
    Icon: Paintbrush,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    when: ({ clip }, project) => lookBlocker(project, [clip.id]) === null,
    run: ({ clip }) => pasteLook([clip.id]),
  },
  {
    id: 'track',
    label: 'Track',
    Icon: Rows3,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    useOn: ({ track }) => track.hidden || track.muted,
    Panel: TrackPanel,
  },
  ...OVERLAY_ACTIONS,
  {
    id: 'delete',
    label: 'Delete',
    Icon: Trash2,
    danger: true,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    run: async ({ clip }) => {
      await edit([{ type: 'deleteClips', clipIds: [clip.id] }]);
      select(null);
    },
  },
];

/** The toolbar's order for every kind: what the clip is most often changed by, Split, its other tools, then cutting a
 * side and copying. Delete stays at the toolbar's end. */
const ORDER = [
  TEXT_EDIT,
  GRAPHIC_EDIT,
  'captionText',
  'captionStyle',
  'shape',
  'soundVolume',
  'speed',
  'soundSpeed',
  'split',
  'volume',
  'layout',
  'frame',
  'transform',
  'ask',
  'crop',
  'replace',
  LOOK_TOOL,
  EFFECTS_TOOL,
  'soundReplace',
  'captionClip',
  'background',
  'chromaKey',
  'animation',
  'motion',
  'keyframes',
  'follow',
  'corners',
  'mask',
  'soundFade',
  'fade',
  'eyes',
  'beats',
  'voice',
  'detach',
  'freeze',
  'deleteLeft',
  'deleteRight',
  'toMain',
  'duplicate',
  'layer',
  'copy',
  'pasteLook',
  'track',
];
const rank = (tool: ItemTool) => {
  const at = ORDER.indexOf(tool.id);
  return at < 0 ? ORDER.indexOf('deleteLeft') - 0.5 : at;
};

/** How many tools fit whole in a row `room` wide, and what each of them gets more to fill it; 0 while all fit or their
 * widths are not known. */
export function filling(widths: (number | undefined)[], room: number) {
  if (!room || widths.some((w) => w === undefined)) return { count: 0, extra: 0 };
  let count = 0;
  let sum = 0;
  while (count < widths.length && sum + widths[count]! <= room + 1) sum += widths[count++]!;
  if (count === 0 || count === widths.length) return { count: 0, extra: 0 };
  return { count, extra: (room - sum) / count };
}

/** Whether a toolbar has more tools past its right end. */
export function useMoreTools() {
  const [on, setOn] = useState(true);
  const onScroll = ({ nativeEvent: { contentOffset, contentSize, layoutMeasurement } }: NativeSyntheticEvent<NativeScrollEvent>) =>
    setOn(contentOffset.x + layoutMeasurement.width < contentSize.width - 4);
  return { on, onScroll };
}

/** The mark at the right end of a toolbar whose tools do not all fit, there while more of them follow. */
export const MoreTools = ({ shown, on }: { shown: boolean; on: boolean }) =>
  shown && (
    <View pointerEvents="none" style={styles.more}>
      {on && <ChevronRight size={14} color={color.muted} />}
    </View>
  );

/** The selected item's tools, in place of the dock, with a chevron back to the dock and Delete at the end. */
export function ItemToolbar({ item, project, active }: { item: Item; project: Project; active: string | null }) {
  const lock = useLock();
  useEditor((s) => s.clipboard);
  const width = useEditorWidth() - (liquidGlass ? 24 : 0);
  const scroll = useRef<ScrollViewInstance>(null);
  const view = useRef({ x: 0, width: 0, tools: new Map<string, { x: number; width: number }>() });
  const [room, setRoom] = useState(0);
  const [labels, setLabels] = useState<Record<string, number>>({});
  const more = useMoreTools();
  const fits = ITEM_TOOLS.filter((tool) => tool.kinds.includes(item.kind) && (tool.when?.(item, project) ?? true));
  const tools = fits.filter((t) => t.id !== 'delete').sort((a, b) => rank(a) - rank(b));
  const remove = fits.find((t) => t.id === 'delete');
  const toolWidth = Math.max(52, (width - 2 * EDGE - BACK - 2) / 6);
  const natural = (id: string) => (labels[id] === undefined ? undefined : Math.max(toolWidth, labels[id] + 2 * TOOL_PAD));
  const fill = filling(
    tools.map((t) => natural(t.id)),
    room,
  );
  const measure = (id: string) => (contentWidth: number) => {
    const w = Math.ceil(contentWidth);
    setLabels((all) => (all[id] === w ? all : { ...all, [id]: w }));
  };
  const reveal = () => {
    const { x, width, tools } = view.current;
    const at = active ? tools.get(active) : undefined;
    if (!at || !width) return;
    if (at.x < x) scroll.current?.scrollTo({ x: Math.max(0, at.x - 8), animated: true });
    else if (at.x + at.width > x + width) scroll.current?.scrollTo({ x: at.x + at.width - width + 8, animated: true });
  };
  useEffect(reveal, [active]);
  const press = (tool: ItemTool, why: string | null) => {
    if (tool.Panel) return openPanel(active === tool.id ? null : tool.id);
    if (why) return sayWhy(why);
    tool.run?.(item, project).catch((e) => useEngine.setState({ error: message(e) }));
  };
  const button = (tool: ItemTool, size?: number) => (
    <ToolButton
      tool={tool}
      item={item}
      project={project}
      open={active === tool.id}
      lock={lock}
      width={toolWidth}
      size={size}
      onMeasure={measure(tool.id)}
      onPress={(why) => press(tool, why)}
    />
  );
  return (
    <View style={styles.toolbar}>
      <Pressable accessibilityRole="button" accessibilityLabel="Back to the tools" onPress={() => select(null)} style={styles.back}>
        <ChevronLeft size={22} color={color.muted} />
      </Pressable>
      <View style={styles.divider} />
      <ScrollView
        ref={scroll}
        horizontal
        showsHorizontalScrollIndicator={false}
        scrollEventThrottle={64}
        style={styles.scroll}
        onLayout={(e) => {
          view.current.width = e.nativeEvent.layout.width;
          setRoom(e.nativeEvent.layout.width);
        }}
        onScroll={(e) => {
          view.current.x = e.nativeEvent.contentOffset.x;
          more.onScroll(e);
        }}>
        {tools.map((tool, i) => (
          <View
            key={tool.id}
            onLayout={(e) => {
              view.current.tools.set(tool.id, e.nativeEvent.layout);
              if (tool.id === active) reveal();
            }}>
            {button(tool, natural(tool.id) === undefined ? undefined : natural(tool.id)! + (i < fill.count ? fill.extra : 0))}
          </View>
        ))}
      </ScrollView>
      <MoreTools shown={fill.count > 0} on={more.on} />
      {remove && (
        <>
          <View style={styles.divider} />
          {button(remove)}
        </>
      )}
    </View>
  );
}

/** A tool's icon and label: `accent` while its panel is open, a dot while what it switches is on, dimmed with the reason when it cannot act. */
function ToolButton({
  tool,
  item,
  project,
  open,
  lock,
  width,
  size,
  onMeasure,
  onPress,
}: {
  tool: ItemTool;
  item: Item;
  project: Project;
  open: boolean;
  lock: string | null;
  width: number;
  size?: number;
  onMeasure: (contentWidth: number) => void;
  onPress: (why: string | null) => void;
}) {
  const on = tool.useOn?.(item, project) ?? false;
  const blocked = tool.useWhy?.(item, project) ?? null;
  const why = (!tool.Panel && !tool.always && lock) || blocked;
  const tint = tool.danger ? color.danger : open ? color.accent : color.fg;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: open, checked: tool.useOn ? on : undefined, disabled: !!why }}
      accessibilityHint={why ?? undefined}
      onPress={() => onPress(why)}
      style={[styles.tool, { minWidth: size ?? width }, open && styles.toolOpen, !!why && styles.locked]}>
      <View style={styles.toolContent} onLayout={(e) => onMeasure(e.nativeEvent.layout.width)}>
        <View>
          <tool.Icon size={21} color={tint} />
          {on && <View style={styles.on} />}
        </View>
        <Text
          numberOfLines={1}
          maxFontSizeMultiplier={FIXED_TEXT}
          style={[styles.toolLabel, open && styles.toolLabelOpen, { color: tint }]}>
          {tool.label}
        </Text>
      </View>
    </Pressable>
  );
}

const EDGE = 6;
const BACK = 36;
const TOOL_PAD = 6;

const styles = StyleSheet.create({
  toolbar: { height: 62, paddingHorizontal: EDGE, flexDirection: 'row', alignItems: 'center' },
  back: { width: BACK, height: 50, alignItems: 'center', justifyContent: 'center' },
  divider: { width: 1, height: 28, backgroundColor: '#ffffff1f' },
  scroll: { flex: 1 },
  more: { width: 14, alignItems: 'center' },
  tool: { height: 50, borderRadius: 22, paddingHorizontal: TOOL_PAD, alignItems: 'center', justifyContent: 'center' },
  toolContent: { alignItems: 'center', gap: 4 },
  toolOpen: { backgroundColor: '#2997ff24' },
  on: { position: 'absolute', top: -2, right: -5, width: 7, height: 7, borderRadius: 3.5, backgroundColor: color.accent },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
  toolLabelOpen: { fontFamily: font.semibold },
  locked: { opacity: 0.35 },
});
