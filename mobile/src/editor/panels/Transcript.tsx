import { Check, Pause, Scissors, Sparkles } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { call, message, useEngine } from '../../engine';
import { color, font, time } from '../../theme';
import type { Clip, Project } from '../../types';
import { mainClips, openPanel, projectDuration, useLock } from '../state';
import { PAUSE_US, SelectionBar, cutSpeech, removePauses, seconds, type TranscriptView } from './Edit';

const isImage = (project: Project, clip: Clip) => {
  const content = clip.content;
  return content.type === 'media' && project.assets.find((a) => a.id === content.assetId)?.kind === 'image';
};

type Picked = { from: number; to: number } | { pause: number } | null;

/** The words in reading order, with each pause before the word it comes before. */
function lines(view: TranscriptView) {
  const items: ({ word: number } | { pause: number })[] = [];
  let p = 0;
  view.words.forEach((word, i) => {
    while (p < view.pauses.length && view.pauses[p].startUs < word.startUs) items.push({ pause: p++ });
    items.push({ word: i });
  });
  while (p < view.pauses.length) items.push({ pause: p++ });
  return items;
}

export function TranscriptTool({ project }: { project: Project }) {
  const lock = useLock();
  const snapshot = useEngine((s) => s.snapshot);
  const tUs = useEngine((s) => s.transport.tUs);
  const [view, setView] = useState<TranscriptView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Picked>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let current = true;
    call<TranscriptView>('transcript', { pauseUs: PAUSE_US })
      .then((next) => {
        if (!current) return;
        setView((before) => {
          if (before?.key !== next.key) setPicked(null);
          return next;
        });
        setError(null);
      })
      .catch((e) => current && setError(message(e)));
    return () => {
      current = false;
    };
  }, [snapshot?.revision, snapshot?.sessionEpoch]);

  const run = async (work: () => Promise<unknown>) => {
    if (lock) return useEngine.setState({ error: lock });
    setBusy(true);
    try {
      await work();
      setPicked(null);
    } catch (e) {
      useEngine.setState({ error: message(e) });
    } finally {
      setBusy(false);
    }
  };

  const tap = (i: number) => {
    call('seek', { tUs: view!.words[i].startUs }).catch(() => {});
    useEngine.setState((s) => ({ transport: { ...s.transport, tUs: view!.words[i].startUs } }));
    setPicked((p) => {
      if (p && 'from' in p && p.from === p.to && p.from !== i) return { from: Math.min(p.from, i), to: Math.max(p.from, i) };
      if (p && 'from' in p && p.from === i && p.to === i) return null;
      return { from: i, to: i };
    });
  };

  const words = view?.words ?? [];
  const durationUs = projectDuration(project);
  const now = words.findIndex((w) => w.startUs <= tUs && tUs < w.endUs);
  const isPicked = (i: number) => !!picked && 'from' in picked && picked.from <= i && i <= picked.to;
  const cut = () => {
    if (!view || !picked) return;
    if ('from' in picked) return run(() => cutSpeech('cutWords', { key: view.key, delete: [[picked.from, picked.to]] }));
    return run(() => cutSpeech('removePauses', { key: view.key, pauseUs: PAUSE_US, only: [picked.pause] }));
  };
  const count = picked && 'from' in picked ? picked.to - picked.from + 1 : 0;

  return (
    <View style={styles.screen}>
      <View style={styles.strip}>
        <Text style={styles.stripTime}>{time(tUs)}</Text>
        <View style={styles.film}>
          {mainClips(project).map((clip) => (
            <View key={clip.id} style={{ flex: clip.durationUs, backgroundColor: isImage(project, clip) ? '#43468e' : color.video }} />
          ))}
          <View style={[styles.stripHead, { left: `${(Math.min(tUs, durationUs) / Math.max(1, durationUs)) * 100}%` }]} />
        </View>
        <Text style={styles.stripTime}>{time(durationUs)}</Text>
      </View>
      <View style={styles.sheet}>
        <View style={styles.head}>
          <Text style={styles.title}>Transcript</Text>
          <View style={styles.spacer} />
          {view && view.pauses.length > 0 && (
            <Pressable
              accessibilityRole="button"
              disabled={busy}
              onPress={() => run(() => removePauses(view))}
              style={[styles.clean, lock && styles.off]}>
              <Sparkles size={14} color={color.accent} />
              <Text style={styles.cleanLabel}>
                Remove {view.pauses.length} {view.pauses.length === 1 ? 'pause' : 'pauses'}
              </Text>
            </Pressable>
          )}
          <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={() => openPanel(null)} style={styles.check}>
            <Check size={16} color="#000" strokeWidth={3} />
          </Pressable>
        </View>
        {lock && <Text style={styles.lock}>{lock}</Text>}
        {!view && !error && <ActivityIndicator color={color.muted} style={styles.loading} />}
        {(error || (view && words.length === 0)) && (
          <Text style={styles.empty}>{error ?? 'No words yet. Make captions first, so Nuzky knows the words.'}</Text>
        )}
        {view && words.length > 0 && (
          <ScrollView contentContainerStyle={styles.words} showsVerticalScrollIndicator={false}>
            {lines(view).map((item) => {
              if ('pause' in item) {
                const on = !!picked && 'pause' in picked && picked.pause === item.pause;
                return (
                  <View key={`p${item.pause}`} style={styles.pauseLine}>
                    <Pressable
                      accessibilityRole="button"
                      accessibilityState={{ selected: on }}
                      onPress={() => setPicked(on ? null : { pause: item.pause })}
                      style={[styles.pause, on && styles.pauseOn]}>
                      <Pause size={11} color={color.warn} />
                      <Text style={styles.pauseLabel}>pause {seconds(view.pauses[item.pause].gapUs)}</Text>
                    </Pressable>
                  </View>
                );
              }
              const i = item.word;
              const word = words[i];
              const current = i === now;
              return (
                <Pressable
                  key={i}
                  accessibilityRole="button"
                  accessibilityState={{ selected: isPicked(i) }}
                  onPress={() => tap(i)}
                  style={[styles.word, isPicked(i) && styles.wordPicked, current && styles.wordNow]}>
                  <Text style={[styles.wordText, { color: current ? '#000' : word.startUs < tUs ? color.fg : color.muted }]}>
                    {word.text}
                  </Text>
                </Pressable>
              );
            })}
          </ScrollView>
        )}
      </View>
      {picked && view && (
        <SelectionBar
          title={'from' in picked ? `${count} ${count === 1 ? 'word' : 'words'} selected` : 'Pause selected'}
          detail={seconds('from' in picked ? words[picked.to].endUs - words[picked.from].startUs : view.pauses[picked.pause].gapUs)}
          action={busy ? undefined : 'Cut'}
          Icon={Scissors}
          onAction={cut}
        />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: color.panel },
  strip: { flexDirection: 'row', alignItems: 'center', gap: 10, paddingVertical: 10, paddingHorizontal: 16, backgroundColor: color.bg },
  stripTime: { color: color.muted, fontFamily: font.regular, fontSize: 11, fontVariant: ['tabular-nums'] },
  film: { flex: 1, height: 24, borderRadius: 5, overflow: 'hidden', flexDirection: 'row', gap: 2 },
  stripHead: { position: 'absolute', top: 0, bottom: 0, width: 2, marginLeft: -1, backgroundColor: color.fg },
  sheet: { flex: 1, paddingTop: 18, paddingHorizontal: 20, gap: 14 },
  head: { flexDirection: 'row', alignItems: 'center', gap: 8 },
  title: { color: color.fg, fontFamily: font.semibold, fontSize: 15 },
  spacer: { flex: 1 },
  clean: {
    height: 28,
    borderRadius: 14,
    paddingHorizontal: 12,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: color.raised,
  },
  cleanLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  lock: { color: color.warn, fontFamily: font.regular, fontSize: 12 },
  loading: { marginTop: 24 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  words: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', columnGap: 5, rowGap: 6, paddingBottom: 120 },
  word: { borderRadius: 3, paddingHorizontal: 2 },
  wordPicked: { backgroundColor: '#2997ff33' },
  wordNow: { backgroundColor: color.accent, borderRadius: 4, paddingHorizontal: 3 },
  wordText: { fontFamily: font.regular, fontSize: 17, lineHeight: 24 },
  pauseLine: { width: '100%', flexDirection: 'row' },
  pause: {
    height: 22,
    borderRadius: 11,
    borderWidth: 1,
    borderStyle: 'dashed',
    borderColor: color.warn,
    paddingHorizontal: 8,
    gap: 5,
    flexDirection: 'row',
    alignItems: 'center',
  },
  pauseOn: { backgroundColor: '#ff9f0a26' },
  pauseLabel: { color: color.warn, fontFamily: font.medium, fontSize: 11 },
  off: { opacity: 0.4 },
});
