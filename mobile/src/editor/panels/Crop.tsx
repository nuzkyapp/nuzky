import { useEffect, useEffectEvent } from 'react';
import { create } from 'zustand';

import {
  CROP_RATIOS,
  EDGES,
  cropEdits,
  dragCrop,
  hasRatio,
  isCropped,
  ratioCrop,
  ratioOf,
  recordedCrop,
  resizeCrop,
  sameCrop,
  seenCrop,
  shareRatio,
  turnsOf,
  uncropEdits,
  withEdge,
  type CropRatio,
} from '../../../../src/lib/crop';
import { flipCrop, flipsOf } from '../../../../src/lib/flip';
import { transformAtPlayhead } from '../../../../src/lib/keyframes';
import { NO_CROP } from '../../../../src/lib/presets';
import type { Asset, Crop, Transform } from '../../../../src/lib/types';
import { edit, fail, playhead } from '../../engine';
import type { Clip, Project } from '../../types';
import { changeClips, type Change } from '../clipActions';
import { Dimmed, HeadButton, Slide, useReadout } from '../controls';
import { ChipRow } from '../parts';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { placed, useKeyframeNote } from './Transform';

/** The crop tool, while whose panel is open the picture's edges can be dragged in the preview. */
export const CROP = 'crop';

type Chosen = { clipId: string; ratio: CropRatio };
const NOT_CHOSEN: Chosen = { clipId: '', ratio: 'free' };
/** The ratio the crop keeps while the panel is open, at first the one it had then, and of which clip. */
const useChosen = create<Chosen>(() => NOT_CHOSEN);

/** The file a clip shows; a drawn shape has none and keeps to no ratio. */
const pictureOf = (project: Project, { content }: Clip): Asset | undefined =>
  content.type === 'media' ? project.assets.find((a) => a.id === content.assetId && a.width > 0 && a.height > 0) : undefined;

/** The ratio a crop keeps: the one chosen for the clip, unless the crop lost it, as after Undo, and then the one it has. */
function ratioNow({ clipId, ratio }: Chosen, clip: Clip, asset: Asset, crop: Crop, turns: number): CropRatio {
  const seen = seenCrop(crop, flipsOf(clip), turns);
  return clipId === clip.id && (ratio === 'free' || hasRatio(seen, ratio, asset, turns)) ? ratio : ratioOf(seen, asset, turns);
}

/** The width over the height, in shares of the clip's box, that a crop dragged by an edge keeps; null on Free. */
export function keptShare(project: Project, clip: Clip, t: Transform): number | null {
  const asset = pictureOf(project, clip);
  if (!asset) return null;
  const turns = turnsOf(t.rotation);
  const share = shareRatio(ratioNow(useChosen.getState(), clip, asset, t.crop ?? NO_CROP, turns), asset, turns);
  return share !== null && turns % 2 === 1 ? 1 / share : share;
}

/** Changes the crop as the preview shows it, in every keyframe alike. */
const reshape =
  (build: (seen: Crop, asset: Asset, turns: number) => Crop): Change =>
  ({ clip }, project) => {
    const asset = pictureOf(project, clip);
    if (!asset) return null;
    const { crop, rotation } = transformAtPlayhead(clip, playhead());
    const [flips, turns] = [flipsOf(clip), turnsOf(rotation)];
    const next = recordedCrop(build(seenCrop(crop ?? NO_CROP, flips, turns), asset, turns), flips, turns);
    return sameCrop(next, crop) ? null : cropEdits(clip, project, playhead(), next);
  };

const FULL = 'All of the picture is kept that way. Make the size smaller to move it.';

/** How much of each side of the picture is cut, by value, each the side the preview shows there after a flip; the crop
 * follows the keyframes as the place does. With a ratio chosen, how large the kept part is and where in the picture. */
export function CropPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const ids = [clip.id];
  const flips = flipsOf(clip);
  const asset = pictureOf(project, clip);
  const { turns, ...crop } = useReadout((tUs) => {
    const t = transformAtPlayhead(clip, tUs);
    return { ...(t.crop ?? NO_CROP), turns: turnsOf(t.rotation) };
  });
  const chosen = useChosen();
  const ratio = asset ? ratioNow(chosen, clip, asset, crop, turns) : 'free';
  const keepRatio = useEffectEvent(() => useChosen.setState({ clipId: clip.id, ratio }));
  useEffect(() => keepRatio(), [clip.id]);
  useEffect(() => () => useChosen.setState(NOT_CHOSEN), []);
  const note = useKeyframeNote(project, clip);
  const choose = (ratio: CropRatio) => {
    useChosen.setState({ clipId: clip.id, ratio });
    const shaped = reshape((seen, asset, turns) => {
      const share = shareRatio(ratio, asset, turns);
      return share === null ? seen : ratioCrop(seen, share);
    });
    changeClips(ids, shaped).catch(fail);
  };
  const share = asset ? shareRatio(ratio, asset, turns) : null;
  return (
    <ToolPanel
      title="Crop"
      detail={share === null ? note : undefined}
      right={
        <HeadButton
          label="Reset"
          why={isCropped(clip) ? null : 'Nothing is cropped.'}
          onPress={() => {
            useChosen.setState({ clipId: clip.id, ratio: 'free' });
            edit(uncropEdits(clip)).catch(fail);
          }}
        />
      }>
      {asset && (
        <Dimmed why={lock}>
          <ChipRow label="Ratio" items={CROP_RATIOS} current={ratio} onPick={choose} />
        </Dimmed>
      )}
      {share !== null ? (
        <KeptPart id={clip.id} seen={seenCrop(crop, flips, turns)} share={share} />
      ) : (
        EDGES.map(({ key, label }) => (
          <Slide
            key={key}
            ids={ids}
            label={label}
            values={[flipCrop(crop, flips)[key]]}
            min={0}
            max={95}
            step={0.5}
            change={(v) => placed((t) => ({ crop: flipCrop(withEdge(flipCrop(t.crop ?? NO_CROP, flips), key, v), flips) }))}
          />
        ))
      )}
    </ToolPanel>
  );
}

/** How large the part of the picture a ratio keeps is, 100 % as large as it fits, and where it is, 0 in the middle. */
function KeptPart({ id, seen, share }: { id: string; seen: Crop; share: number }) {
  const largest = Math.min(1, share);
  const place = (label: string, from: 'left' | 'top', to: 'right' | 'bottom') => {
    const room = seen[from] + seen[to];
    return (
      <Dimmed why={room < 0.001 ? FULL : null}>
        <Slide
          ids={[id]}
          label={label}
          values={[room < 0.001 ? 0 : (seen[from] - seen[to]) / room]}
          min={-100}
          max={100}
          change={(v) =>
            reshape((now) => {
              const by = ((now[from] + now[to]) * (1 + v)) / 2 - now[from];
              return dragCrop(now, [0, 0], from === 'left' ? [by, 0] : [0, by], [0, 0], null);
            })
          }
        />
      </Dimmed>
    );
  };
  return (
    <>
      <Slide
        ids={[id]}
        label="Size"
        values={[(1 - seen.left - seen.right) / largest]}
        min={10}
        max={100}
        change={(v) => reshape((now) => resizeCrop(now, (v * largest) / (1 - now.left - now.right)))}
      />
      {place('Position X', 'left', 'right')}
      {place('Position Y', 'top', 'bottom')}
    </>
  );
}
