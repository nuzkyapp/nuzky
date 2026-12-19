import { Check, ChevronDown, Pause, PenLine, Scissors, Sparkles, type LucideIcon } from 'lucide-react-native';
import { useEffect, useState } from 'react';
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, Text, View } from 'react-native';

import { prompt, showActionSheet } from '../../ActionSheet';
import { acceptSnapshot, call, message, useEngine } from '../../engine';
import { color, font, time } from '../../theme';
import type { Clip, Project, Snapshot } from '../../types';
import { mainClips, openPanel, projectDuration, useLock } from '../state';
import { CUT_LEVEL_NAMES, SelectionBar, cutLevel, cutSpeech, seconds, setCutLevel, type TranscriptView } from './Edit';

/** The transcript with what removing retakes would cut: earlier attempts of restarted sentences and filler words. */
type Speech = TranscriptView & { retakes: number; fillers: number };

const isImage = (project: Project, clip: Clip) => {
  const content = clip.content;
  return content.type === 'media' && project.assets.find((a) => a.id === content.assetId)?.kind === 'image';
};

const count = (n: number, one: string) => (n > 0 ? `${n} ${one}${n === 1 ? '' : 's'}` : null);

/** What removing retakes cuts, "2 retakes, 3 filler words and pauses", or null without retakes and filler words. */
function retakeParts(view: Speech) {
  if (view.retakes + view.fillers === 0) return null;
  const parts = [count(view.retakes, 'retake'), count(view.fillers, 'filler word'), view.pauses.length > 0 ? 'pauses' : null].filter(
    (p) => p !== null,
  );
  return parts.length > 1 ? `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}` : parts[0];
}

type Cut = { snapshot: Snapshot; startUs: number; removedUs: number };

/** Cuts every retake, filler word and hesitation, and every pause the view's step cuts, as one undo step. */
async function removeRetakes(view: Speech, what: string) {
  const done = await call<Cut>('removeRetakes', { key: view.key, level: view.level, epoch: useEngine.getState().snapshot?.sessionEpoch });
  acceptSnapshot(done.snapshot);
  useEngine.setState((s) => ({ transport: { ...s.transport, tUs: done.startUs } }));
  call('seek', { tUs: done.startUs }).catch(() => {});
  return `Removed ${what} · ${seconds(done.removedUs)}`;
}

/** Corrects how word `i` reads, in the transcript and in the captions that show it, as one undo step. */
async function correctWord(view: Speech, i: number, text: string) {
  const shown = view.words[i].text;
  const epoch = useEngine.getState().snapshot?.sessionEpoch;
  const done = await call<{ snapshot: Snapshot; captions: number }>('correctWords', { key: view.key, i, text, expected: shown, epoch });
  acceptSnapshot(done.snapshot);
  const captions = done.captions > 0 ? `, also in ${done.captions === 1 ? 'its caption' : `${done.captions} captions`}` : '';
  return `Corrected “${shown}” to “${text}”${captions}`;
}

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
  const [view, setView] = useState<Speech | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [picked, setPicked] = useState<Picked>(null);
  const [busy, setBusy] = useState(false);
  const [level, setLevel] = useState<number | null>(null);
  const [said, setSaid] = useState<string | null>(null);

  useEffect(() => {
    cutLevel().then(setLevel);
  }, []);

  useEffect(() => {
    if (level === null) return;
    let current = true;
    call<Speech>('transcript', { level })
      .then((next) => {
        if (!current) return;
        setView((before) => {
          if (before?.key !== next.key || before.pauses.length !== next.pauses.length) setPicked(null);
          return next;
        });
        setError(null);
      })
      .catch((e) => current && setError(message(e)));
    return () => {
      current = false;
    };
  }, [snapshot?.revision, snapshot?.sessionEpoch, level]);

  const run = async (work: () => Promise<unknown>) => {
    if (lock) return useEngine.setState({ error: lock });
    setBusy(true);
    try {
      const done = await work();
      setSaid(typeof done === 'string' ? done : null);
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

  const correct = (i: number) => {
    if (!view || busy) return;
    if (lock) return useEngine.setState({ error: lock });
    const shown = view.words[i].text;
    prompt(
      'Correct the word',
      'It changes in the captions that show it too.',
      [
        { text: 'Cancel', style: 'cancel' },
        {
          text: 'Correct',
          isPreferred: true,
          onPress: (typed?: string) => {
            const text = typed?.trim();
            if (text && text !== shown) run(() => correctWord(view, i, text));
          },
        },
      ],
      shown,
    );
  };

  const chooseLevel = () =>
    showActionSheet(
      {
        title: 'How tight cuts are',
        options: [...CUT_LEVEL_NAMES, 'Cancel'],
        cancelButtonIndex: CUT_LEVEL_NAMES.length,
        userInterfaceStyle: 'dark',
      },
      (i) => {
        if (i >= CUT_LEVEL_NAMES.length) return;
        setCutLevel(i + 1)
          .then(() => setLevel(i + 1))
          .catch((e) => useEngine.setState({ error: message(e) }));
      },
    );

  const words = view?.words ?? [];
  const durationUs = projectDuration(project);
  const now = words.findIndex((w) => w.startUs <= tUs && tUs < w.endUs);
  const isPicked = (i: number) => !!picked && 'from' in picked && picked.from <= i && i <= picked.to;
  const cut = () => {
    if (!view || !picked) return;
    if ('from' in picked) return run(() => cutSpeech('cutWords', { key: view.key, level: view.level, delete: [[picked.from, picked.to]] }));
    return run(() => cutSpeech('removePauses', { key: view.key, level: view.level, only: [picked.pause] }));
  };
  const removePauses = async (view: Speech) => {
    const n = view.pauses.length;
    const done = await cutSpeech('removePauses', { key: view.key, level: view.level });
    return `Removed ${n} ${n === 1 ? 'pause' : 'pauses'} · ${seconds(done.removedUs)}`;
  };
  const picks = picked && 'from' in picked ? picked.to - picked.from + 1 : 0;
  const retakes = view ? retakeParts(view) : null;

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
          <Pressable accessibilityRole="button" accessibilityLabel="Done" onPress={() => openPanel(null)} style={styles.check}>
            <Check size={16} color="#000" strokeWidth={3} />
          </Pressable>
        </View>
        {view && words.length > 0 && (
          <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.actionRow} contentContainerStyle={styles.actions}>
            <Action label={`Pauses over ${seconds(view.tightness.pauseUs)}`} Icon={ChevronDown} trailing onPress={chooseLevel} />
            {picks === 1 && picked && 'from' in picked && (
              <Action label="Correct word" Icon={PenLine} off={!!lock || busy} onPress={() => correct(picked.from)} />
            )}
            {view.pauses.length > 0 && (
              <Action
                label={`Remove ${view.pauses.length} ${view.pauses.length === 1 ? 'pause' : 'pauses'}`}
                Icon={Sparkles}
                off={!!lock || busy}
                onPress={() => run(() => removePauses(view))}
              />
            )}
            {retakes && (
              <Action
                label={view.pauses.length > 0 ? 'Remove retakes and pauses' : 'Remove retakes'}
                Icon={Scissors}
                off={!!lock || busy}
                onPress={() => run(() => removeRetakes(view, retakes))}
              />
            )}
          </ScrollView>
        )}
        {lock && <Text style={styles.lock}>{lock}</Text>}
        {said && !lock && <Text style={styles.said}>{said}</Text>}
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
                  accessibilityActions={[{ name: 'correct', label: 'Correct the word' }]}
                  onAccessibilityAction={() => correct(i)}
                  onPress={() => tap(i)}
                  onLongPress={() => correct(i)}
                  style={[styles.word, current && styles.wordNow, isPicked(i) && (current ? styles.wordPickedNow : styles.wordPicked)]}>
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
          title={'from' in picked ? `${picks} ${picks === 1 ? 'word' : 'words'} selected` : 'Pause selected'}
          detail={seconds('from' in picked ? words[picked.to].endUs - words[picked.from].startUs : view.pauses[picked.pause].gapUs)}
          action={busy ? undefined : 'Cut'}
          Icon={Scissors}
          onAction={cut}
        />
      )}
    </View>
  );
}

function Action({
  label,
  Icon,
  trailing,
  off,
  onPress,
}: {
  label: string;
  Icon: LucideIcon;
  trailing?: boolean;
  off?: boolean;
  onPress: () => void;
}) {
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityState={{ disabled: off }}
      disabled={off}
      onPress={onPress}
      style={[styles.action, off && styles.off]}>
      {!trailing && <Icon size={14} color={color.accent} />}
      <Text style={styles.actionLabel}>{label}</Text>
      {trailing && <Icon size={14} color={color.muted} />}
    </Pressable>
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
  actionRow: { flexGrow: 0, flexShrink: 0, marginHorizontal: -20 },
  actions: { gap: 8, paddingHorizontal: 20 },
  action: {
    height: 30,
    borderRadius: 15,
    paddingHorizontal: 12,
    gap: 6,
    flexDirection: 'row',
    alignItems: 'center',
    backgroundColor: color.raised,
  },
  actionLabel: { color: color.fg, fontFamily: font.medium, fontSize: 12 },
  check: { width: 30, height: 30, borderRadius: 15, backgroundColor: color.fg, alignItems: 'center', justifyContent: 'center' },
  lock: { color: color.warn, fontFamily: font.regular, fontSize: 12 },
  said: { color: color.muted, fontFamily: font.regular, fontSize: 12 },
  loading: { marginTop: 24 },
  empty: { color: color.muted, fontFamily: font.regular, fontSize: 13 },
  words: { flexDirection: 'row', flexWrap: 'wrap', alignItems: 'center', columnGap: 5, rowGap: 6, paddingBottom: 120 },
  word: { borderRadius: 4, borderWidth: 1.5, borderColor: 'transparent', paddingHorizontal: 2 },
  wordPicked: { backgroundColor: '#2997ff33', borderColor: color.accent },
  wordPickedNow: { borderColor: color.fg },
  wordNow: { backgroundColor: color.accent },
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
