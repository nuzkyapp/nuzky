import { Blend, Captions, Check, ChevronLeft, Copy, Crop, Gauge, Scissors, Trash2, Volume2, type LucideIcon } from 'lucide-react-native';
import type { ComponentType, ReactNode } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import { edit, message, useEngine } from '../engine';
import { Glass } from '../Glass';
import { color, font, liquidGlass } from '../theme';
import type { Clip, Project, Track } from '../types';
import { CaptionsTool } from './panels/Captions';
import { CropPanel } from './panels/Crop';
import { EditTool } from './panels/Edit';
import { SpeedPanel } from './panels/Speed';
import { TranscriptTool } from './panels/Transcript';
import { TransitionTool } from './panels/Transition';
import { VolumePanel } from './panels/Volume';
import { openPanel, select, useLock, type ClipKind } from './state';

export type Item = { track: Track; clip: Clip; kind: ClipKind };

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
  run?: (item: Item, project: Project) => Promise<void>;
  Panel?: ComponentType<{ project: Project; item: Item }>;
};

export const DOCK_TOOLS: DockTool[] = [
  { id: 'edit', label: 'Edit', Icon: Scissors, Panel: EditTool },
  { id: 'captions', label: 'Captions', Icon: Captions, Panel: CaptionsTool },
  { id: 'transcript', label: 'Transcript', Icon: Scissors, Panel: TranscriptTool, hidden: true, full: true },
  { id: 'transition', label: 'Transition', Icon: Blend, Panel: TransitionTool, hidden: true },
];

const media = (clip: Clip) => (clip.content.type === 'media' ? clip.content : null);
const hasSound = ({ clip }: Item, project: Project) => {
  const content = media(clip);
  return !!content && !!project.assets.find((a) => a.id === content.assetId)?.hasAudio;
};

const playhead = () => useEngine.getState().transport.tUs;

export const ITEM_TOOLS: ItemTool[] = [
  {
    id: 'split',
    label: 'Split',
    Icon: Scissors,
    kinds: ['video', 'overlay', 'audio', 'text', 'caption'],
    run: ({ clip }) => edit([{ type: 'splitClip', clipId: clip.id, atUs: playhead() }]),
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

/** The panel frame every tool shares: its title, an optional detail, the round check that closes it, and why editing
 * is off while the AI edits. A `dock` panel takes the dock's place; the others sit above the item toolbar. */
export function ToolPanel({
  title,
  detail,
  right,
  done = true,
  dock,
  children,
  onClose,
}: {
  title: string;
  detail?: string;
  right?: ReactNode;
  done?: boolean;
  dock?: boolean;
  children: ReactNode;
  onClose?: () => void;
}) {
  const insets = useSafeAreaInsets();
  const lock = useLock();
  const content = (
    <View style={[styles.panel, liquidGlass && styles.glassPanel]}>
      <View style={styles.head}>
        <Text style={styles.title}>{title}</Text>
        {!!detail && <Text style={[styles.detail, !done && !right && styles.detailEnd]}>{detail}</Text>}
        {(done || right) && <View style={styles.spacer} />}
        {right}
        {done && (
          <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={onClose ?? (() => openPanel(null))} style={styles.check}>
            <Check size={16} color="#000" strokeWidth={3} />
          </Pressable>
        )}
      </View>
      {lock && <Text style={styles.lock}>{lock}</Text>}
      {children}
    </View>
  );
  const bottom = liquidGlass ? Math.max(insets.bottom - 8, 12) : insets.bottom;
  if (liquidGlass) {
    return (
      <Glass radius={28} fill style={dock ? [styles.floating, { bottom }] : { width: '100%' }}>
        {content}
      </Glass>
    );
  }
  return <View style={[styles.solid, dock && { paddingBottom: bottom }]}>{content}</View>;
}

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
              accessibilityState={{ selected: active === tool.id }}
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
  floating: { position: 'absolute', left: 12, right: 12 },
  solid: { backgroundColor: color.panel, borderTopColor: color.hairline, borderTopWidth: 1 },
  panel: { paddingTop: 14, paddingHorizontal: 16, paddingBottom: 12, gap: 14 },
  glassPanel: { paddingTop: 16, paddingHorizontal: 18, paddingBottom: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8, minHeight: 30 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  detail: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 12 },
  detailEnd: { flex: 1, textAlign: 'right' },
  lock: { color: color.warn, fontFamily: font.regular, fontSize: 12 },
  locked: { opacity: 0.4 },
  spacer: { flex: 1 },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  toolbar: { flexDirection: 'row', alignItems: 'center' },
  back: { width: 40, alignItems: 'center', justifyContent: 'center', alignSelf: 'stretch' },
  items: { paddingVertical: 4, paddingRight: 6 },
  tool: { width: 56, alignItems: 'center', gap: 5, paddingVertical: 7 },
  toolLabel: { fontFamily: font.medium, fontSize: 11 },
});
