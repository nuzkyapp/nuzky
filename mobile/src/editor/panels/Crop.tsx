import { EDGES, isCropped, uncropEdits, withEdge } from '../../../../src/lib/crop';
import { flipCrop, flipsOf } from '../../../../src/lib/flip';
import { transformAtPlayhead } from '../../../../src/lib/keyframes';
import { NO_CROP } from '../../../../src/lib/presets';
import { edit, fail } from '../../engine';
import type { Project } from '../../types';
import { HeadButton, Slide, useReadout } from '../controls';
import type { Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { placed, useKeyframeNote } from './Transform';

/** The crop tool, while whose panel is open the picture's edges can be dragged in the preview. */
export const CROP = 'crop';

/** How much of each side of the picture is cut, by value, each the side the preview shows there after a flip; the crop follows the keyframes as the place does. */
export function CropPanel({ project, item }: { project: Project; item: Item }) {
  const { clip } = item;
  const flips = flipsOf(clip);
  const crop = useReadout((tUs) => flipCrop(transformAtPlayhead(clip, tUs).crop ?? NO_CROP, flips));
  const note = useKeyframeNote(project, clip);
  return (
    <ToolPanel
      title="Crop"
      detail={note}
      right={
        <HeadButton
          label="Reset"
          why={isCropped(clip) ? null : 'Nothing is cropped.'}
          onPress={() => edit(uncropEdits(clip)).catch(fail)}
        />
      }>
      {EDGES.map(({ key, label }) => (
        <Slide
          key={key}
          ids={[clip.id]}
          label={label}
          values={[crop[key]]}
          min={0}
          max={95}
          step={0.5}
          change={(v) => placed((t) => ({ crop: flipCrop(withEdge(flipCrop(t.crop ?? NO_CROP, flips), key, v), flips) }))}
        />
      ))}
    </ToolPanel>
  );
}
