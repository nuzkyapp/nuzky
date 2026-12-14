import { router } from 'expo-router';
import {
  AudioLines,
  Blend,
  Captions,
  ChevronLeft,
  Copy,
  Crop,
  Gauge,
  Layers,
  Layers2,
  PanelLeftClose,
  PanelRightClose,
  Scissors,
  SlidersHorizontal,
  Snowflake,
  Sparkles,
  Trash2,
  Type,
  Volume2,
  ZoomIn,
  type LucideIcon,
} from 'lucide-react-native';
import { useEffect, useRef, type ComponentType } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View, type ScrollViewInstance } from 'react-native';

import { edit, message, useEngine } from '../engine';
import { color, font } from '../theme';
import type { Clip, Project } from '../types';
import { AiTool } from './panels/Ai';
import { CAPTION_TOOLS, CaptionsTool } from './panels/Captions';
import { CropPanel } from './panels/Crop';
import { OVERLAY_ACTIONS, OVERLAY_TOOLS } from './panels/Overlay';
import { FADE_TOOL, SOUND_ACTIONS, SOUND_TOOLS, hasSound } from './panels/Sound';
import { EditTool, deleteSide, duplicate, freezable, freezeFrame } from './panels/Edit';
import { SpeedPanel } from './panels/Speed';
import { TranscriptTool } from './panels/Transcript';
import { TransitionTool } from './panels/Transition';
import { VolumePanel } from './panels/Volume';
import { FormatTool } from './panels/Format';
import { LookTool } from './panels/Look';
import { TextTool } from './panels/Text';
import { TextEditPanel } from './panels/TextEdit';
import { TRANSFORM_TOOLS } from './panels/Transform';
import { ZoomTool } from './panels/Zoom';
import { TEXT_EDIT, openPanel, select, useLock, type ClipKind, type Item } from './state';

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
};

export const DOCK_TOOLS: DockTool[] = [
  { id: 'ai', label: 'AI', Icon: Sparkles, Panel: AiTool },
  { id: 'edit', label: 'Edit', Icon: Scissors, Panel: EditTool },
  { id: 'audio', label: 'Audio', Icon: AudioLines, open: () => router.push('/sounds') },
  { id: 'text', label: 'Text', Icon: Type, Panel: TextTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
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
  ...OVERLAY_TOOLS,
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
  { id: 'speed', label: 'Speed', Icon: Gauge, kinds: ['video'], when: ({ clip }) => (media(clip)?.speed ?? 0) > 0, Panel: SpeedPanel },
  { id: 'overlaySpeed', label: 'Speed', Icon: Gauge, kinds: ['overlay'], when: isVideo, Panel: SpeedPanel },
  { id: 'volume', label: 'Volume', Icon: Volume2, kinds: ['video', 'overlay'], when: hasSound, Panel: VolumePanel },
  FADE_TOOL,
  { id: 'crop', label: 'Crop', Icon: Crop, kinds: ['video'], Panel: CropPanel },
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
    run: ({ clip }) => duplicate(clip),
  },
  { id: 'layer', label: 'Duplicate as layer', Icon: Layers2, kinds: ['video', 'overlay'], run: ({ clip }) => duplicate(clip, true) },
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

/** The tools every kind shares keep their places: cutting first, then the item's own tools, then copying and Delete. */
const FIRST = ['split', 'deleteLeft', 'deleteRight'];
const LAST = ['duplicate', 'layer', 'delete'];

/** The selected item's tools, in place of the dock, with a chevron back to the dock. */
export function ItemToolbar({ item, project, active }: { item: Item; project: Project; active: string | null }) {
  const lock = useLock();
  const scroll = useRef<ScrollViewInstance>(null);
  const view = useRef({ x: 0, width: 0, tools: new Map<string, { x: number; width: number }>() });
  const fits = ITEM_TOOLS.filter((tool) => tool.kinds.includes(item.kind) && (tool.when?.(item, project) ?? true));
  const ordered = (ids: string[]) => ids.flatMap((id) => fits.filter((t) => t.id === id));
  const tools = [...ordered(FIRST), ...fits.filter((t) => !FIRST.includes(t.id) && !LAST.includes(t.id)), ...ordered(LAST)];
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
    if (why) return useEngine.setState({ error: why });
    tool.run?.(item, project).catch((e) => useEngine.setState({ error: message(e) }));
  };
  return (
    <View style={styles.toolbar}>
      <Pressable accessibilityRole="button" accessibilityLabel="Back to the tools" onPress={() => select(null)} style={styles.back}>
        <ChevronLeft size={20} color={color.muted} />
      </Pressable>
      <ScrollView
        ref={scroll}
        horizontal
        showsHorizontalScrollIndicator={false}
        scrollEventThrottle={64}
        onLayout={(e) => (view.current.width = e.nativeEvent.layout.width)}
        onScroll={(e) => (view.current.x = e.nativeEvent.contentOffset.x)}
        contentContainerStyle={styles.items}>
        {tools.map((tool) => (
          <View
            key={tool.id}
            onLayout={(e) => {
              view.current.tools.set(tool.id, e.nativeEvent.layout);
              if (tool.id === active) reveal();
            }}>
            <ToolButton
              tool={tool}
              item={item}
              project={project}
              open={active === tool.id}
              lock={lock}
              onPress={(why) => press(tool, why)}
            />
          </View>
        ))}
      </ScrollView>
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
  onPress,
}: {
  tool: ItemTool;
  item: Item;
  project: Project;
  open: boolean;
  lock: string | null;
  onPress: (why: string | null) => void;
}) {
  const on = tool.useOn?.(item, project) ?? false;
  const blocked = tool.useWhy?.(item, project) ?? null;
  const why = (!tool.Panel && lock) || blocked;
  const tint = tool.danger ? color.danger : open ? color.accent : color.fg;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: open, checked: tool.useOn ? on : undefined, disabled: !!why }}
      accessibilityHint={why ?? undefined}
      onPress={() => onPress(why)}
      style={[styles.tool, !!why && styles.locked]}>
      <View>
        <tool.Icon size={22} color={tint} />
        {on && <View style={styles.on} />}
      </View>
      <Text numberOfLines={1} style={[styles.toolLabel, { color: tool.danger ? color.danger : open ? color.accent : color.muted }]}>
        {tool.label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  toolbar: { flexDirection: 'row', alignItems: 'center' },
  back: { width: 40, alignItems: 'center', justifyContent: 'center', alignSelf: 'stretch' },
  items: { paddingVertical: 4, paddingRight: 6, gap: 2 },
  tool: { minWidth: 56, paddingHorizontal: 8, alignItems: 'center', gap: 5, paddingVertical: 7 },
  on: { position: 'absolute', top: -2, right: -5, width: 7, height: 7, borderRadius: 3.5, backgroundColor: color.accent },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
});
