import { SliderChoice } from '../parts';
import type { Transform } from '../../../../src/lib/types';
import { changing, placedPart, type Part } from './state';

/** Where the picture or an image on the cover is, how large and how turned, by value; an image also how see-through. */
export function PlaceSliders({ part, transform }: { part: Part; transform: Transform }) {
  const { onMove, onChange } = changing((patch: Partial<Transform>) => placedPart(part, patch));
  const slider = (
    label: string,
    key: 'x' | 'y' | 'scale' | 'rotation' | 'opacity',
    [min, max]: [number, number],
    step = 1,
    unit = ' %',
  ) => {
    const k = key === 'rotation' ? 1 : 100;
    return {
      ...{ label, min, max, step },
      value: Number((Math.round((transform[key] * k) / step) * step).toFixed(1)),
      format: (v: number) => `${v}${unit}`,
      onMove: (v: number) => onMove({ [key]: v / k }),
      onDone: (v: number, id: string) => onChange({ [key]: v / k }, id),
    };
  };
  const picture = part === 'frame';
  return (
    <SliderChoice
      sliders={[
        slider(picture ? 'Zoom' : 'Size', 'scale', [10, picture ? 400 : 200]),
        slider('Position X', 'x', [-100, 100], 0.5),
        slider('Position Y', 'y', [-100, 100], 0.5),
        slider('Rotation', 'rotation', [-180, 180], 1, '°'),
        ...(picture ? [] : [slider('Opacity', 'opacity', [0, 100])]),
      ]}
    />
  );
}
