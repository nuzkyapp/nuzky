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
import type { ComponentType } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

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
  run?: (item: Item, project: Project) => Promise<unknown>;
  Panel?: ComponentType<{ project: Project; item: Item }>;
};

export const DOCK_TOOLS: DockTool[] = [
  { id: 'ai', label: 'AI', Icon: Sparkles, Panel: AiTool },
  { id: 'edit', label: 'Edit', Icon: Scissors, Panel: EditTool },
  { id: 'audio', label: 'Audio', Icon: AudioLines, open: () => router.push('/sounds') },
  { id: 'text', label: 'Text', Icon: Type, Panel: TextTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
  { id: 'overlay', label: 'Overlay', Icon: Layers, open: () => router.push('/add-media') },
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
    run: async ({ clip }) => {
      await edit([{ type: 'splitClip', clipId: clip.id, atUs: playhead() }]);
    },
  },
  {
    id: 'deleteLeft',
    label: 'Delete left',
    Icon: PanelLeftClose,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    run: ({ clip }, project) => deleteSide(project, 'left', clip),
  },
  {
    id: 'deleteRight',
    label: 'Delete right',
    Icon: PanelRightClose,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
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
  { id: 'duplicate', label: 'Duplicate', Icon: Copy, kinds: ['video', 'overlay', 'audio', 'text', 'caption'], run: ({ clip }) => duplicate(clip) },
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

/** The tools that come last in a kind's toolbar, in this order, so Delete stays where the design has it. */
const LAST: Partial<Record<ClipKind, string[]>> = {
  video: ['delete', 'detach'],
  overlay: ['delete', 'split', 'deleteLeft', 'deleteRight'],
};

/** The selected item's tools, in place of the dock, with a chevron back to the dock. */
export function ItemToolbar({ item, project, active }: { item: Item; project: Project; active: string | null }) {
  const lock = useLock();
  const last = LAST[item.kind] ?? [];
  const fits = ITEM_TOOLS.filter((tool) => tool.kinds.includes(item.kind) && (tool.when?.(item, project) ?? true));
  const tools = [...fits.filter((t) => !last.includes(t.id)), ...last.flatMap((id) => fits.filter((t) => t.id === id))];
  const press = (tool: ItemTool) => {
    if (tool.Panel) return openPanel(active === tool.id ? null : tool.id);
    if (lock) return useEngine.setState({ error: lock });
    tool.run?.(item, project).catch((e) => useEngine.setState({ error: message(e) }));
  };
  return (
    <View style={styles.toolbar}>
      <Pressable accessibilityRole="button" accessibilityLabel="Back to the tools" onPress={() => select(null)} style={styles.back}>
        <ChevronLeft size={20} color={color.muted} />
      </Pressable>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.items}>
        {tools.map((tool) => (
          <ToolButton
            key={tool.id}
            tool={tool}
            item={item}
            project={project}
            open={active === tool.id}
            locked={!!lock && !tool.Panel}
            lock={lock}
            onPress={() => press(tool)}
          />
        ))}
      </ScrollView>
    </View>
  );
}

function ToolButton({
  tool,
  item,
  project,
  open,
  locked,
  lock,
  onPress,
}: {
  tool: ItemTool;
  item: Item;
  project: Project;
  open: boolean;
  locked: boolean;
  lock: string | null;
  onPress: () => void;
}) {
  const lit = open || (tool.useOn?.(item, project) ?? false);
  const tint = tool.danger ? color.danger : lit ? color.accent : color.fg;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ selected: lit, disabled: locked }}
      accessibilityHint={lock ?? undefined}
      onPress={onPress}
      style={[styles.tool, locked && styles.locked]}>
      <tool.Icon size={22} color={tint} />
      <Text numberOfLines={1} style={[styles.toolLabel, { color: tool.danger ? color.danger : lit ? color.accent : color.muted }]}>
        {tool.label}
      </Text>
    </Pressable>
  );
}

const styles = StyleSheet.create({
  toolbar: { flexDirection: 'row', alignItems: 'center' },
  back: { width: 40, alignItems: 'center', justifyContent: 'center', alignSelf: 'stretch' },
  items: { paddingVertical: 4, paddingRight: 6 },
  tool: { minWidth: 52, paddingHorizontal: 2, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
});
