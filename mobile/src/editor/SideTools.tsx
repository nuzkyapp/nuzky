import { ChevronLeft, Trash2 } from 'lucide-react-native';
import type { ReactNode } from 'react';
import { StyleSheet, View, type StyleProp, type ViewStyle } from 'react-native';

import { useEngine } from '../engine';
import { Glass } from '../Glass';
import { useWhole } from '../layout';
import { sayWhy } from '../Messages';
import { MoreTool, RailButton, RailCapsule, ToolFace, toolsThatFit } from '../Rail';
import { color } from '../theme';
import type { Project } from '../types';
import { usePickTools } from './panels/Pick';
import { PanelFrame, PanelHead } from './parts';
import { AI_EDITING, openPanel, select, useLock, useWideSlot, type Item } from './state';
import { DOCK_TOOLS, pressTool, toolsOf, useToolState, type DockTool, type ItemTool } from './tools';

/** The panel with the tools that do not fit at the edge or along the bottom. */
export const MORE_TOOLS = 'more';

/** The tool from whose panel another one opens, which stays marked with it. */
const OPENED_FROM: Record<string, string> = { transcript: 'edit', format: 'edit', zoom: 'edit', transition: 'edit' };

/** How many tools the bottom of a tall window shows, More among them. */
const ALONG = 7;

type Look = { tile?: boolean; style?: StyleProp<ViewStyle> };
type Entry = { id: string; open: boolean; face: (look: Look) => ReactNode };
type Tools = { entries: Entry[]; remove: { why: string | null; press: () => void } | null };
type Given = { project: Project; item: Item | null; picking: boolean; panel: string | null };

/** What is pressed in More closes it, unless it opens a panel in its place. */
const closing = (tile: boolean | undefined, opens: boolean, press: () => void) => () => {
  if (tile && !opens) openPanel(null);
  press();
};

/** The tools for what is selected, which are the whole video's while nothing is: one list for every place they stand in. */
function WithTools({ project, item, picking, panel, children }: Given & { children: (tools: Tools) => ReactNode }) {
  if (picking) return <PickedTools project={project} panel={panel}>{children}</PickedTools>;
  if (item && panel !== 'ai') {
    const { tools, remove } = toolsOf(item, project);
    const entries = tools.map((tool) => ({
      id: tool.id,
      open: panel === tool.id,
      face: (look: Look) => <ItemFace key={tool.id} tool={tool} item={item} project={project} panel={panel} {...look} />,
    }));
    return <WithRemove tool={remove} item={item} project={project}>{(removes) => children({ entries, remove: removes })}</WithRemove>;
  }
  const marked = (panel && OPENED_FROM[panel]) ?? panel;
  const entries = DOCK_TOOLS.filter((t) => !t.hidden).map((tool) => ({
    id: tool.id,
    open: marked === tool.id,
    face: (look: Look) => <DockFace key={tool.id} tool={tool} open={marked === tool.id} panel={panel} {...look} />,
  }));
  return children({ entries, remove: null });
}

function PickedTools({ project, panel, children }: { project: Project; panel: string | null; children: (tools: Tools) => ReactNode }) {
  const { count, tools, remove } = usePickTools(project, panel);
  const entries = tools.map(({ id, label, Icon, open, why, run, press }) => ({
    id,
    open,
    face: ({ tile, style }: Look) => (
      <ToolFace key={id} Icon={Icon} label={label} open={open} why={why} tile={tile} style={style} onPress={closing(tile, !run, press)} />
    ),
  }));
  return children({ entries: count ? entries : [], remove: count ? remove : null });
}

function WithRemove({
  tool,
  item,
  project,
  children,
}: {
  tool: ItemTool | undefined;
  item: Item;
  project: Project;
  children: (remove: Tools['remove']) => ReactNode;
}) {
  const lock = useLock();
  return children(tool ? { why: lock, press: () => pressTool(tool, item, project, null, lock) } : null);
}

function ItemFace({ tool, item, project, panel, tile, style }: Look & { tool: ItemTool; item: Item; project: Project; panel: string | null }) {
  const { on, why } = useToolState(tool, item, project, useLock());
  return (
    <ToolFace
      Icon={tool.Icon}
      label={tool.label}
      open={panel === tool.id}
      dot={on}
      why={why}
      tile={tile}
      style={style}
      onPress={closing(tile, !!tool.Panel || !!why, () => pressTool(tool, item, project, panel, why))}
    />
  );
}

function DockFace({ tool, open, panel, tile, style }: Look & { tool: DockTool; open: boolean; panel: string | null }) {
  const locked = useEngine((s) => !!s.snapshot?.openRunLabel);
  const why = locked && !tool.always ? AI_EDITING : null;
  const press = () => {
    if (why) return sayWhy(why);
    if (tool.open) return tool.open();
    const next = panel === tool.id ? null : tool.id;
    // The AI leaves a clip selected, whose own tools would stand in the way of one for the whole video.
    if (next && next !== 'ai') select(null);
    openPanel(next);
  };
  return (
    <ToolFace Icon={tool.Icon} label={tool.label} open={open} why={why} tile={tile} style={style} onPress={closing(tile, !tool.open || !!why, press)} />
  );
}

/** Those that stand in a place for `room` tools, and those behind its More. */
function split(entries: Entry[], room: number) {
  if (entries.length <= room) return { shown: entries, rest: [] };
  return { shown: entries.slice(0, room - 1), rest: entries.slice(room - 1) };
}

/** How many tools the editor's capsule has room for, under Back and Export and over Delete. */
function useToolRoom(removes: boolean) {
  const whole = useWhole();
  return whole.layout === 'stacked' ? ALONG : toolsThatFit(whole, 2, removes ? 1 : 0);
}

const toggleMore = (panel: string | null) => () => {
  // Over the AI these are the whole video's tools also while a clip is selected.
  if (panel === 'ai') select(null);
  openPanel(panel === MORE_TOOLS ? null : MORE_TOOLS);
};

/** The tools in the capsule at the edge, with Delete under it. */
export function SideTools(given: Given) {
  return <WithTools {...given}>{(tools) => <Capsule {...tools} panel={given.panel} />}</WithTools>;
}

function Capsule({ entries, remove, panel }: Tools & { panel: string | null }) {
  const { shown, rest } = split(entries, useToolRoom(!!remove));
  return (
    <>
      {entries.length > 0 && (
        <RailCapsule>
          {shown.map((entry) => entry.face({}))}
          {rest.length > 0 && <MoreTool open={panel === MORE_TOOLS || rest.some((entry) => entry.open)} onPress={toggleMore(panel)} />}
        </RailCapsule>
      )}
      {remove && <Remove {...remove} />}
    </>
  );
}

/** The tools along the bottom of a tall window, with Delete at their end. */
export function BottomTools(given: Given) {
  return <WithTools {...given}>{(tools) => <Along {...tools} panel={given.panel} />}</WithTools>;
}

function Along({ entries, remove, panel }: Tools & { panel: string | null }) {
  const { shown, rest } = split(entries, useToolRoom(!!remove));
  return (
    <View style={styles.along}>
      <View style={styles.bar}>
        {entries.length > 0 && (
          <Glass radius={31} fill style={styles.wide}>
            <View style={styles.row}>
              {shown.map((entry) => entry.face({ style: styles.tool }))}
              {rest.length > 0 && (
                <MoreTool open={panel === MORE_TOOLS || rest.some((entry) => entry.open)} style={styles.tool} onPress={toggleMore(panel)} />
              )}
            </View>
          </Glass>
        )}
      </View>
      {remove && <Remove {...remove} />}
    </View>
  );
}

const Remove = ({ why, press }: NonNullable<Tools['remove']>) => (
  <RailButton Icon={Trash2} label="Delete" tint={color.danger} reason={why} onPress={press} />
);

/** The tools behind More, and with a clip selected the way back to the whole video's. */
export function MorePanel(given: Given) {
  return <WithTools {...given}>{(tools) => <Rest {...tools} back={given.picking || !!given.item} />}</WithTools>;
}

function Rest({ entries, remove, back }: Tools & { back: boolean }) {
  const { rest } = split(entries, useToolRoom(!!remove));
  const across = useWideSlot() && styles.eighth;
  return (
    <PanelFrame>
      <PanelHead title="More" />
      <View style={styles.tiles}>
        {rest.map((entry) => entry.face({ tile: true, style: across }))}
        {back && <ToolFace tile style={across} Icon={ChevronLeft} label="All tools" onPress={() => select(null)} />}
      </View>
    </PanelFrame>
  );
}

const styles = StyleSheet.create({
  along: { flexDirection: 'row', alignItems: 'center', gap: 10 },
  bar: { flex: 1 },
  wide: { width: '100%' },
  row: { height: 62, paddingHorizontal: 8, flexDirection: 'row', alignItems: 'center' },
  /** From nothing, so a tool that joins the others gets the same share as they have. */
  tool: { flex: 1, width: 0 },
  eighth: { width: '12.5%' },
  tiles: { flexDirection: 'row', flexWrap: 'wrap', rowGap: 14, paddingTop: 2 },
});
