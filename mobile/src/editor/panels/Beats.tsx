import { Check, Scissors, TriangleAlert } from 'lucide-react-native';
import { useEffect, useState, type ReactNode } from 'react';
import { Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { RHYTHMS, consequences, describe, madeText, plural, songName, tempo } from '../../../../src/lib/beatText';
import type { BeatPlans, RhythmPlan } from '../../../../src/lib/types';
import { call, useEngine } from '../../engine';
import { color, font } from '../../theme';
import type { Project } from '../../types';
import { Button, Progress } from '../../ui';
import { cutToBeat, findAgain, loadBeats, useBeats } from '../beats';
import { useLock, type Item } from '../state';
import { ToolPanel } from '../ToolPanel';
import { SwitchRow } from './Voice';

/** Short enough for a third of the panel. */
const SHORT = { calm: 'Calm', builds: 'To the drop', fast: 'Fast' };

function Warning({ children }: { children: string }) {
  return (
    <View style={styles.warning}>
      <TriangleAlert size={14} color={color.warn} style={styles.sign} />
      <Text style={styles.line}>{children}</Text>
    </View>
  );
}

/** What cutting in this rhythm will do, before it is done: one line and its warnings, then the rest on demand. */
function Consequences({ plan, plans, song, keepSound }: { plan: RhythmPlan; plans: BeatPlans; song: string; keepSound: boolean }) {
  const [open, setOpen] = useState(false);
  const { line, repeats, warnings, details } = consequences(plan, plans, song, keepSound);
  return (
    <>
      {repeats ? <Warning>{line}</Warning> : <Text style={styles.line}>{line}</Text>}
      {warnings.map((text) => (
        <Warning key={text}>{text}</Warning>
      ))}
      <Text style={styles.line}>{describe(plan, plans, song)}</Text>
      {open && details.map((text) => <Text key={text} style={styles.line}>{`•  ${text}`}</Text>)}
      <Pressable accessibilityRole="button" accessibilityState={{ expanded: open }} hitSlop={12} onPress={() => setOpen(!open)}>
        <Text style={styles.link}>{open ? 'Fewer details' : 'Details'}</Text>
      </Pressable>
    </>
  );
}

/** Cuts the video to the beat of a song in one of three rhythms, each with what it would cut before it does. */
export function BeatsPanel({ project, item }: { project: Project; item: Item }) {
  const lock = useLock();
  const { clip } = item;
  const content = clip.content.type === 'media' ? clip.content : null;
  const asset = project.assets.find((a) => a.id === content?.assetId);
  const path = asset?.path ?? '';
  const song = songName(asset?.name ?? '');
  const revision = useEngine((s) => s.snapshot?.revision);
  const plans = useBeats((s) => s.plans[clip.id]);
  const error = useBeats((s) => s.errors[clip.id]);
  const chosen = useBeats((s) => s.chosen[clip.id]);
  const made = useBeats((s) => s.made[clip.id]);
  const finding = useBeats((s) => s.finding[path]);
  const keepSound = useBeats((s) => s.keepSound);
  const cutting = useBeats((s) => s.cutting);
  const listening = finding && 'job' in finding ? finding.job : null;
  const progress = useEngine((s) => (listening ? (s.jobs[listening]?.progress ?? 0) : 0));
  const ended = !!finding && !listening;

  useEffect(() => {
    loadBeats(clip.id, !ended);
  }, [clip.id, path, revision, ended]);

  const current = plans?.current ?? null;
  const usable = plans?.rhythms.filter((r) => !r.error) ?? [];
  const start = usable.find((r) => r.rhythm === 'builds') ?? usable[0];
  const pick = current?.rhythm ?? usable.find((r) => r.rhythm === chosen)?.rhythm ?? start?.rhythm;
  const plan = plans?.rhythms.find((r) => r.rhythm === pick);

  // After a cut, picking is cutting: it replaces that cut, or recuts the clips as they are.
  const choose = (r: RhythmPlan) => {
    if (r.error) return useEngine.setState({ error: r.error });
    if (!current) return useBeats.setState((s) => ({ chosen: { ...s.chosen, [clip.id]: r.rhythm } }));
    if (!(current.newest && r.rhythm === current.rhythm)) cutToBeat(project, clip, r.rhythm);
  };

  let body: ReactNode;
  if (listening)
    body = (
      <View style={styles.finding}>
        <View style={styles.fill}>
          <Text style={styles.line}>{`Finding the beat${progress > 0 ? ` · ${Math.round(progress * 100)}%` : ''}`}</Text>
          <View style={styles.bar}>
            <Progress value={progress} />
          </View>
        </View>
        <Button label="Stop" kind="raised" height={44} onPress={() => call('cancel', { id: listening })} />
      </View>
    );
  else if (ended || error)
    body = (
      <>
        <Text style={styles.line}>
          {finding && 'failed' in finding
            ? `The beat could not be found: ${finding.failed.replace(/\.$/, '')}.`
            : (error ?? 'Stopped before the beat was found.')}
        </Text>
        <Button
          label={finding && 'stopped' in finding ? 'Find the beat' : 'Try again'}
          kind="raised"
          height={44}
          onPress={() => findAgain(clip.id, path)}
        />
      </>
    );
  else if (!plans) body = <Text style={styles.line}>Finding the beat…</Text>;
  else if (!plans.steady) body = <Warning>{`No steady beat in ${song}, so cuts would have nothing to land on.`}</Warning>;
  else if (usable.length === 0)
    body = [...new Set(plans.rhythms.map((r) => r.error ?? ''))].map((why) => <Warning key={why}>{why}</Warning>);
  else
    body = (
      <>
        <View accessibilityRole="radiogroup" accessibilityLabel="Rhythm" style={styles.rhythms}>
          {plans.rhythms.map((r) => {
            const { label, does } = RHYTHMS.find((m) => m.id === r.rhythm)!;
            const on = r.rhythm === pick;
            const count = r.error ? '–' : plural(r.clips, 'clip');
            return (
              <Pressable
                key={r.rhythm}
                accessibilityRole="radio"
                accessibilityLabel={`${label}${current?.rhythm === r.rhythm ? ', current' : ''}, ${count}`}
                accessibilityHint={lock ?? r.error ?? does}
                accessibilityState={{ selected: on, disabled: !!lock || !!r.error || cutting }}
                disabled={cutting}
                onPress={() => (lock ? useEngine.setState({ error: lock }) : choose(r))}
                style={[styles.rhythm, on && styles.rhythmOn, (!!lock || !!r.error || cutting) && styles.off]}>
                <View style={styles.name}>
                  {current?.rhythm === r.rhythm && <Check size={12} color={color.accent} strokeWidth={3} />}
                  <Text numberOfLines={1} style={[styles.rhythmLabel, on && styles.rhythmLabelOn]}>
                    {SHORT[r.rhythm]}
                  </Text>
                </View>
                <Text style={styles.count}>{count}</Text>
              </Pressable>
            );
          })}
        </View>
        <ScrollView style={styles.said} contentContainerStyle={styles.saidInside} showsVerticalScrollIndicator>
          {current ? (
            <>
              <Text style={styles.line}>
                {current.newest
                  ? 'Picking another rhythm replaces this cut. It stays one Undo.'
                  : 'You edited the video after this cut. Picking a rhythm now recuts the clips as they are.'}
              </Text>
              {made && made.rhythm === current.rhythm && <Text style={styles.line}>{madeText(plans, made)}</Text>}
              {made && made.rhythm === current.rhythm && made.repeated > 0 && (
                <Warning>{`Your videos ran out, so ${plural(made.repeated, 'clip')} ${made.repeated === 1 ? 'shows' : 'show'} footage again.`}</Warning>
              )}
            </>
          ) : (
            plan && <Consequences plan={plan} plans={plans} song={song} keepSound={keepSound} />
          )}
        </ScrollView>
        <SwitchRow
          label="Keep the videos' own sound"
          value={keepSound}
          lock={lock}
          onChange={(on) => useBeats.setState({ keepSound: on })}
        />
        {!current && (
          <Button
            Icon={Scissors}
            label={cutting ? 'Cutting…' : 'Cut to the beat'}
            height={44}
            reason={lock}
            disabled={cutting}
            onPress={() => pick && cutToBeat(project, clip, pick)}
          />
        )}
      </>
    );

  return (
    <ToolPanel title="Beats" mono detail={plans?.steady && !listening ? tempo(plans) : undefined}>
      {body}
    </ToolPanel>
  );
}

const styles = StyleSheet.create({
  line: { flexShrink: 1, color: color.muted, fontFamily: font.regular, fontSize: 12, lineHeight: 17, fontVariant: ['tabular-nums'] },
  link: { alignSelf: 'flex-start', color: color.accent, fontFamily: font.medium, fontSize: 12 },
  warning: { flexDirection: 'row', gap: 6 },
  sign: { marginTop: 1 },
  finding: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  fill: { flex: 1, gap: 8 },
  bar: { height: 4, flexDirection: 'row' },
  rhythms: { flexDirection: 'row', gap: 8 },
  rhythm: {
    flex: 1,
    height: 52,
    borderRadius: 12,
    borderWidth: 2,
    borderColor: 'transparent',
    backgroundColor: color.raised,
    alignItems: 'center',
    justifyContent: 'center',
    gap: 2,
  },
  rhythmOn: { borderColor: color.accent },
  name: { flexDirection: 'row', alignItems: 'center', gap: 4 },
  rhythmLabel: { color: color.fg, fontFamily: font.medium, fontSize: 13 },
  rhythmLabelOn: { fontFamily: font.semibold },
  count: { color: color.muted, fontFamily: font.mono, fontSize: 11 },
  said: { maxHeight: 104, flexGrow: 0 },
  saidInside: { gap: 6 },
  off: { opacity: 0.4 },
});
