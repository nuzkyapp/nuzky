import type { Project } from '../types';
import { PickPanel, hasPickPanel } from './panels/Pick';
import type { Item } from './state';
import { DOCK_TOOLS, ITEM_TOOLS } from './tools';

type Props = { project: Project; panel: string | null; item: Item | null; picking: boolean };

/** The panel of the open tool: of the picked clips, the selected one or the whole video. */
export function OpenTool({ project, panel, item, picking }: Props) {
  if (picking) return <PickPanel project={project} id={panel} />;
  if (item) {
    const tool = ITEM_TOOLS.find((t) => t.id === panel);
    return tool?.Panel ? <tool.Panel project={project} item={item} /> : null;
  }
  const tool = DOCK_TOOLS.find((t) => t.id === panel);
  return tool?.Panel ? <tool.Panel project={project} /> : null;
}

/** Whether `OpenTool` has a panel to show. */
export const opensPanel = ({ panel, item, picking }: Omit<Props, 'project'>) =>
  picking ? hasPickPanel(panel) : (item ? ITEM_TOOLS : DOCK_TOOLS).some((t) => t.id === panel && !!t.Panel);
