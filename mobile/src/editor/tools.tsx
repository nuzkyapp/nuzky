import {
  Blend,
  Captions,
  ChevronLeft,
  Copy,
  Crop,
  Gauge,
  Scissors,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  Type,
  Volume2,
  type LucideIcon,
} from 'lucide-react-native';
import type { ComponentType } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../engine';
import { color, font } from '../theme';
import type { Clip, Project } from '../types';
import { AiTool } from './panels/Ai';
import { CaptionsTool } from './panels/Captions';
import { CropPanel } from './panels/Crop';
import { EditTool } from './panels/Edit';
import { SpeedPanel } from './panels/Speed';
import { TranscriptTool } from './panels/Transcript';
import { TransitionTool } from './panels/Transition';
import { VolumePanel } from './panels/Volume';
import { FormatTool } from './panels/Format';
import { LookTool } from './panels/Look';
import { TextTool } from './panels/Text';
import { TextEditPanel } from './panels/TextEdit';
import { TEXT_EDIT, openPanel, select, useLock, type ClipKind, type Item } from './state';

export type { Item } from './state';
export { ToolPanel } from './ToolPanel';

/** A tool in the dock: its panel opens in the dock's place. A `hidden` one opens from another panel or the timeline;
 * a `full` one takes the timeline's place too. */
export type DockTool = {
  id: string;
  label: string;
  Icon: LucideIcon;
  Panel: ComponentType<{ project: Project }>;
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
  run?: (item: Item, project: Project) => Promise<unknown>;
  Panel?: ComponentType<{ project: Project; item: Item }>;
};

export const DOCK_TOOLS: DockTool[] = [
  { id: 'ai', label: 'AI', Icon: Sparkles, Panel: AiTool },
  { id: 'edit', label: 'Edit', Icon: Scissors, Panel: EditTool },
  { id: 'text', label: 'Text', Icon: Type, Panel: TextTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
  { id: 'adjust', label: 'Adjust', Icon: SlidersHorizontal, Panel: LookTool },
  { id: 'transcript', label: 'Transcript', Icon: Scissors, Panel: TranscriptTool, hidden: true, full: true },
  { id: 'transition', label: 'Transition', Icon: Blend, Panel: TransitionTool, hidden: true },
  { id: 'format', label: 'Format', Icon: SlidersHorizontal, Panel: FormatTool, hidden: true },
];

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const hasSound = ({ clip }: Item, project: Project) => {
  const content = media(clip);
  return !!content && !!project.assets.find((a) => a.id === content.assetId)?.hasAudio;
};

const playhead = () => useEngine.getState().transport.tUs;

export const ITEM_TOOLS: ItemTool[] = [
  { id: TEXT_EDIT, label: 'Edit', Icon: Type, kinds: ['text'], Panel: TextEditPanel },
  {
    id: 'split',
    label: 'Split',
    Icon: Scissors,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    run: async ({ clip }) => {
      await edit([{ type: 'splitClip', clipId: clip.id, atUs: playhead() }]);
    },
  },
  { id: 'speed', label: 'Speed', Icon: Gauge, kinds: ['video'], when: ({ clip }) => (media(clip)?.speed ?? 0) > 0, Panel: SpeedPanel },
  { id: 'volume', label: 'Volume', Icon: Volume2, kinds: ['video'], when: hasSound, Panel: VolumePanel },
  { id: 'crop', label: 'Crop', Icon: Crop, kinds: ['video'], Panel: CropPanel },
  {
    id: 'duplicate',
    label: 'Duplicate',
    Icon: Copy,
    kinds: ['video'],
    run: ({ clip }) => edit([{ type: 'duplicateClip', clipId: clip.id }]),
  },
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

/** The selected item's tools, in place of the dock, with a chevron back to the dock. */
export function ItemToolbar({ item, project, active }: { item: Item; project: Project; active: string | null }) {
  const lock = useLock();
  const tools = ITEM_TOOLS.filter((tool) => tool.kinds.includes(item.kind) && (tool.when?.(item, project) ?? true));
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
        {tools.map((tool) => {
          const tint = tool.danger ? color.danger : active === tool.id ? color.accent : color.fg;
          return (
            <Pressable
              key={tool.id}
              accessibilityRole="button"
              accessibilityState={{ selected: active === tool.id, disabled: !!lock && !tool.Panel }}
              accessibilityHint={lock ?? undefined}
              onPress={() => press(tool)}
              style={[styles.tool, lock && !tool.Panel && styles.locked]}>
              <tool.Icon size={22} color={tint} />
              <Text style={[styles.toolLabel, { color: tool.danger ? color.danger : active === tool.id ? color.accent : color.muted }]}>
                {tool.label}
              </Text>
            </Pressable>
          );
        })}
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  toolbar: { flexDirection: 'row', alignItems: 'center' },
  back: { width: 40, alignItems: 'center', justifyContent: 'center', alignSelf: 'stretch' },
  items: { paddingVertical: 4, paddingRight: 6 },
  tool: { width: 56, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
  locked: { opacity: 0.35 },
});
