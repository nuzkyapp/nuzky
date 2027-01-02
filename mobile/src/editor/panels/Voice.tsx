import { useEffect, useState } from 'react';
import { StyleSheet, Text, View } from 'react-native';

import type { Choice } from '../../../../src/lib/soundChoices';
import { result, edit, message, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Clip, Project } from '../../types';
import { Progress } from '../../ui';
import { Switch } from '../controls';
import { PanelTabs, SliderRow } from '../parts';
import { useLock, usePanelState, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { EFFECT_TABS, SoundEffect, effectOf } from './SoundEffects';

/** What Reduce echo and Even out volume start at when turned on. */
export const DEREVERB = 0.8;
export const LEVELER = 0.5;

const signedDb = (db: number) => `${db < -0.05 ? '−' : '+'}${Math.abs(db).toFixed(1)} dB`;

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
  const [gain, setGain] = useState<{ key: string; db: number | null } | null>(null);
  useEffect(() => {
    if (!key) return;
    let live = true;
    const show = (db: number | null) => live && setGain({ key, db });
    const epoch = useEngine.getState().snapshot?.sessionEpoch;
    result<number | null>('matchGain', { clipId: clip.id, epoch }).then(show, () => show(null));
    return () => {
      live = false;
    };
  }, [clip.id, key, prepared]);
  return gain?.key === key ? gain.db : null;
}

/** Whether any of the settings that clean a clip's voice up is on. */
export const cleansUp = ({ content: c }: Clip) =>
  c.type === 'media' && (c.cleanVoice || (c.dereverb ?? 0) > 0 || (c.leveler ?? 0) > 0 || !!c.normalize);

/** What cleans up the voice of a clip with sound, and what changes the sound on purpose; it opens at what the clip has. */
export function VoicePanel({ project, item }: { project: Project; item: Item }) {
  const { clip } = item;
  const [tab, setTab] = usePanelState<'clean' | Choice['group']>('voice.tab', () => (cleansUp(clip) ? 'clean' : (effectOf(clip) ?? 'clean')));
  return (
    <ToolPanel title="Voice">
      <PanelTabs label="Voice" value={tab} onChange={setTab} tabs={[{ id: 'clean', label: 'Clean up' }, ...EFFECT_TABS]} />
      <View style={styles.tab}>
        {tab === 'clean' ? <CleanUp clip={clip} /> : <SoundEffect key={tab} project={project} items={[item]} group={tab} />}
      </View>
    </ToolPanel>
  );
}

/** The settings that clean a voice up, in the order the sound goes through them. Playback keeps the sound it has until a
 * setting's own is prepared. */
function CleanUp({ clip }: { clip: Clip }) {
  const lock = useLock();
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
        <Switch label={label} on={[value > 0]} onChange={(on) => run({ [field]: on ? start : 0 })} />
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
    <>
      <Switch label="Clean voice" on={[c.cleanVoice]} onChange={(on) => run({ cleanVoice: on })} />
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
      <Switch
        label="Match loudness"
        on={[!!c.normalize]}
        detail={gain !== null ? signedDb(gain) : undefined}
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
    </>
  );
}

const styles = StyleSheet.create({
  /** As tall as Clean up with nothing on, so the video above keeps its size between the tabs. */
  tab: { minHeight: 4 * 32 + 3 * 8, gap: 8 },
  preparing: { gap: 6, height: 27, paddingLeft: 2 },
  line: { color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17, fontVariant: ['tabular-nums'] },
  failed: { color: color.danger },
});
