import { Ban } from 'lucide-react-native';
import { useState } from 'react';
import { StyleSheet, View } from 'react-native';

import { transformAtPlayhead } from '../../../../src/lib/keyframes';
import { invertEdits, maskEdits, maskSides } from '../../../../src/lib/mask';
import type { Mask, MaskKind } from '../../../../src/lib/types';
import type { Project } from '../../types';
import { changeClips } from '../clipActions';
import { Slide, Switch, Tiles, fail, playhead, useReadout, type Tile } from '../controls';
import { PanelTabs } from '../parts';
import type { Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { placed, useKeyframeNote } from './Transform';

/** The mask tool, while whose panel is open the fingers on the preview move, size and turn the mask. */
export const MASK = 'mask';

const MASKS: Tile<MaskKind | 'none'>[] = [
  { id: 'none', label: 'None', draw: (tint) => <Ban size={20} color={tint} /> },
  { id: 'circle', label: 'Circle', draw: (tint) => <View style={[styles.glyph, styles.round, { borderColor: tint }]} /> },
  { id: 'rectangle', label: 'Rectangle', draw: (tint) => <View style={[styles.glyph, { borderColor: tint }]} /> },
  {
    id: 'linear',
    label: 'Linear',
    draw: (tint) => (
      <View style={[styles.glyph, styles.half, { borderColor: tint }]}>
        <View style={[styles.side, { backgroundColor: tint }]} />
      </View>
    ),
  },
];

type Tab = 'size' | 'place' | 'edge';
type Value = 'x' | 'y' | 'width' | 'height' | 'rotation' | 'feather';

/** Shows only the part of the picture inside a shape; its size, place and edge follow the keyframes. */
export function MaskPanel({ project, item }: { project: Project; item: Item }) {
  const { clip } = item;
  const ids = [clip.id];
  const [chosen, setChosen] = useState<Tab>('size');
  const mask = useReadout((tUs): Mask | null => transformAtPlayhead(clip, tUs).mask ?? null);
  const note = useKeyframeNote(project, clip);
  const { content } = clip;
  const asset = content.type === 'media' ? project.assets.find((a) => a.id === content.assetId) : undefined;
  if (!asset) return null;
  const side = maskSides(asset);
  const kind = mask?.kind ?? 'none';
  const tab = kind === 'linear' && chosen === 'size' ? 'place' : chosen;
  const pick = (to: MaskKind | 'none') => to !== kind && changeClips(ids, ({ clip }) => maskEdits(clip, to, asset, playhead())).catch(fail);
  const row = (label: string, key: Value, min: number, max: number, { per = 1, step = 1, turn = false } = {}) => (
    <Slide
      key={key}
      ids={ids}
      label={label}
      values={[mask![key] * per]}
      scale={turn ? 1 : 100}
      min={min}
      max={max}
      step={step}
      format={turn ? (v) => `${v}°` : undefined}
      change={(v) => placed((t) => (t.mask ? { mask: { ...t.mask, [key]: v / per } } : {}))}
    />
  );
  return (
    <ToolPanel title="Mask" detail={mask ? note : undefined}>
      <Tiles label="Mask" tiles={MASKS} value={kind} onPick={pick} />
      {mask && (
        <>
          <PanelTabs
            label="Mask settings"
            value={tab}
            onChange={setChosen}
            tabs={[
              ...(kind === 'linear' ? [] : [{ id: 'size' as const, label: 'Size' }]),
              { id: 'place', label: 'Position' },
              { id: 'edge', label: 'Edge' },
            ]}
          />
          {tab === 'size' && [row('Width', 'width', 1, 400, { per: side.width }), row('Height', 'height', 1, 400, { per: side.height })]}
          {tab === 'place' && [
            row('Position X', 'x', -100, 100, { step: 0.5 }),
            row('Position Y', 'y', -100, 100, { step: 0.5 }),
            row('Rotation', 'rotation', -180, 180, { turn: true }),
          ]}
          {tab === 'edge' && (
            <>
              {row('Feather', 'feather', 0, 100)}
              <Switch
                label="Invert"
                on={[!!mask.invert]}
                onChange={(on) => void changeClips(ids, ({ clip }) => invertEdits(clip, on)).catch(fail)}
              />
            </>
          )}
        </>
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  glyph: { width: 20, height: 20, borderWidth: 1.5, borderRadius: 2 },
  round: { borderRadius: 10 },
  half: { overflow: 'hidden' },
  side: { height: '50%' },
});
