import { View } from 'react-native';

import { cornerEdits, cornersOf, type Corners } from '../../../../src/lib/crop';
import { NO_SHAPE } from '../../../../src/lib/presets';
import type { Shape } from '../../../../src/lib/types';
import { fail, playhead } from '../../engine';
import type { Clip, Project } from '../../types';
import { changeClips, showChange, type Change } from '../clipActions';
import { HeadButton, Slide, Tiles, type Tile } from '../controls';
import { ColorRow } from '../parts';
import { endEdits } from '../previewEdits';
import { useLock, type Item } from '../state';
import { canvasUnit } from '../styles';
import { ToolPanel } from '../ToolPanel';
import { COLORS } from './TextStyle';

/** The widest border the slider sets, in pixels of a 1080p picture, as on the desktop. */
const WIDEST = 40;

const glyph = (radius: number) => (tint: string) => (
  <View style={{ width: 20, height: 20, borderWidth: 1.5, borderRadius: radius, borderColor: tint }} />
);

const CORNERS: Tile<Corners>[] = [
  { id: 'rectangle', label: 'Rectangle', draw: glyph(2) },
  { id: 'rounded', label: 'Rounded', draw: glyph(6) },
  { id: 'circle', label: 'Circle', draw: glyph(10) },
];

const shapeOf = (clip: Clip): Shape => ({ ...NO_SHAPE, ...(clip.content.type === 'media' ? clip.content.shape : null) });

export const hasShape = (clip: Clip) => {
  const { radius, borderWidth, shadow } = shapeOf(clip);
  return radius > 0 || borderWidth > 0 || shadow > 0;
};

const reshape =
  (patch: Partial<Shape>): Change =>
  ({ clip }) => ({ type: 'updateClip', clipId: clip.id, shape: { ...shapeOf(clip), ...patch } });

/** A video's or a picture's corners, border and shadow. */
export function CornersPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const ids = [clip.id];
  const { radius, borderWidth, borderColor, shadow } = shapeOf(clip);
  const corners = cornersOf(radius);
  const unit = canvasUnit(project.canvas);
  const set = (patch: Partial<Shape>, key?: string) => changeClips(ids, reshape(patch), key).catch(fail).finally(endEdits);
  const pick = (to: Corners) =>
    to !== corners && changeClips(ids, ({ clip }, project) => cornerEdits(clip, project, playhead(), to)).catch(fail);
  return (
    <ToolPanel
      title="Shape"
      right={<HeadButton label="Reset" why={hasShape(clip) ? null : 'The picture has plain edges.'} onPress={() => set(NO_SHAPE)} />}>
      <Tiles label="Corners" tiles={CORNERS} value={corners} onPick={pick} />
      {corners === 'rounded' && (
        <Slide ids={ids} label="Corners" values={[radius]} min={1} max={99} change={(radius) => reshape({ radius })} />
      )}
      <Slide
        ids={ids}
        label="Border"
        values={[borderWidth]}
        scale={1}
        min={0}
        max={Math.round(WIDEST * unit)}
        format={(v) => `${v} px`}
        change={(borderWidth) => reshape({ borderWidth })}
      />
      {borderWidth > 0 && (
        <ColorRow
          label="Border color"
          colors={COLORS}
          value={borderColor}
          disabled={!!lock}
          onMove={(borderColor) => showChange(ids, reshape({ borderColor }))}
          onPick={(borderColor, key) => set({ borderColor }, key)}
        />
      )}
      <Slide ids={ids} label="Shadow" values={[shadow]} min={0} max={100} change={(shadow) => reshape({ shadow })} />
    </ToolPanel>
  );
}
