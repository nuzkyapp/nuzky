import { useState } from 'react';
import { Pressable, StyleSheet, View } from 'react-native';
import Svg, { Ellipse, Line, Path, Rect } from 'react-native-svg';

import { findClip } from '../../../../src/lib/project';
import { SHAPES, SHAPE_COLOR, isLine, shapeReach, thickestOutline, withFill } from '../../../../src/lib/shapes';
import type { ShapeKind, ShapeStyle } from '../../../../src/lib/types';
import { edit, isOpen } from '../../engine';
import { color } from '../../theme';
import type { Project } from '../../types';
import { changeClips, showChange, type Change } from '../clipActions';
import { Slide, Switch, fail, playhead } from '../controls';
import { ColorRow, PanelTabs } from '../parts';
import { endEdits } from '../previewEdits';
import { openPanel, select, useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { COLORS } from './TextStyle';

/** The tool for a shape's look, while whose panel is open the shape's edges can be dragged in the preview. */
export const SHAPE = 'shape';

/** Each shape as a new one looks: the red of a new shape, outlined, in a 100 × 64 box. */
function Drawing({ kind }: { kind: ShapeKind }) {
  const line = { stroke: SHAPE_COLOR, strokeWidth: 4, fill: 'none', strokeLinecap: 'round' as const };
  return (
    <Svg viewBox="0 0 100 64" width="78%" height="78%">
      {kind === 'rectangle' && <Rect x={14} y={12} width={72} height={40} {...line} />}
      {kind === 'roundedRectangle' && <Rect x={14} y={12} width={72} height={40} rx={10} {...line} />}
      {kind === 'ellipse' && <Ellipse cx={50} cy={32} rx={34} ry={22} {...line} />}
      {kind === 'arrow' && (
        <>
          <Line x1={14} y1={32} x2={74} y2={32} {...line} />
          <Path d="M70 22 L86 32 L70 42 Z" fill={SHAPE_COLOR} />
        </>
      )}
      {kind === 'line' && <Line x1={16} y1={32} x2={84} y2={32} {...line} />}
    </Svg>
  );
}

/** Adds a shape in the middle of the frame at the playhead, selects it and opens its look. */
async function addShape(kind: ShapeKind) {
  const added = await edit([{ type: 'addShape', startUs: Math.round(playhead()), durationUs: null, kind, style: null, transform: null }]);
  const found = isOpen(added) && added.select[0] ? findClip(added.project, added.select[0]) : null;
  if (!found) return;
  select({ trackId: found.track.id, clipId: found.clip.id });
  openPanel(SHAPE);
}

/** The shapes to add, in the Text tool. */
export const ShapeGrid = () => (
  <View style={styles.grid}>
    {SHAPES.map(({ kind, name }) => (
      <Pressable
        key={kind}
        accessibilityRole="button"
        accessibilityLabel={`Add ${name.toLowerCase()}`}
        onPress={() => addShape(kind).catch(fail)}
        style={styles.tile}>
        <Drawing kind={kind} />
      </Pressable>
    ))}
  </View>
);

/** Changes the shape's look from what it is when the edit is sent, so one setting leaves the others. */
const restyle =
  (patch: Partial<ShapeStyle> | ((style: ShapeStyle) => Partial<ShapeStyle>)): Change =>
  ({ clip }) => {
    if (clip.content.type !== 'shape') return null;
    const { style } = clip.content;
    return { type: 'updateClip', clipId: clip.id, shapeStyle: { ...style, ...(typeof patch === 'function' ? patch(style) : patch) } };
  };

const px = (v: number) => `${v} px`;

type Tab = 'size' | 'fill' | 'outline';

/** A shape's size, fill, outline and corners, or a line's length, thickness and colour. */
export function ShapePanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const [tab, setTab] = useState<Tab>('size');
  const { clip } = item;
  if (clip.content.type !== 'shape') return null;
  const { kind, style } = clip.content;
  const { canvas } = project;
  const ids = [clip.id];
  const size = (label: string, key: 'width' | 'height' | 'strokeWidth', min: number, max: number) => (
    <Slide
      key={key}
      ids={ids}
      label={label}
      values={[style[key]]}
      scale={1}
      min={min}
      max={Math.round(max)}
      format={px}
      change={(v) => restyle({ [key]: v })}
    />
  );
  const colour = (label: string, key: 'fill' | 'strokeColor') => (
    <ColorRow
      key={key}
      label={label}
      colors={COLORS}
      value={style[key] ?? null}
      disabled={!!lock}
      onMove={(c) => showChange(ids, restyle({ [key]: c }))}
      onPick={(c, undoKey) =>
        void changeClips(ids, restyle({ [key]: c }), undoKey)
          .catch(fail)
          .finally(endEdits)
      }
    />
  );
  const thickest = thickestOutline(canvas);
  if (isLine(kind))
    return (
      <ToolPanel title="Shape">
        {size('Length', 'width', 1, shapeReach(canvas, Math.max(canvas.width, canvas.height)))}
        {size('Thickness', 'strokeWidth', 1, thickest)}
        {colour('Color', 'strokeColor')}
      </ToolPanel>
    );
  return (
    <ToolPanel title="Shape">
      <PanelTabs
        label="Shape"
        value={tab}
        onChange={setTab}
        tabs={[
          { id: 'size', label: 'Size' },
          { id: 'fill', label: 'Fill' },
          { id: 'outline', label: 'Outline' },
        ]}
      />
      {tab === 'size' && (
        <>
          {size('Width', 'width', 1, shapeReach(canvas, canvas.width))}
          {size('Height', 'height', 1, shapeReach(canvas, canvas.height))}
          {kind === 'roundedRectangle' && (
            <Slide ids={ids} label="Corners" values={[style.radius ?? 0]} min={0} max={100} change={(radius) => restyle({ radius })} />
          )}
        </>
      )}
      {tab === 'fill' && (
        <>
          <Switch
            label="Fill"
            on={[!!style.fill]}
            onChange={(on) =>
              void changeClips(
                ids,
                restyle((s) => withFill(s, on, canvas)),
              ).catch(fail)
            }
          />
          {style.fill && colour('Color', 'fill')}
        </>
      )}
      {tab === 'outline' && (
        <>
          {size('Width', 'strokeWidth', style.fill ? 0 : 1, thickest)}
          {style.strokeWidth > 0 && colour('Color', 'strokeColor')}
        </>
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  grid: { flexDirection: 'row', gap: 8 },
  tile: {
    flex: 1,
    aspectRatio: 1,
    maxHeight: 72,
    borderRadius: 12,
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
  },
});
