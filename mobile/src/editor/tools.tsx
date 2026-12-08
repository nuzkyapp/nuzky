import { Captions, Check, ChevronLeft, Scissors, SlidersHorizontal, Trash2, Type, type LucideIcon } from 'lucide-react-native';
import type { ComponentType, ReactNode } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../engine';
import { color, font } from '../theme';
import type { Clip, Project, Track } from '../types';
import { CaptionsTool } from './panels/Captions';
import { FormatTool } from './panels/Format';
import { LookTool } from './panels/Look';
import { TextTool } from './panels/Text';
import { TextEditPanel } from './panels/TextEdit';
import { TEXT_EDIT, openPanel, select, type ClipKind } from './state';

export type Item = { track: Track; clip: Clip; kind: ClipKind };

/** A tool in the dock: its panel opens in the dock's place. A `hidden` one has no button and opens from another panel. */
export type DockTool = { id: string; label: string; Icon: LucideIcon; Panel: ComponentType<{ project: Project }>; hidden?: boolean };

/** A tool in a selected item's toolbar: it acts at once, or opens its panel above the toolbar. */
export type ItemTool = {
  id: string;
  label: string;
  Icon: LucideIcon;
  kinds: ClipKind[];
  danger?: boolean;
  run?: (item: Item, project: Project) => Promise<void>;
  Panel?: ComponentType<{ project: Project; item: Item }>;
};

export const DOCK_TOOLS: DockTool[] = [
  { id: 'text', label: 'Text', Icon: Type, Panel: TextTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
  { id: 'adjust', label: 'Adjust', Icon: SlidersHorizontal, Panel: LookTool },
  { id: 'format', label: 'Format', Icon: SlidersHorizontal, Panel: FormatTool, hidden: true },
];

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

/** The panel frame every tool shares: its title, an optional detail, and the round check that closes it. */
export function ToolPanel({
  title,
  detail,
  children,
  onClose,
}: {
  title: string;
  detail?: string;
  children: ReactNode;
  onClose?: () => void;
}) {
  return (
    <View style={styles.panel}>
      <View style={styles.head}>
        <Text style={styles.title}>{title}</Text>
        {detail && <Text style={styles.detail}>{detail}</Text>}
        <View style={styles.spacer} />
        <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={onClose ?? (() => openPanel(null))} style={styles.check}>
          <Check size={16} color="#000" strokeWidth={3} />
        </Pressable>
      </View>
      {children}
    </View>
  );
}

/** The selected item's tools, in place of the dock, with a chevron back to the dock. */
export function ItemToolbar({ item, project, active }: { item: Item; project: Project; active: string | null }) {
  const tools = ITEM_TOOLS.filter((tool) => tool.kinds.includes(item.kind));
  const press = (tool: ItemTool) => {
    if (tool.Panel) return openPanel(active === tool.id ? null : tool.id);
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
              accessibilityState={{ selected: active === tool.id }}
              onPress={() => press(tool)}
              style={styles.tool}>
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
  panel: {
    backgroundColor: color.panel,
    borderTopLeftRadius: 20,
    borderTopRightRadius: 20,
    paddingTop: 14,
    paddingHorizontal: 16,
    gap: 14,
  },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  spacer: { flex: 1 },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  toolbar: { flexDirection: 'row', alignItems: 'center' },
  back: { width: 40, alignItems: 'center', justifyContent: 'center', alignSelf: 'stretch' },
  items: { paddingVertical: 4, paddingRight: 6 },
  tool: { width: 56, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
});
