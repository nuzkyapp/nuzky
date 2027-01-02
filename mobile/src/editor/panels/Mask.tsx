import { ArrowDown, ArrowUp, Trash2, Undo2 } from 'lucide-react-native';
import { useMemo, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';
import Svg, { Circle, Path, Polygon, Rect } from 'react-native-svg';

import { flipsOf } from '../../../../src/lib/flip';
import {
  MASK_SHAPES,
  addMask,
  hasHeight,
  hasWidth,
  isSubtracted,
  maskInvert,
  maskMode,
  maskName,
  maskShape,
  maskSides,
  maskValues,
  moveMask,
  newMask,
  removeMask,
  tooManyMasks,
} from '../../../../src/lib/mask';
import { maskCorners } from '../../../../src/lib/maskShape';
import type { EditCmd, Mask, MaskKind } from '../../../../src/lib/types';
import { fail } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { changeClips } from '../clipActions';
import { HeadButton, Slide, Switch, Tiles, useReadout, type Tile } from '../controls';
import {
  cancelDrawing,
  chooseMask,
  finishDrawing,
  masksAt,
  startDrawing,
  undoPoint,
  useChosenMask,
  useDrawingSays,
  useMasks,
} from '../MaskPen';
import { ChipRow, PanelTabs } from '../parts';
import type { Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { placed, useKeyframeNote } from './Transform';
import { usePanelState } from '../state';

/** A shape somebody drew, for the tile that draws one. */
const DRAWN: Mask['points'] = [
  [0.1, 0.3],
  [0.55, 0],
  [1, 0.35],
  [0.75, 1],
  [0, 0.85],
];

function Glyph({ kind, tint }: { kind: MaskKind; tint: string }) {
  const corners = maskCorners({ kind, points: DRAWN });
  const shape = { fill: tint, fillOpacity: 0.25, stroke: tint, strokeWidth: 1.5 };
  const half = { fill: tint, fillOpacity: 0.25 };
  return (
    <Svg width={20} height={20} viewBox="0 0 20 20">
      {kind === 'circle' && <Circle cx={10} cy={10} r={7.5} {...shape} />}
      {kind === 'rectangle' && <Rect x={2.5} y={4} width={15} height={12} rx={1} {...shape} />}
      {kind === 'linear' && <Rect x={2.5} y={2.5} width={15} height={7.5} {...half} />}
      {kind === 'linear' && <Path d="M1.5 10h17" stroke={tint} strokeWidth={1.5} />}
      {kind === 'mirror' && <Rect x={2.5} y={6} width={15} height={8} {...half} />}
      {kind === 'mirror' && <Path d="M1.5 6h17M1.5 14h17" stroke={tint} strokeWidth={1.5} />}
      {corners && <Polygon points={corners.map(([x, y]) => `${2.5 + x * 15},${3 + y * 14}`).join(' ')} {...shape} />}
    </Svg>
  );
}

const COLUMNS = 4;

/** The shapes in two rows; `again` while the chosen mask is a drawn one, which Draw replaces. */
function shapeRows(again: boolean) {
  const tiles = MASK_SHAPES.map(({ kind, label }): Tile<MaskKind> => ({
    id: kind,
    label: kind === 'path' && again ? 'Draw again' : label,
    name: kind === 'path' ? `${again ? 'Draw again' : 'Draw'}, by touch on the video. The other shapes need no drawing` : undefined,
    draw: (tint) => <Glyph kind={kind} tint={tint} />,
  }));
  return [tiles.slice(0, COLUMNS), tiles.slice(COLUMNS)];
}

type Tab = 'size' | 'place' | 'edge' | 'mode';
type Value = 'x' | 'y' | 'width' | 'height' | 'rotation' | 'feather';

/** Shows only the part of the picture inside its shapes, each adding to what the ones before it show or taking away from
 * it; their size, place and edge follow the keyframes. Draw takes the points of a shape of one's own on the preview. */
export function MaskPanel({ project, item }: { project: Project; item: Item }) {
  const { clip } = item;
  const ids = [clip.id];
  const [tabbed, setTabbed] = usePanelState<Tab>('mask.tab', 'size');
  const [adding, setAdding] = useState(false);
  const shownMasks = useReadout((tUs) => JSON.stringify(masksAt(clip, tUs)));
  const masks = useMemo(() => JSON.parse(shownMasks) as Mask[], [shownMasks]);
  const chosen = useChosenMask(clip.id, masks.length);
  const note = useKeyframeNote(project, clip);
  const drawing = useMasks((s) => s.drawing);
  const says = useDrawingSays(clip);
  const { content } = clip;
  const asset = content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
  if (!asset) return null;
  const mask = adding ? undefined : masks[chosen];
  if (drawing)
    return (
      <ToolPanel
        title="Draw a mask"
        done={false}
        right={
          <>
            <HeadButton
              label="Undo"
              name="Take the last point back"
              Icon={Undo2}
              always
              why={drawing.points.length === 0 ? 'There is no point to take back.' : null}
              onPress={undoPoint}
            />
            <HeadButton label="Cancel" always onPress={cancelDrawing} />
            <HeadButton label="Done" onPress={finishDrawing} />
          </>
        }>
        <Text accessibilityLiveRegion="polite" style={styles.says}>
          {says}
        </Text>
      </ToolPanel>
    );
  const flips = flipsOf(clip);
  const side = maskSides(asset);
  const tab = mask && !hasHeight(mask.kind) && tabbed === 'size' ? 'place' : tabbed;
  const choose = (index: number) => {
    setAdding(false);
    chooseMask(clip.id, index);
  };
  const change = (build: (clip: Clip) => EditCmd[]) => void changeClips(ids, ({ clip }) => build(clip)).catch(fail);
  const pick = (kind: MaskKind) => {
    if (kind === 'path') {
      startDrawing(clip, mask ? chosen : null);
      return setAdding(false);
    }
    if (mask) {
      if (mask.kind !== kind) change((c) => maskShape(c, chosen, kind));
      return;
    }
    change((c) => addMask(c, newMask(kind, asset)));
    choose(masks.length);
  };
  const move = (to: number) => {
    change((c) => moveMask(c, chosen, to));
    choose(to);
  };
  const row = (label: string, key: Value, min: number, max: number, { per = 1, step = 1, turn = false } = {}) => (
    <Slide
      key={`${chosen}${key}`}
      ids={ids}
      label={label}
      values={[mask![key] * per]}
      scale={turn ? 1 : 100}
      min={min}
      max={max}
      step={step}
      format={turn ? (v) => `${v}°` : undefined}
      change={(v) => placed((t) => maskValues(t, chosen, { [key]: v / per }, flips))}
    />
  );
  const full = tooManyMasks(masks.length);
  return (
    <ToolPanel
      title="Mask"
      detail={mask ? note : adding ? 'Pick a shape to add' : undefined}
      right={
        masks.length > 0 &&
        (adding ? (
          <HeadButton label="Cancel" always onPress={() => setAdding(false)} />
        ) : (
          <>
            <HeadButton label="Remove" Icon={Trash2} onPress={() => change((c) => removeMask(c, chosen))} />
            <HeadButton label="Add mask" why={full && `This clip is full: ${full}.`} onPress={() => setAdding(true)} />
          </>
        ))
      }>
      {masks.length > 1 && !adding && (
        <ChipRow
          label="Masks"
          items={masks.map((m, i) => ({ id: i, label: `${i + 1} ${maskName(m.kind)}` }))}
          current={chosen}
          onPick={choose}
        />
      )}
      {shapeRows(mask?.kind === 'path').map((tiles, i) => (
        <Tiles key={i} label="Mask shape" tiles={tiles} columns={COLUMNS} value={mask?.kind} onPick={pick} />
      ))}
      {mask && (
        <>
          <PanelTabs
            label="Mask settings"
            value={tab}
            onChange={setTabbed}
            tabs={[
              ...(hasHeight(mask.kind) ? [{ id: 'size' as const, label: 'Size' }] : []),
              { id: 'place', label: 'Position' },
              { id: 'edge', label: 'Edge' },
              { id: 'mode', label: 'Combine' },
            ]}
          />
          {tab === 'size' && [
            hasWidth(mask.kind) && row('Width', 'width', 1, 400, { per: side.width }),
            row(hasWidth(mask.kind) ? 'Height' : 'Thickness', 'height', 1, 400, { per: side.height }),
          ]}
          {tab === 'place' && [
            row('Position X', 'x', -100, 100, { step: 0.5 }),
            row('Position Y', 'y', -100, 100, { step: 0.5 }),
            row('Rotation', 'rotation', -180, 180, { turn: true }),
          ]}
          {tab === 'edge' && (
            <>
              {row('Feather', 'feather', 0, 100)}
              <Switch label="Invert" on={[!!mask.invert]} onChange={(on) => change((c) => maskInvert(c, chosen, on))} />
            </>
          )}
          {tab === 'mode' && (
            <>
              <Switch
                label="Subtract from what shows"
                on={[isSubtracted(mask)]}
                onChange={(on) => change((c) => maskMode(c, chosen, on ? 'subtract' : 'add'))}
              />
              {masks.length > 1 && (
                <View style={styles.order}>
                  <HeadButton label="Move earlier" Icon={ArrowUp} why={chosen === 0 ? 'It is the first mask.' : null} onPress={() => move(chosen - 1)} />
                  <HeadButton
                    label="Move later"
                    Icon={ArrowDown}
                    why={chosen === masks.length - 1 ? 'It is the last mask.' : null}
                    onPress={() => move(chosen + 1)}
                  />
                </View>
              )}
            </>
          )}
        </>
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  order: { flexDirection: 'row', gap: 10 },
  says: { color: color.muted, fontFamily: font.regular, fontSize: 14, lineHeight: 20 },
});
