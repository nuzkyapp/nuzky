import { useEffect, useState } from 'react';

import { edit, message, useEngine } from '../../engine';
import type { Project } from '../../types';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';

const MAX = 2;

export function VolumePanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const saved = item.clip.content.type === 'media' ? item.clip.content.volume : 1;
  const [volume, setVolume] = useState(saved);
  useEffect(() => setVolume(saved), [saved, item.clip.id]);
  const round = (v: number) => Math.round(v * MAX * 100) / 100;
  return (
    <ToolPanel title="Volume" detail={`${Math.round(volume * 100)}%`} done={false}>
      <Slider
        label="Volume"
        value={volume / MAX}
        disabled={!!lock}
        onChange={(v) => setVolume(round(v))}
        onDone={(v) =>
          round(v) !== saved &&
          edit([{ type: 'updateClip', clipId: item.clip.id, volume: round(v) }]).catch((e) => useEngine.setState({ error: message(e) }))
        }
      />
    </ToolPanel>
  );
}
