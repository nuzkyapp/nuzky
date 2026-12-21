import { TriangleAlert } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import { ask, edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { Progress, Toggle } from '../../ui';
import { SliderRow } from '../parts';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';

/** What Reduce echo and Even out volume start at when turned on. */
const DEREVERB = 0.8;
const LEVELER = 0.5;

const signedDb = (db: number) => `${db < -0.05 ? '−' : '+'}${Math.abs(db).toFixed(1)} dB`;

/** A setting that is on or off, with a value beside the switch. While the AI edits, pressing it says why it is off. */
export function SwitchRow({
  label,
  value,
  detail,
  warn,
  lock,
  onChange,
}: {
  label: string;
  value: boolean;
  detail?: string;
  /** The detail tells of a problem the switch solves. */
  warn?: boolean;
  lock: string | null;
  onChange: (on: boolean) => void;
}) {
  return (
    <View style={[styles.row, !!lock && styles.off]}>
      <Text numberOfLines={1} style={styles.label}>
        {label}
      </Text>
      {warn && <TriangleAlert size={14} color={color.warn} />}
      {detail && <Text style={styles.detail}>{detail}</Text>}
      <Toggle
        label={detail ? `${label}, ${detail}` : label}
        value={value}
        onChange={(on) => (lock ? useEngine.setState({ error: lock }) : onChange(on))}
      />
    </View>
  );
}

/** The newest job of `kind` on a file, which the engine names `voice:<asset>:…`. */
const useFileJob = (kind: string, assetId: string) =>
  useEngine((s) =>
    Object.values(s.jobs)
      .filter((job) => job.id.startsWith(`${kind}:${assetId}:`))
      .at(-1),
  );

/** How far a setting's sound is prepared, or why it failed and what that means, under the setting. */
function Preparing({ kind, assetId, doing, failed, meanwhile }: Record<'kind' | 'assetId' | 'doing' | 'failed' | 'meanwhile', string>) {
  const job = useFileJob(kind, assetId);
  if (!job || job.cancelled || (job.done && !job.error)) return null;
  if (job.error)
    return <Text style={[styles.line, styles.failed]}>{`${failed}: ${message(job.error).split(': ').pop()}. ${meanwhile}`}</Text>;
  const progress = job.progress ?? 0;
  return (
    <View style={styles.preparing}>
      <Text style={styles.line}>{`${doing}${progress > 0 ? ` · ${Math.round(progress * 100)}%` : ''}`}</Text>
      <Progress value={progress} />
    </View>
  );
}

/** The gain Match loudness gives the clip in dB once its file is measured, else null. */
function useMatchGain(clip: Clip) {
  const c = clip.content.type === 'media' && clip.content.normalize ? clip.content : null;
  const key = c ? [clip.id, c.assetId, c.cleanVoice, c.dereverb ?? 0, c.leveler ?? 0].join() : null;
  // Asked again when a preparation of the file ends.
  const prepared = useEngine((s) =>
    c
      ? Object.values(s.jobs).filter((j) => j.done && ['voice', 'dereverb', 'level'].some((k) => j.id.startsWith(`${k}:${c.assetId}:`)))
          .length
      : 0,
  );
  const [result, setResult] = useState<{ key: string; db: number | null } | null>(null);
  useEffect(() => {
    if (!key) return;
    let live = true;
    const show = (db: number | null) => live && setResult({ key, db });
    const epoch = useEngine.getState().snapshot?.sessionEpoch;
    ask<number | null>('matchGain', { clipId: clip.id, epoch }).then(show, () => show(null));
    return () => {
      live = false;
    };
  }, [clip.id, key, prepared]);
  return result && result.key === key ? result.db : null;
}

/** The voice settings of a clip with sound, in the order the sound goes through them. Playback keeps the sound it has
 * until a setting's own is prepared. */
export function VoicePanel({ item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const matched = useMatchGain(clip);
  if (clip.content.type !== 'media') return null;
  const c = clip.content;
  const gain = matched !== null && c.volume > 0 ? matched + 20 * Math.log10(c.volume) : null;
  const run = (change: object, key?: string) =>
    edit([{ type: 'updateClip', clipId: clip.id, ...change }], key).catch((e) => useEngine.setState({ error: message(e) }));
  const strength = (field: 'dereverb' | 'leveler', label: string, by: string, start: number) => {
    const value = c[field] ?? 0;
    return (
      <>
        <SwitchRow label={label} value={value > 0} lock={lock} onChange={(on) => run({ [field]: on ? start : 0 })} />
        {value > 0 && (
          <SliderRow
            label={by}
            value={Math.round(value * 100)}
            min={1}
            max={100}
            disabled={!!lock}
            format={(v) => `${v}%`}
            onDone={(v, key) => run({ [field]: v / 100 }, key)}
          />
        )}
      </>
    );
  };
  return (
    <ToolPanel title="Voice">
      <SwitchRow label="Clean voice" value={c.cleanVoice} lock={lock} onChange={(on) => run({ cleanVoice: on })} />
      {c.cleanVoice && (
        <Preparing
          kind="voice"
          assetId={c.assetId}
          doing="Cleaning voice"
          failed="The voice could not be cleaned"
          meanwhile="It plays as recorded; turn Clean voice off to export."
        />
      )}
      {strength('dereverb', 'Reduce echo', 'Reduce by', DEREVERB)}
      {(c.dereverb ?? 0) > 0 && (
        <Preparing
          kind="dereverb"
          assetId={c.assetId}
          doing="Reducing echo"
          failed="The echo could not be taken out"
          meanwhile="It plays as recorded; turn Reduce echo off to export."
        />
      )}
      {strength('leveler', 'Even out volume', 'Even out by', LEVELER)}
      <SwitchRow
        label="Match loudness"
        value={!!c.normalize}
        detail={gain !== null ? signedDb(gain) : undefined}
        lock={lock}
        onChange={(on) => run({ normalize: on })}
      />
      {(c.normalize || (c.leveler ?? 0) > 0) && (
        <Preparing
          kind="level"
          assetId={c.assetId}
          doing="Measuring loudness"
          failed="The loudness could not be measured"
          meanwhile="It plays at its own level; turn Even out volume and Match loudness off to export."
        />
      )}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  row: { minHeight: 36, flexDirection: 'row', alignItems: 'center', gap: 6, paddingLeft: 2 },
  label: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 14 },
  detail: { marginRight: 6, color: color.muted, fontFamily: font.regular, fontSize: 12, fontVariant: ['tabular-nums'] },
  preparing: { gap: 6, height: 27, paddingLeft: 2 },
  line: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17, fontVariant: ['tabular-nums'] },
  failed: { color: color.danger },
  off: { opacity: 0.4 },
});
