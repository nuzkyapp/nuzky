import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Toggle } from '../../ui';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { Slider } from './Slider';

const [LOW, HIGH] = [Math.log10(0.25), 1];
const TICKS = [0.25, 0.5, 1, 2, 5, 10];

const toSpeed = (v: number) => {
  const speed = Math.max(0.25, Math.round(10 ** (LOW + v * (HIGH - LOW)) * 20) / 20);
  return Math.abs(speed - 1) < 0.04 ? 1 : speed;
};
const toValue = (speed: number) => (Math.log10(speed) - LOW) / (HIGH - LOW);
const times = (speed: number) => `${speed.toFixed(2).replace(/\.?0+$/, '')}×`;
const seconds = (us: number) => `${(us / 1e6).toFixed(1)} s`;

export function SpeedPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const content = item.clip.content.type === 'media' ? item.clip.content : null;
  const saved = content?.speed ?? 1;
  const [speed, setSpeed] = useState(saved);
  useEffect(() => setSpeed(saved), [saved, item.clip.id]);
  if (!content) return null;
  const sourceUs = item.clip.durationUs * saved;
  const hasSound = project.assets.find((a) => a.id === content.assetId)?.hasAudio;
  const run = (cmd: object) =>
    edit([{ type: 'updateClip', clipId: item.clip.id, ...cmd }]).catch((e) => useEngine.setState({ error: message(e) }));

  return (
    <ToolPanel
      title="Speed"
      detail={speed === 1 ? `1×  ·  ${seconds(sourceUs)}` : `${times(speed)}  ·  ${seconds(sourceUs)} → ${seconds(sourceUs / speed)}`}
      done={false}>
      <View style={styles.slider}>
        <Slider
          label="Speed"
          value={toValue(speed)}
          disabled={!!lock}
          onChange={(v) => setSpeed(toSpeed(v))}
          onDone={(v) => toSpeed(v) !== saved && run({ speed: toSpeed(v) })}
        />
        <View style={styles.ticks}>
          {TICKS.map((tick, i) => (
            <Text
              key={tick}
              style={[
                styles.tick,
                i === 0
                  ? { left: 0 }
                  : i === TICKS.length - 1
                    ? { right: 0 }
                    : { left: `${toValue(tick) * 100}%`, width: 40, marginLeft: -20, textAlign: 'center' },
              ]}>
              {tick}×
            </Text>
          ))}
        </View>
      </View>
      {hasSound && (
        <View style={styles.row}>
          <Text style={styles.label}>Keep the voice natural</Text>
          <Toggle
            label="Keep the voice natural"
            value={content.keepPitch ?? false}
            disabled={!!lock}
            onChange={(on) => run({ keepPitch: on })}
          />
        </View>
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  slider: { gap: 6 },
  ticks: { height: 14 },
  tick: { position: 'absolute', color: color.muted, fontFamily: font.regular, fontSize: 11 },
  row: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  label: { color: color.fg, fontFamily: font.regular, fontSize: 13 },
});
