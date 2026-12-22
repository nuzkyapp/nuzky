import { Check, ChevronRight, Film, Plus, TriangleAlert, X, type LucideIcon } from 'lucide-react-native';
import { useState } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';
import { useSafeAreaInsets } from 'react-native-safe-area-context';

import type { StylePairResult } from '../../../src/lib/types';
import { showActionSheet } from '../ActionSheet';
import { message, stopWork, useEngine } from '../engine';
import { pickVideo, stopCopying, useCopying } from '../picked';
import { MAX_PAIRS, addPair, choose, clearPairs, learn, learningRuns, removePair, reviewSuggestions, useStyle, type Pair } from '../style';
import { color, font, gallery } from '../theme';
import { Button, Group } from '../ui';
import { ImportProgress, ProgressRow } from './ProgressRow';

const SIDES: { side: keyof Pair; label: string }[] = [
  { side: 'recording', label: 'Before editing' },
  { side: 'cut', label: 'After editing' },
];

/** One to three recordings, each with the finished video cut from it, how learning from them goes and how each ended. */
export function LearnVideos() {
  const insets = useSafeAreaInsets();
  const pairs = useStyle((s) => s.pairs);
  const learning = useStyle((s) => s.learning);
  const running = useStyle(learningRuns);
  const job = useEngine((s) => (learning?.jobId ? s.jobs[learning.jobId] : undefined));
  const copying = useCopying((s) => s.running !== null);
  const progress = useCopying((s) => s.progress);
  const done = learning?.ended === 'done';
  const fixed = running || done || copying;
  const working = learning?.results.findIndex((r) => r === null) ?? -1;

  const pick = async (at: number, side: keyof Pair, from: 'photos' | 'files') => {
    const video = await pickVideo(from);
    if (video) choose(at, side, video);
  };
  const ask = (at: number, side: keyof Pair, title: string) =>
    showActionSheet({ title, options: [gallery, 'Files', 'Cancel'], cancelButtonIndex: 2, userInterfaceStyle: 'dark' }, (i) => {
      if (i < 2) pick(at, side, i === 0 ? 'photos' : 'files');
    });

  return (
    <>
      <ScrollView style={styles.flex} contentContainerStyle={styles.content}>
        {pairs.map((pair, at) => (
          <View key={at} style={styles.pair}>
            {pairs.length > 1 && (
              <View style={styles.head}>
                <Text style={styles.title}>Video {at + 1}</Text>
                {!fixed && (
                  <Pressable
                    accessibilityRole="button"
                    accessibilityLabel={`Remove video ${at + 1}`}
                    onPress={() => removePair(at)}
                    style={styles.remove}>
                    <X size={16} color={color.muted} />
                  </Pressable>
                )}
              </View>
            )}
            <Group>
              {SIDES.map(({ side, label }) => (
                <Pressable
                  key={side}
                  accessibilityRole="button"
                  accessibilityLabel={pair[side] ? `${label}, ${pair[side].name}` : `${label}, choose a video`}
                  accessibilityState={{ disabled: fixed }}
                  disabled={fixed}
                  onPress={() => ask(at, side, label)}
                  style={styles.row}>
                  <Film size={18} color={color.muted} />
                  <Text style={styles.label}>{label}</Text>
                  <Text numberOfLines={1} ellipsizeMode="middle" style={[styles.name, !!pair[side] && styles.chosen]}>
                    {pair[side]?.name ?? 'Choose'}
                  </Text>
                  {!fixed && <ChevronRight size={14} color={color.subtle} />}
                </Pressable>
              ))}
            </Group>
            {learning && (
              <Outcome
                result={learning.results[at]}
                phase={!running ? null : at === working ? job?.phase || 'Starting' : at > working ? 'Waiting' : null}
                works={at === working}
              />
            )}
          </View>
        ))}
        {!fixed && pairs.length < MAX_PAIRS && pairs.every((p) => p.recording && p.cut) && (
          <Button kind="raised" height={44} Icon={Plus} label="Add another pair" onPress={addPair} />
        )}
      </ScrollView>
      <View style={[styles.footer, { paddingBottom: Math.max(insets.bottom, 16) }]}>
        {learning?.ended === 'failed' && !!learning.error && <Told Icon={TriangleAlert} tint={color.danger} text={learning.error} />}
        {copying && progress ? (
          <ImportProgress progress={progress} onCancel={stopCopying} />
        ) : running ? (
          <ProgressRow label="Learning" part={job?.progress ?? 0} onCancel={() => job && stopWork(job)} />
        ) : done ? (
          <>
            <Button label="Review" onPress={reviewSuggestions} />
            <Button kind="raised" label="Learn from more" onPress={clearPairs} />
          </>
        ) : (
          <Button
            label="Learn"
            disabled={copying}
            reason={pairs.every((p) => p.recording && p.cut) ? null : 'Choose a video before editing and the same one after it.'}
            onPress={learn}
          />
        )}
      </View>
    </>
  );
}

/** What learning does with a pair now, or how it ended. */
function Outcome({ result, phase, works }: { result: StylePairResult | null; phase: string | null; works: boolean }) {
  if (result?.error) return <Told Icon={TriangleAlert} tint={color.warn} text={message(result.error)} />;
  if (result) return <Told Icon={Check} tint={color.ok} text={`Matched ${Math.round((result.matched ?? 0) * 100)}%`} />;
  if (!phase) return null;
  return (
    <View accessible accessibilityLiveRegion="polite" style={styles.told}>
      {works && <ActivityIndicator size="small" color={color.muted} />}
      <Text style={styles.phase}>{phase}</Text>
    </View>
  );
}

export function Told({ Icon, tint, text }: { Icon: LucideIcon; tint: string; text: string }) {
  return (
    <View accessible accessibilityLiveRegion="polite" style={styles.told}>
      <Icon size={16} color={tint} />
      <Text style={styles.toldText}>{text}</Text>
    </View>
  );
}

const styles = StyleSheet.create({
  flex: { flex: 1 },
  content: { padding: 20, gap: 20 },
  pair: { gap: 8 },
  head: { minHeight: 32, flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between' },
  title: { color: color.muted, fontFamily: font.semibold, fontSize: 13 },
  remove: { width: 44, height: 44, marginVertical: -6, marginRight: -14, alignItems: 'center', justifyContent: 'center' },
  row: { minHeight: 52, flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 16 },
  label: { color: color.fg, fontFamily: font.medium, fontSize: 15 },
  name: { flex: 1, textAlign: 'right', color: color.accent, fontFamily: font.regular, fontSize: 15 },
  chosen: { color: color.muted },
  told: { flexDirection: 'row', alignItems: 'flex-start', gap: 8, paddingHorizontal: 4 },
  toldText: { flex: 1, color: color.fg, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  phase: { flex: 1, color: color.muted, fontFamily: font.regular, fontSize: 13, lineHeight: 18 },
  footer: { paddingTop: 12, paddingHorizontal: 20, gap: 10, borderTopWidth: 1, borderColor: color.hairline },
});
