import { router } from 'expo-router';
import {
  Blend,
  Captions,
  ChevronLeft,
  ChevronRight,
  Clapperboard,
  ClipboardCopy,
  Copy,
  Gauge,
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
  ScrollText,
  SlidersHorizontal,
  Snowflake,
  Aperture,
  Trash2,
  Type,
  Volume2,
  Sparkles,
  Speech as SpeechIcon,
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

import { shotOf } from '../../../src/lib/shots';
import { askAi } from '../ai';
import { edit, message, playhead, useEngine } from '../engine';
import { sayWhy } from '../Messages';
import { FIXED_TEXT, color, font, liquidGlass } from '../theme';
import { More, pagesOf, useMore } from '../WholeRow';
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
import { speechOf } from '../speechClip';
import { VOICEOVER } from './voiceover';

export type { Item } from './state';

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
  /** The kinds of items it is for; without them, all. */
  kinds?: ClipKind[];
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
  { id: 'ai', label: 'AI', Icon: Sparkles, Panel: AiTool, always: true },
  { id: 'edit', label: 'Edit', Icon: Scissors, Panel: EditTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
  { id: 'text', label: 'Text', Icon: Type, Panel: TextTool },
  { id: 'audio', label: 'Audio', Icon: Music2, open: () => router.push('/sounds') },
  { id: 'project', label: 'Project', Icon: ListChecks, Panel: StatusTool, always: true },
  { id: VOICEOVER, label: 'Voiceover', Icon: Mic, Panel: VoiceoverTool },
  { id: 'effects', label: 'Effects', Icon: Aperture, Panel: EffectsTool },
  { id: 'overlay', label: 'Overlay', Icon: Layers2, open: () => router.push({ pathname: '/add-media', params: { as: 'overlay' } }) },
  { id: 'adjust', label: 'Adjust', Icon: SlidersHorizontal, Panel: LookTool },
  { id: 'transcript', label: 'Transcript', Icon: ScrollText, Panel: TranscriptTool, hidden: true, full: true },
  { id: 'transition', label: 'Transition', Icon: Blend, Panel: TransitionTool, hidden: true },
  { id: 'format', label: 'Format', Icon: SlidersHorizontal, Panel: FormatTool, hidden: true },
  { id: 'zoom', label: 'Zoom', Icon: ZoomIn, Panel: ZoomTool, hidden: true },
];

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const isVideo = ({ clip }: Item, project: Project) => {
  const content = media(clip);
  return !!content && content.speed > 0 && project.assets.find((a) => a.id === content.assetId)?.kind === 'video';
};

/** Whether the playhead is inside the clip, at least `marginUs` from its edges. */
const usePlayheadIn = (clip: Clip, marginUs: number) =>
  useEngine((s) => s.transport.tUs > clip.startUs + marginUs && s.transport.tUs < clip.startUs + clip.durationUs - marginUs);

const useSideWhy = ({ clip }: Item, project: Project) =>
  usePlayheadIn(clip, 1e6 / project.canvas.fps) ? null : 'Move the playhead inside the clip to delete one side of it.';

export const ITEM_TOOLS: ItemTool[] = [
  { id: TEXT_EDIT, label: 'Edit', Icon: Type, kinds: ['text'], Panel: TextEditPanel },
  { id: 'soundVolume', label: 'Volume', Icon: Volume2, kinds: ['audio'], Panel: VolumePanel },
  {
    id: 'speech',
    label: 'Words',
    Icon: SpeechIcon,
    kinds: ['audio'],
    when: ({ clip }, project) => !!speechOf(project, clip),
    run: async ({ clip }) => router.push({ pathname: '/read-aloud', params: { clip: clip.id } }),
  },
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
    Icon: Aperture,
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
    useWhy: ({ clip }) => (usePlayheadIn(clip, 0) ? null : 'Move the playhead inside the clip to split it.'),
    run: async ({ clip }) => {
      await edit([{ type: 'splitClip', clipId: clip.id, atUs: playhead() }]);
    },
  },
  {
    id: 'ask',
    label: 'Ask AI',
    Icon: Sparkles,
    always: true,
    run: async () => askAi(),
  },
  {
    id: 'deleteLeft',
    label: 'Trim left',
    Icon: PanelLeftClose,
    useWhy: useSideWhy,
    run: ({ clip }, project) => deleteSide(project, 'left', clip),
  },
  {
    id: 'deleteRight',
    label: 'Trim right',
    Icon: PanelRightClose,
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
    id: 'fillShot',
    label: 'Fill',
    Icon: Clapperboard,
    kinds: ['video', 'overlay'],
    when: ({ clip }, project) => !!shotOf(project, clip.id),
    run: async ({ clip }, project) => router.push({ pathname: '/fill-shots', params: { clip: shotOf(project, clip.id)?.clip.id } }),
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
    run: ({ clip }) => duplicateClips([clip.id]),
  },
  { id: 'layer', label: 'Duplicate as layer', Icon: Layers2, kinds: ['video', 'overlay'], run: ({ clip }) => duplicateAsLayer([clip.id]) },
  {
    id: 'copy',
    label: 'Copy',
    Icon: ClipboardCopy,
    always: true,
    run: async ({ clip }) => copyClips([clip.id]),
  },
  {
    id: 'pasteLook',
    label: 'Paste look',
    Icon: Paintbrush,
    when: ({ clip }, project) => lookBlocker(project, [clip.id]) === null,
    run: ({ clip }) => pasteLook([clip.id]),
  },
  {
    id: 'track',
    label: 'Track',
    Icon: Rows3,
    useOn: ({ track }) => track.hidden || track.muted || !!track.locked,
    Panel: TrackPanel,
  },
  ...OVERLAY_ACTIONS,
  {
    id: 'delete',
    label: 'Delete',
    Icon: Trash2,
    danger: true,
    run: async ({ clip }) => {
      await edit([{ type: 'deleteClips', clipIds: [clip.id] }]);
      select(null);
    },
  },
];

/** The toolbar's order for every kind: what the clip is most often changed by, Split, its other tools, then cutting a
 * side and copying. Delete stays at the toolbar's end. */
const ORDER = [
  'fillShot',
  TEXT_EDIT,
  GRAPHIC_EDIT,
  'captionText',
  'captionStyle',
  'shape',
  'speech',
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
  'stabilize',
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
const rank = (tool: ItemTool) => ORDER.indexOf(tool.id);

/** The tools a selected item has, in the toolbar's order, and Delete apart. */
export function toolsOf(item: Item, project: Project) {
  const fits = ITEM_TOOLS.filter((tool) => (tool.kinds?.includes(item.kind) ?? true) && (tool.when?.(item, project) ?? true));
  return {
    tools: fits.filter((t) => t.id !== 'delete').sort((a, b) => rank(a) - rank(b)),
    remove: fits.find((t) => t.id === 'delete'),
  };
}

/** Opens the tool's panel or closes it, or has it act, or says why it cannot. */
export function pressTool(tool: ItemTool, item: Item, project: Project, active: string | null, why: string | null) {
  if (tool.Panel) return openPanel(active === tool.id ? null : tool.id);
  if (why) return sayWhy(why);
  tool.run?.(item, project).catch((e) => useEngine.setState({ error: message(e) }));
}

/** Whether what the tool switches is on, and why it cannot act now. */
export function useToolState(tool: ItemTool, item: Item, project: Project, lock: string | null) {
  const on = tool.useOn?.(item, project) ?? false;
  const blocked = tool.useWhy?.(item, project) ?? null;
  return { on, why: (!tool.Panel && !tool.always && lock) || blocked };
}

/** How wide each tool of a toolbar is, so that a page of whole ones fills it, where the pages start and the room after the
 * last tool, which never has a page for itself. Null while all fit. */
export function fillToolbar(widths: (number | undefined)[], room: number) {
  const pages = pagesOf(widths, room);
  if (!pages) return null;
  const sum = (page: number[]) => page.reduce((all, w) => all + w, 0);
  const spare = (page: number[]) => Math.max(0, room - sum(page)) / page.length;
  const [before, last] = pages.slice(-2);
  if (last.length === 1 && before.length > 2 && sum(last) + before.at(-1)! <= room) last.unshift(before.pop()!);
  const extra = Math.min(spare(last), spare(before));
  return {
    sizes: pages.flatMap((page) => page.map((w) => w + (page === last ? extra : spare(page)))),
    starts: pages.map((_, i) => i * room),
    end: (spare(last) - extra) * last.length,
  };
}

/** The selected item's tools, in place of the dock, with a chevron back to the dock and Delete at the end. */
export function ItemToolbar({ item, project, active }: { item: Item; project: Project; active: string | null }) {
  const lock = useLock();
  useEditor((s) => s.clipboard);
  const width = useEditorWidth() - (liquidGlass ? 24 : 0);
  const scroll = useRef<ScrollViewInstance>(null);
  const view = useRef({ x: 0, width: 0, tools: new Map<string, { x: number; width: number }>() });
  const [room, setRoom] = useState(0);
  const [labels, setLabels] = useState<Record<string, number>>({});
  const more = useMore();
  const { tools, remove } = toolsOf(item, project);
  const toolWidth = Math.max(52, (width - 2 * EDGE - BACK - 2) / 6);
  const natural = (id: string) => (labels[id] === undefined ? undefined : Math.max(toolWidth, labels[id] + 2 * TOOL_PAD));
  const fill = fillToolbar(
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
    if (at.x < x - 1 || at.x + at.width > x + width + 1)
      scroll.current?.scrollTo({ x: Math.floor((at.x + 1) / width) * width, animated: true });
  };
  useEffect(reveal, [active]);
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
      onPress={(why) => pressTool(tool, item, project, active, why)}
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
        snapToOffsets={fill?.starts}
        decelerationRate={fill ? 'fast' : 'normal'}
        contentContainerStyle={{ paddingRight: fill?.end }}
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
            {button(tool, fill?.sizes[i] ?? natural(tool.id))}
          </View>
        ))}
      </ScrollView>
      <More shown={!!fill} on={more.on} />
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
  const { on, why } = useToolState(tool, item, project, lock);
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
          style={[styles.toolLabel, open && styles.toolLabelOpen, tool.danger && { color: color.danger }]}>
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
  tool: { height: 50, borderRadius: 22, paddingHorizontal: TOOL_PAD, alignItems: 'center', justifyContent: 'center' },
  toolContent: { alignItems: 'center', gap: 4 },
  toolOpen: { backgroundColor: color.accentTint },
  on: { position: 'absolute', top: -2, right: -5, width: 7, height: 7, borderRadius: 3.5, backgroundColor: color.accent },
  toolLabel: { color: color.fg, fontFamily: font.medium, fontSize: 11 },
  toolLabelOpen: { fontFamily: font.semibold },
  locked: { opacity: 0.35 },
});
