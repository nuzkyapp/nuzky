import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Toggle } from '../../ui';
import { SliderRow } from '../parts';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';

const MAX = 2;
const DUCK_DB = 12;
const MAX_DUCK_DB = 40;

const decibels = (volume: number) => {
  if (volume <= 0) return 'Muted';
  const db = Math.round(20 * Math.log10(volume));
  return db === 0 ? '0 dB' : `${db > 0 ? '+' : '−'}${Math.abs(db)} dB`;
};

/** A clip's volume; a sound also goes quieter while someone speaks (ducking), and says its level in dB. */
export function VolumePanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const content = item.clip.content.type === 'media' ? item.clip.content : null;
  const saved = content?.volume ?? 1;
  const [volume, setVolume] = useState(saved);
  useEffect(() => setVolume(saved), [saved, item.clip.id]);
  const round = (v: number) => Math.round(v * MAX * 100) / 100;
  const fail = (e: unknown) => useEngine.setState({ error: message(e) });
  const sound = item.kind === 'audio';
  return (
    <ToolPanel title="Volume" mono detail={sound ? decibels(volume) : `${Math.round(volume * 100)}%`}>
      <Slider
        label="Volume"
        value={volume / MAX}
        text={sound ? decibels(volume) : `${Math.round(volume * 100)} %`}
        disabled={!!lock}
        onChange={(v) => setVolume(round(v))}
        onDone={(v) => round(v) !== saved && edit([{ type: 'updateClip', clipId: item.clip.id, volume: round(v) }]).catch(fail)}
        onStep={(v) => edit([{ type: 'updateClip', clipId: item.clip.id, volume: round(v) }], `volume:${item.clip.id}`).catch(fail)}
      />
      {sound && (
        <View style={styles.row}>
          <Text style={styles.label}>Quieter while someone speaks</Text>
          <Toggle
            label="Quieter while someone speaks"
            value={(content?.duckDb ?? 0) > 0}
            disabled={!!lock}
            onChange={(on) => edit([{ type: 'updateClip', clipId: item.clip.id, duckDb: on ? DUCK_DB : 0 }]).catch(fail)}
          />
        </View>
      )}
      {sound && (content?.duckDb ?? 0) > 0 && (
        <SliderRow
          label="Lower by"
          value={Math.round(content?.duckDb ?? DUCK_DB)}
          min={1}
          max={MAX_DUCK_DB}
          disabled={!!lock}
          format={(v) => `${v} dB`}
          onDone={(v, key) => edit([{ type: 'updateClip', clipId: item.clip.id, duckDb: v }], key).catch(fail)}
        />
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  row: { flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center' },
  label: { color: color.fg, fontFamily: font.regular, fontSize: 14 },
});
