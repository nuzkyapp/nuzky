import { useEffect, useState } from 'react';

import type { Mono } from '../../../../src/lib/types';
import { result, edit, message, useEngine } from '../../engine';
import type { Project } from '../../types';
import { PanelTabs, SliderRow } from '../parts';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';
import { SwitchRow } from './Voice';

const MAX = 2;
const DUCK_DB = 12;
const MAX_DUCK_DB = 40;

const MONO_FROM: { id: Exclude<Mono, 'off'>; label: string }[] = [
  { id: 'both', label: 'Both sides' },
  { id: 'left', label: 'Left' },
  { id: 'right', label: 'Right' },
];

const decibels = (volume: number) => {
  if (volume <= 0) return 'Muted';
  const db = Math.round(20 * Math.log10(volume));
  return db === 0 ? '0 dB' : `${db > 0 ? '+' : '−'}${Math.abs(db)} dB`;
};

/** The side of the file that has all its sound when a microphone recorded on one side only; asked again once its sound
 * is prepared. */
function useSoundOnlyIn(assetId: string | undefined) {
  const prepared = useEngine((s) => Object.values(s.jobs).some((job) => job.done && !job.error && job.id.startsWith(`audio:${assetId}:`)));
  const [side, setSide] = useState<Mono | null>(null);
  useEffect(() => {
    setSide(null);
    if (!assetId) return;
    let live = true;
    const epoch = useEngine.getState().snapshot?.sessionEpoch;
    result<Mono | null>('soundOnlyIn', { assetId, epoch }).then(
      (found) => live && setSide(found),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [assetId, prepared]);
  return side;
}

/** A clip's volume, going quieter while someone speaks (ducking), and one sound in both ears; a sound says its level in
 * dB. */
export function VolumePanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const content = item.clip.content.type === 'media' ? item.clip.content : null;
  const saved = content?.volume ?? 1;
  const [volume, setVolume] = useState(saved);
  useEffect(() => setVolume(saved), [saved, item.clip.id]);
  const onlyIn = useSoundOnlyIn(content?.assetId);
  const mono = content?.mono ?? 'off';
  const duckDb = content?.duckDb ?? 0;
  const round = (v: number) => Math.round(v * MAX * 100) / 100;
  const run = (change: object, key?: string) =>
    edit([{ type: 'updateClip', clipId: item.clip.id, ...change }], key).catch((e) => useEngine.setState({ error: message(e) }));
  const oneEar = !!onlyIn && mono === 'off';
  return (
    <ToolPanel title="Volume" mono detail={item.kind === 'audio' ? decibels(volume) : `${Math.round(volume * 100)}%`}>
      <Slider
        label="Volume"
        value={volume / MAX}
        text={item.kind === 'audio' ? decibels(volume) : `${Math.round(volume * 100)} %`}
        disabled={!!lock}
        onChange={(v) => setVolume(round(v))}
        onDone={(v) => round(v) !== saved && run({ volume: round(v) })}
        onStep={(v) => run({ volume: round(v) }, `volume:${item.clip.id}`)}
      />
      <SwitchRow label="Quieter while someone speaks" value={duckDb > 0} lock={lock} onChange={(on) => run({ duckDb: on ? DUCK_DB : 0 })} />
      {duckDb > 0 && (
        <SliderRow
          label="Lower by"
          value={Math.round(duckDb)}
          min={1}
          max={MAX_DUCK_DB}
          disabled={!!lock}
          format={(v) => `${v} dB`}
          onDone={(v, key) => run({ duckDb: v }, key)}
        />
      )}
      <SwitchRow
        label="Mono"
        value={mono !== 'off'}
        detail={oneEar ? (onlyIn === 'left' ? 'Left side only' : 'Right side only') : undefined}
        warn={oneEar}
        lock={lock}
        onChange={(on) => run({ mono: on ? (onlyIn ?? 'both') : 'off' })}
      />
      {mono !== 'off' && (
        <PanelTabs
          label="Mono from"
          tabs={MONO_FROM}
          value={mono}
          onChange={(from) => (lock ? useEngine.setState({ error: lock }) : run({ mono: from }))}
        />
      )}
    </ToolPanel>
  );
}
