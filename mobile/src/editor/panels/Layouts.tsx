import { Plus } from 'lucide-react-native';
import { useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';

import { byPart, partsOf, placeCmds, type SavedLayout } from '../../../../src/lib/layoutParts';
import { refusal } from '../../../../src/lib/savedList';
import {
  UNDER_ALL,
  corner,
  cornerUnder,
  isPip,
  placedIn,
  playTogether,
  rotated,
  splitsFor,
  topDown,
  type Split,
} from '../../../../src/lib/splitScreen';
import { clipFacts } from '../../../../src/lib/project';
import { prompt, showActionSheet } from '../../ActionSheet';
import { edit, message, useEngine } from '../../engine';
import { sayDone, sayWhy } from '../../Messages';
import { setSettings, useSettings } from '../../settings';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { undoOffer } from '../clipActions';
import { PanelTabs, SideRow } from '../parts';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Framing, framed } from './Format';
import { LayoutTile, type Cell } from './LayoutTile';

const fail = (e: unknown) => useEngine.setState({ error: message(e) });

/** Puts the clips in a layout, and says when they never show in it together. */
const share = (clips: Clip[], cmds: object[]) =>
  edit(cmds)
    .then((done) => {
      if (playTogether(clips)) return;
      sayDone(
        'These clips never play at the same time, so the rest of the frame stays empty. Put them over each other first.',
        done,
        undoOffer(done),
      );
    })
    .catch(fail);

const sentence = (text: string) => `${text[0].toUpperCase()}${text.slice(1)}.`;

/** The cells of a split screen as it is drawn: the corner window where a picture of the frame's shape goes. */
const cellsOf = (project: Project, split: Split): readonly Cell[] =>
  isPip(split) ? [corner(project.canvas, project.canvas.width, project.canvas.height), split.cells[1]] : split.cells;

/** The user's own layouts for as many clips as these: a tile puts the clips in one, the last saves where they are now. */
export function MyLayouts({ project, clips }: { project: Project; clips: Clip[] }) {
  const lock = useLock();
  const all = useSettings((s) => s.layouts);
  const layouts = all.filter((l) => l.parts.length === clips.length);
  const keep = (next: SavedLayout[]) => setSettings({ layouts: next });
  const ask = (title: string, value: string, done: (name: string) => string | null) =>
    prompt(
      title,
      undefined,
      [
        { text: 'Cancel', style: 'cancel' },
        {
          text: 'Save',
          isPreferred: true,
          onPress: (typed?: string) => {
            const why = done((typed ?? '').trim());
            if (why) sayWhy(why);
          },
        },
      ],
      value,
    );
  const free = () => {
    for (let n = 1; ; n++) if (!all.some((l) => l.name.toLowerCase() === `my layout ${n}`)) return `My layout ${n}`;
  };
  const save = () =>
    ask('Save layout', '', (typed) => {
      const name = typed || free();
      const parts = partsOf(project, clips, useEngine.getState().transport.tUs);
      if (!parts) return 'Bring every selected clip into the frame to save their layout.';
      const why = refusal(useSettings.getState().layouts, name, null);
      if (!why) keep([...useSettings.getState().layouts, { name, parts }]);
      return why;
    });
  const change = (name: string) =>
    showActionSheet(
      { title: name, options: ['Rename', 'Delete', 'Cancel'], destructiveButtonIndex: 1, cancelButtonIndex: 2, userInterfaceStyle: 'dark' },
      (index) => {
        const kept = useSettings.getState().layouts;
        if (index === 1) keep(kept.filter((l) => l.name !== name));
        if (index !== 0) return;
        ask('Rename layout', name, (to) => {
          const why = refusal(kept, to, name);
          if (!why) keep(kept.map((l) => (l.name === name ? { ...l, name: to } : l)));
          return why;
        });
      },
    );
  return (
    <SideRow label="My layouts">
      {(reveal) => (
        <>
          {layouts.map((layout) => {
            const on = !!byPart(project, clips, layout.parts);
            return (
              <View key={layout.name} onLayout={on ? reveal : undefined}>
                <LayoutTile
                  project={project}
                  label={layout.name}
                  cells={layout.parts.map((p) => p.rect)}
                  on={on}
                  why={lock}
                  fixed
                  onPress={() => share(clips, placeCmds(project, clips, layout.parts))}
                  onLongPress={() => change(layout.name)}
                />
              </View>
            );
          })}
          <Pressable accessibilityRole="button" accessibilityLabel="Save layout" onPress={save} style={styles.save}>
            <Plus size={18} color={color.muted} />
          </Pressable>
        </>
      )}
    </SideRow>
  );
}

/** Whether the picked clips can share the frame: 2 to 4 videos or pictures, none of them only sound. */
export const canSplit = (project: Project, items: Item[]) =>
  items.length >= 2 && items.length <= 4 && items.every((item) => clipFacts(project, item).adjust);

/** Moves each clip to the next part of the layout they are in. */
export function SwapButton({ why, onPress }: { why: string | null; onPress: () => void }) {
  const lock = useLock();
  const off = lock ?? why;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel="Move each clip to the next part"
      accessibilityHint={off ?? undefined}
      accessibilityState={{ disabled: !!off }}
      hitSlop={7}
      onPress={() => (off ? sayWhy(off) : onPress())}
      style={[styles.swap, off && styles.off]}>
      <Text style={styles.swapLabel}>Swap</Text>
    </Pressable>
  );
}

/** How the picked clips share the frame: how each fills a vertical one, the split screens for this many, and the user's own. */
export function SeveralLayout({ project, items }: { project: Project; items: Item[] }) {
  const lock = useLock();
  const split = canSplit(project, items);
  const clips = topDown(
    project,
    items.map((i) => i.clip),
  );
  const splits = split ? splitsFor(clips.length) : [];
  const current = splits.find((s) => placedIn(project, s, clips));
  const placed = current && placedIn(project, current, clips);
  const next = placed && rotated(placed);
  const apply = (layout: Split, order: Clip[]) =>
    share(order, [{ type: 'splitScreen', clipIds: order.map((c) => c.id), layout: layout.layout }]);
  const swapWhy = !current || !next ? 'Choose a split screen first.' : cornerUnder(project, current, next) ? sentence(UNDER_ALL) : null;
  const pictures = framed(project, items);
  const [chosen, setChosen] = useState<'split' | 'each'>('split');
  const tab = !split ? 'each' : pictures.length > 0 ? chosen : 'split';
  return (
    <ToolPanel
      title="Layout"
      right={tab === 'split' && <SwapButton why={swapWhy} onPress={() => current && next && apply(current, next)} />}>
      {split && pictures.length > 0 && (
        <PanelTabs
          label="Layout"
          value={tab}
          onChange={setChosen}
          tabs={[
            { id: 'split', label: 'Split screen' },
            { id: 'each', label: 'Each clip' },
          ]}
        />
      )}
      {tab === 'each' ? (
        <Framing project={project} clipIds={pictures} />
      ) : (
        <>
          <View style={styles.tiles}>
            {splits.map((s) => {
              const order = (s === current && placed) || clips;
              return (
                <LayoutTile
                  key={s.layout}
                  project={project}
                  label={s.label}
                  cells={cellsOf(project, s)}
                  on={s === current}
                  why={lock ?? (cornerUnder(project, s, order) ? sentence(UNDER_ALL) : null)}
                  onPress={() => apply(s, order)}
                />
              );
            })}
          </View>
          <MyLayouts project={project} clips={clips} />
        </>
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  tiles: { flexDirection: 'row', gap: 8 },
  save: {
    width: 78,
    height: 68,
    borderRadius: 12,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: '#ffffff2a',
    alignItems: 'center',
    justifyContent: 'center',
  },
  off: { opacity: 0.35 },
  swap: { height: 30, paddingHorizontal: 12, borderRadius: 15, backgroundColor: color.raised, justifyContent: 'center' },
  swapLabel: { color: color.accent, fontFamily: font.medium, fontSize: 12 },
});
